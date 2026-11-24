use std::io::Read;

use crate::{
    account::AccountError,
    engine::{Engine, EngineError},
    transaction::{ClientId, Transaction, TransactionId, TransactionKind},
};
use rust_decimal::Decimal;
use serde::Deserialize;

const EXPECTED_HEADERS: [&str; 4] = ["type", "client", "tx", "amount"];

#[derive(Debug, PartialEq, Eq)]
pub enum InputError {
    MissingAmount,
    InvalidDecimal,
    NonPositiveAmount,
    ExcessPrecision,
    InvalidHeaders,
    InvalidColumnCount,
}

#[derive(Debug)]
pub enum ProcessingError {
    Csv(csv::Error),
    Input(InputError),
    Engine(EngineError),
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RawTransactionKind {
    Deposit,
    #[serde(rename = "withdrawal")]
    Withdraw,
    Dispute,
    Resolve,
    ChargeBack,
}

#[derive(Debug, Deserialize)]
pub struct RawTransaction {
    #[serde(rename = "type")]
    pub kind: RawTransactionKind,
    #[serde(rename = "client")]
    pub client_id: u16,
    #[serde(rename = "tx")]
    pub tx_id: u32,
    pub amount: Option<String>,
}

impl RawTransaction {
    pub fn into_transaction(self) -> Result<Transaction, InputError> {
        let kind = match self.kind {
            RawTransactionKind::Deposit => TransactionKind::Deposit {
                amount: parse_amount(self.amount)?,
            },
            RawTransactionKind::Withdraw => TransactionKind::Withdraw {
                amount: parse_amount(self.amount)?,
            },
            RawTransactionKind::Dispute => TransactionKind::Dispute,
            RawTransactionKind::Resolve => TransactionKind::Resolve,
            RawTransactionKind::ChargeBack => TransactionKind::ChargeBack,
        };
        Ok(Transaction {
            client_id: ClientId(self.client_id),
            tx_id: TransactionId(self.tx_id),
            kind,
        })
    }
}

fn parse_amount(amount_str: Option<String>) -> Result<Decimal, InputError> {
    let text = amount_str.ok_or(InputError::MissingAmount)?;
    let text = text.trim();

    if text.is_empty() {
        return Err(InputError::MissingAmount);
    }
    if let Some((_, fraction)) = text.split_once('.') {
        if fraction.len() > 4 {
            return Err(InputError::ExcessPrecision);
        }
    }
    let amount = Decimal::from_str_exact(text).map_err(|_| InputError::InvalidDecimal)?;
    if amount <= Decimal::ZERO {
        return Err(InputError::NonPositiveAmount);
    }
    Ok(amount)
}

pub fn process_csv<R: Read>(source: R) -> Result<(Engine, usize), ProcessingError> {
    let mut reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .flexible(true)
        .from_reader(source);
    let headers = reader.headers().map_err(ProcessingError::Csv)?.clone();

    if !headers.iter().eq(EXPECTED_HEADERS) {
        return Err(ProcessingError::Input(InputError::InvalidHeaders));
    }

    let mut engine = Engine::default();
    let mut rejected = 0;

    for row in reader.records() {
        let record = row.map_err(ProcessingError::Csv)?;
        if !(3..=4).contains(&record.len()) {
            return Err(ProcessingError::Input(InputError::InvalidColumnCount));
        }
        let raw: RawTransaction = record
            .deserialize(Some(&headers))
            .map_err(ProcessingError::Csv)?;
        let transaction = raw.into_transaction().map_err(ProcessingError::Input)?;
        match engine.process(transaction) {
            Ok(()) => {}

            Err(
                EngineError::DuplicateTransaction
                | EngineError::AccountNotFound
                | EngineError::Account(AccountError::Locked | AccountError::InsufficientAmount),
            ) => {
                rejected += 1;
            }

            Err(
                error @ (EngineError::MissingAccountForDeposit
                | EngineError::Account(
                    AccountError::InvalidAmount
                    | AccountError::Overflow
                    | AccountError::InsufficientHeldFunds,
                )),
            ) => {
                return Err(ProcessingError::Engine(error));
            }
        }
    }

    Ok((engine, rejected))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_whitespace_and_missing_amounts() {
        let input = concat!(
            "type, client, tx, amount\n",
            "deposit, 1, 100, 1.5000\n",
            "dispute, 1, 100,\n",
        );
        let mut reader = csv::ReaderBuilder::new()
            .trim(csv::Trim::All)
            .from_reader(input.as_bytes());

        let mut rows = reader.deserialize::<RawTransaction>();

        let deposit = rows.next().unwrap().unwrap();

        assert!(matches!(deposit.kind, RawTransactionKind::Deposit,));
        assert_eq!(deposit.client_id, 1);
        assert_eq!(deposit.tx_id, 100);
        assert_eq!(deposit.amount.as_deref(), Some("1.5000"));

        let dispute = rows.next().unwrap().unwrap();

        assert!(matches!(dispute.kind, RawTransactionKind::Dispute,));
        assert_eq!(dispute.amount, None);
        assert!(rows.next().is_none());
    }

    #[test]
    fn converts_deposit_into_domain_transaction() {
        let raw = RawTransaction {
            kind: RawTransactionKind::Deposit,
            client_id: 1,
            tx_id: 100,
            amount: Some("1.5000".to_owned()),
        };

        let transaction = raw.into_transaction().unwrap();

        assert_eq!(transaction.client_id, ClientId(1));
        assert_eq!(transaction.tx_id, TransactionId(100));

        match transaction.kind {
            TransactionKind::Deposit { amount } => {
                assert_eq!(amount, Decimal::new(15_000, 4));
            }
            other => panic!("Expected deposit, got {other:?}"),
        }
    }

    #[test]
    fn rejects_missing_and_invalid_amounts() {
        assert_eq!(parse_amount(None), Err(InputError::MissingAmount));

        for text in ["", "-1", "0", "1.12345", "abc"] {
            assert!(parse_amount(Some(text.to_owned())).is_err());
        }
    }

    #[test]
    fn dispute_does_not_require_an_amount() {
        let raw = RawTransaction {
            kind: RawTransactionKind::Dispute,
            client_id: 1,
            tx_id: 100,
            amount: None,
        };

        let transaction = raw.into_transaction().unwrap();

        assert!(matches!(transaction.kind, TransactionKind::Dispute,));
    }

    #[test]
    fn processes_rows_in_order_and_continues_after_rejected_withdrawal() {
        let input = concat!(
            "type,client,tx,amount\n",
            "deposit,1,100,10.0000\n",
            "withdrawal,1,101,20.0000\n",
            "withdrawal,1,102,8.0000\n",
            "dispute,1,100,\n",
        );
        let (engine, rejected) = process_csv(input.as_bytes()).unwrap();
        assert_eq!(rejected, 1);
        let account = engine.account(ClientId(1)).unwrap();
        assert_eq!(account.available(), Decimal::new(-8, 0));
        assert_eq!(account.held(), Decimal::new(10, 0));
        assert_eq!(account.total(), Some(Decimal::new(2, 0)));
    }
    #[test]
    fn accepts_dispute_without_trailing_amount_column() {
        let input = concat!(
            "type,client,tx,amount\n",
            "deposit,1,100,10.0\n",
            "dispute,1,100\n",
        );

        let (engine, rejected) = process_csv(input.as_bytes()).unwrap();

        assert_eq!(rejected, 0);

        let account = engine.account(ClientId(1)).unwrap();

        assert_eq!(account.available(), Decimal::ZERO);
        assert_eq!(account.held(), Decimal::new(10, 0));
        assert_eq!(account.total(), Some(Decimal::new(10, 0)));
    }
    #[test]
    fn rejects_deposit_without_amount_column() {
        let input = concat!("type,client,tx,amount\n", "deposit,1,100\n",);

        let result = process_csv(input.as_bytes());

        assert!(matches!(
            result,
            Err(ProcessingError::Input(InputError::MissingAmount)),
        ));
    }
    #[test]
    fn rejects_extra_columns() {
        let input = concat!("type,client,tx,amount\n", "deposit,1,100,10.0,unexpected\n",);

        assert!(matches!(
            process_csv(input.as_bytes()),
            Err(ProcessingError::Input(InputError::InvalidColumnCount,)),
        ));
    }

    #[test]
    fn rejects_incorrect_headers() {
        let input = concat!("type,client_id,tx_id,amount\n", "deposit,1,100,10.0\n",);

        assert!(matches!(
            process_csv(input.as_bytes()),
            Err(ProcessingError::Input(InputError::InvalidHeaders,)),
        ));
    }

    #[test]
    fn header_only_input_has_no_accounts() {
        let (engine, rejected) = process_csv("type,client,tx,amount\n".as_bytes()).unwrap();

        assert_eq!(engine.accounts().count(), 0);
        assert_eq!(rejected, 0);
    }
}
