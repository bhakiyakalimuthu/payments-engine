use crate::account::{Account, AccountError};
use crate::transaction::{ClientId, Transaction, TransactionId, TransactionKind};
use rust_decimal::Decimal;
use std::collections::{hash_map::Entry, HashMap};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DepositState {
    Settled,
    Disputed,
    ChargedBack,
}

#[derive(Debug)]
struct DepositRecord {
    client_id: ClientId,
    amount: Decimal,
    state: DepositState,
}

#[derive(Debug)]
enum TransactionRecord {
    Deposit(DepositRecord),
    Withdraw,
}

#[derive(Debug, PartialEq, Eq)]
pub enum EngineError {
    AccountNotFound,
    DuplicateTransaction,
    Account(AccountError),
    MissingAccountForDeposit,
}

#[derive(Debug, Default)]
pub struct Engine {
    accounts: HashMap<ClientId, Account>,
    transactions: HashMap<TransactionId, TransactionRecord>,
}

impl Engine {
    pub fn deposit(
        &mut self,
        client_id: ClientId,
        tx_id: TransactionId,
        amount: Decimal,
    ) -> Result<(), EngineError> {
        if self.transactions.contains_key(&tx_id) {
            return Err(EngineError::DuplicateTransaction);
        }

        match self.accounts.entry(client_id) {
            Entry::Occupied(mut entry) => {
                entry
                    .get_mut()
                    .deposit(amount)
                    .map_err(EngineError::Account)?;
            }
            Entry::Vacant(entry) => {
                let mut account = Account::default();
                account.deposit(amount).map_err(EngineError::Account)?;
                entry.insert(account);
            }
        }

        self.transactions.insert(
            tx_id,
            TransactionRecord::Deposit(DepositRecord {
                client_id,
                amount,
                state: DepositState::Settled,
            }),
        );
        Ok(())
    }

    pub fn withdraw(
        &mut self,
        client_id: ClientId,
        tx_id: TransactionId,
        amount: Decimal,
    ) -> Result<(), EngineError> {
        if self.transactions.contains_key(&tx_id) {
            return Err(EngineError::DuplicateTransaction);
        }

        let account = self
            .accounts
            .get_mut(&client_id)
            .ok_or(EngineError::AccountNotFound)?;

        account.withdraw(amount).map_err(EngineError::Account)?;
        self.transactions.insert(tx_id, TransactionRecord::Withdraw);
        Ok(())
    }

    pub fn process(&mut self, transaction: Transaction) -> Result<(), EngineError> {
        let Transaction {
            client_id,
            tx_id,
            kind,
        } = transaction;
        match kind {
            TransactionKind::Deposit { amount } => self.deposit(client_id, tx_id, amount),
            TransactionKind::Withdraw { amount } => self.withdraw(client_id, tx_id, amount),
            TransactionKind::Dispute => self.dispute(client_id, tx_id),
            TransactionKind::Resolve => self.resolve(client_id, tx_id),
            TransactionKind::ChargeBack => self.chargeback(client_id, tx_id),
        }
    }
    pub fn dispute(
        &mut self,
        client_id: ClientId,
        tx_id: TransactionId,
    ) -> Result<(), EngineError> {
        let Some(TransactionRecord::Deposit(record)) = self.transactions.get_mut(&tx_id) else {
            return Ok(());
        };

        if record.client_id != client_id || record.state != DepositState::Settled {
            return Ok(());
        }

        let account = self
            .accounts
            .get_mut(&client_id)
            .ok_or(EngineError::MissingAccountForDeposit)?;

        account.hold(record.amount).map_err(EngineError::Account)?;

        record.state = DepositState::Disputed;

        Ok(())
    }
    pub fn resolve(
        &mut self,
        client_id: ClientId,
        tx_id: TransactionId,
    ) -> Result<(), EngineError> {
        let Some(TransactionRecord::Deposit(record)) = self.transactions.get_mut(&tx_id) else {
            return Ok(());
        };

        if record.client_id != client_id || record.state != DepositState::Disputed {
            return Ok(());
        }

        let account = self
            .accounts
            .get_mut(&client_id)
            .ok_or(EngineError::MissingAccountForDeposit)?;

        account
            .release(record.amount)
            .map_err(EngineError::Account)?;

        record.state = DepositState::Settled;

        Ok(())
    }
    pub fn chargeback(
        &mut self,
        client_id: ClientId,
        tx_id: TransactionId,
    ) -> Result<(), EngineError> {
        let Some(TransactionRecord::Deposit(record)) = self.transactions.get_mut(&tx_id) else {
            return Ok(());
        };

        if record.client_id != client_id || record.state != DepositState::Disputed {
            return Ok(());
        }

        let account = self
            .accounts
            .get_mut(&client_id)
            .ok_or(EngineError::MissingAccountForDeposit)?;
        account
            .chargeback(record.amount)
            .map_err(EngineError::Account)?;

        record.state = DepositState::ChargedBack;
        Ok(())
    }
    pub fn account(&self, client_id: ClientId) -> Option<&Account> {
        self.accounts.get(&client_id)
    }
    pub fn accounts(&self) -> impl Iterator<Item = (ClientId, &Account)> {
        self.accounts
            .iter()
            .map(|(&client_id, account)| (client_id, account))
    }
}

#[cfg(test)]
mod test {
    use super::*;
    #[test]
    fn engine_check() {
        let mut engine = Engine::default();
        engine
            .deposit(ClientId(1), TransactionId(100), Decimal::new(15, 1))
            .unwrap();
        engine
            .deposit(ClientId(2), TransactionId(300), Decimal::new(500, 0))
            .unwrap();
        engine
            .deposit(ClientId(1), TransactionId(200), Decimal::new(660, 2))
            .unwrap();

        let first = engine.account(ClientId(1)).unwrap();
        let second = engine.account(ClientId(2)).unwrap();

        assert_eq!(first.available(), Decimal::new(81, 1));
        assert_eq!(second.available(), Decimal::new(500, 0));
        assert!(engine.account(ClientId(6)).is_none());
    }

    #[test]
    fn duplicate_deposit_does_not_credit_another_account() {
        let mut engine = Engine::default();
        let amount = Decimal::new(10, 0);

        engine
            .deposit(ClientId(1), TransactionId(100), amount)
            .unwrap();

        let result = engine.deposit(ClientId(2), TransactionId(100), amount);

        assert_eq!(result, Err(EngineError::DuplicateTransaction));

        assert_eq!(engine.account(ClientId(1)).unwrap().available(), amount,);
        assert!(engine.account(ClientId(2)).is_none());
    }

    #[test]
    fn rejected_deposit_creates_neither_account_nor_history() {
        let mut engine = Engine::default();
        let client_id = ClientId(1);
        let tx_id = TransactionId(100);

        let result = engine.deposit(client_id, tx_id, Decimal::new(-5, 0));

        assert_eq!(
            result,
            Err(EngineError::Account(AccountError::InvalidAmount)),
        );
        assert!(engine.account(client_id).is_none());
        assert!(!engine.transactions.contains_key(&tx_id));
    }

    #[test]
    fn rejected_deposit_does_not_reserve_transaction_id() {
        let mut engine = Engine::default();
        let client_id = ClientId(1);
        let tx_id = TransactionId(100);

        assert_eq!(
            engine.deposit(client_id, tx_id, Decimal::new(-5, 0)),
            Err(EngineError::Account(AccountError::InvalidAmount)),
        );

        assert!(engine.account(client_id).is_none());

        let amount = Decimal::new(5, 0);

        assert_eq!(engine.deposit(client_id, tx_id, amount), Ok(()));
        assert_eq!(engine.account(client_id).unwrap().available(), amount,);
    }
    #[test]
    fn process_routes_deposits_and_withdrawals() {
        let mut engine = Engine::default();
        let client_id = ClientId(1);

        let deposit = Transaction {
            client_id,
            tx_id: TransactionId(100),
            kind: TransactionKind::Deposit {
                amount: Decimal::new(10, 0),
            },
        };

        let withdrawal = Transaction {
            client_id,
            tx_id: TransactionId(101),
            kind: TransactionKind::Withdraw {
                amount: Decimal::new(3, 0),
            },
        };

        assert_eq!(engine.process(deposit), Ok(()));
        assert_eq!(engine.process(withdrawal), Ok(()));

        let account = engine.account(client_id).unwrap();

        assert_eq!(account.available(), Decimal::new(7, 0));
        assert_eq!(account.total(), Some(Decimal::new(7, 0)));
    }

    #[test]
    fn dispute_holds_full_deposit_even_after_funds_are_spent() {
        let mut engine = Engine::default();
        let client_id = ClientId(1);
        let deposit_id = TransactionId(100);

        engine
            .deposit(client_id, deposit_id, Decimal::new(10, 0))
            .unwrap();

        engine
            .withdraw(client_id, TransactionId(101), Decimal::new(8, 0))
            .unwrap();

        // A different client cannot dispute this deposit.
        assert_eq!(engine.dispute(ClientId(2), deposit_id), Ok(()));
        assert_eq!(
            engine.account(client_id).unwrap().available(),
            Decimal::new(2, 0),
        );

        assert_eq!(engine.dispute(client_id, deposit_id), Ok(()));

        // Repeating the dispute must not hold the money twice.
        assert_eq!(engine.dispute(client_id, deposit_id), Ok(()));

        let account = engine.account(client_id).unwrap();

        assert_eq!(account.available(), Decimal::new(-8, 0));
        assert_eq!(account.held(), Decimal::new(10, 0));
        assert_eq!(account.total(), Some(Decimal::new(2, 0)));
    }
    #[test]
    fn resolve_restores_funds_after_dispute_of_spent_deposit() {
        let mut engine = Engine::default();
        let client_id = ClientId(1);
        let deposit_id = TransactionId(100);

        engine
            .deposit(client_id, deposit_id, Decimal::new(10, 0))
            .unwrap();

        engine
            .withdraw(client_id, TransactionId(101), Decimal::new(8, 0))
            .unwrap();

        engine.dispute(client_id, deposit_id).unwrap();

        // another client cannot release these funds
        engine.resolve(ClientId(2), deposit_id).unwrap();

        {
            let account = engine.account(client_id).unwrap();
            assert_eq!(account.available(), Decimal::new(-8, 0));
            assert_eq!(account.held(), Decimal::new(10, 0));
        }

        engine.resolve(client_id, deposit_id).unwrap();

        // second resolve should not credit the account again
        engine.resolve(client_id, deposit_id).unwrap();

        let account = engine.account(client_id).unwrap();

        assert_eq!(account.available(), Decimal::new(2, 0));
        assert_eq!(account.held(), Decimal::ZERO);
        assert_eq!(account.total(), Some(Decimal::new(2, 0)));
    }
    #[test]
    fn chargeback_of_spent_deposit_creates_debt_and_locks_account() {
        let mut engine = Engine::default();
        let client_id = ClientId(1);
        let deposit_id = TransactionId(100);

        engine
            .deposit(client_id, deposit_id, Decimal::new(10, 0))
            .unwrap();

        engine
            .withdraw(client_id, TransactionId(101), Decimal::new(8, 0))
            .unwrap();

        engine.dispute(client_id, deposit_id).unwrap();
        engine.chargeback(client_id, deposit_id).unwrap();

        // repeated or invalid txs cannot reverse the chargeback
        engine.chargeback(client_id, deposit_id).unwrap();
        engine.resolve(client_id, deposit_id).unwrap();
        engine.dispute(client_id, deposit_id).unwrap();

        assert_eq!(
            engine.deposit(client_id, TransactionId(102), Decimal::ONE,),
            Err(EngineError::Account(AccountError::Locked)),
        );

        assert_eq!(
            engine.withdraw(client_id, TransactionId(103), Decimal::ONE,),
            Err(EngineError::Account(AccountError::Locked)),
        );

        let account = engine.account(client_id).unwrap();

        assert_eq!(account.available(), Decimal::new(-8, 0));
        assert_eq!(account.held(), Decimal::ZERO);
        assert_eq!(account.total(), Some(Decimal::new(-8, 0)));
        assert!(account.locked());
    }

    #[test]
    fn undisputed_deposit_cannot_be_resolved_or_charged_back() {
        let mut engine = Engine::default();
        let client_id = ClientId(1);
        let tx_id = TransactionId(100);
        let amount = Decimal::new(10, 0);

        engine.deposit(client_id, tx_id, amount).unwrap();

        engine.resolve(client_id, tx_id).unwrap();
        engine.chargeback(client_id, tx_id).unwrap();

        let account = engine.account(client_id).unwrap();

        assert_eq!(account.available(), amount);
        assert_eq!(account.held(), Decimal::ZERO);
        assert_eq!(account.total(), Some(amount));
        assert!(!account.locked());
    }

    #[test]
    fn unknown_transactions_and_withdrawals_cannot_be_disputed() {
        let mut engine = Engine::default();
        let client_id = ClientId(1);
        let withdrawal_id = TransactionId(101);
        let unknown_id = TransactionId(999);

        engine
            .deposit(client_id, TransactionId(100), Decimal::new(10, 0))
            .unwrap();

        engine
            .withdraw(client_id, withdrawal_id, Decimal::new(3, 0))
            .unwrap();

        for tx_id in [withdrawal_id, unknown_id] {
            engine.dispute(client_id, tx_id).unwrap();
            engine.resolve(client_id, tx_id).unwrap();
            engine.chargeback(client_id, tx_id).unwrap();
        }

        let account = engine.account(client_id).unwrap();

        assert_eq!(account.available(), Decimal::new(7, 0));
        assert_eq!(account.held(), Decimal::ZERO);
        assert_eq!(account.total(), Some(Decimal::new(7, 0)));
        assert!(!account.locked());
    }

    #[test]
    fn resolution_releases_only_the_referenced_deposit() {
        let mut engine = Engine::default();
        let client_id = ClientId(1);
        let first_id = TransactionId(100);
        let second_id = TransactionId(101);

        engine
            .deposit(client_id, first_id, Decimal::new(10, 0))
            .unwrap();

        engine
            .deposit(client_id, second_id, Decimal::new(5, 0))
            .unwrap();

        engine.dispute(client_id, first_id).unwrap();
        engine.dispute(client_id, second_id).unwrap();

        engine.resolve(client_id, first_id).unwrap();

        engine.resolve(client_id, first_id).unwrap();

        let account = engine.account(client_id).unwrap();

        assert_eq!(account.available(), Decimal::new(10, 0));
        assert_eq!(account.held(), Decimal::new(5, 0));
        assert_eq!(account.total(), Some(Decimal::new(15, 0)));
    }
    #[test]
    fn wrong_client_cannot_charge_back_another_clients_deposit() {
        let mut engine = Engine::default();
        let owner = ClientId(1);
        let other = ClientId(2);
        let tx_id = TransactionId(100);

        engine.deposit(owner, tx_id, Decimal::new(10, 0)).unwrap();

        engine
            .deposit(other, TransactionId(101), Decimal::new(5, 0))
            .unwrap();

        engine.dispute(owner, tx_id).unwrap();
        engine.chargeback(other, tx_id).unwrap();

        let account = engine.account(owner).unwrap();
        assert_eq!(account.available(), Decimal::ZERO);
        assert_eq!(account.held(), Decimal::new(10, 0));
        assert_eq!(account.total(), Some(Decimal::new(10, 0)));
        assert!(!account.locked());

        let account = engine.account(other).unwrap();
        assert_eq!(account.available(), Decimal::new(5, 0));
        assert_eq!(account.held(), Decimal::ZERO);
        assert!(!account.locked());
    }
    #[test]
    fn withdrawal_is_rejected_when_available_balance_is_negative() {
        let mut engine = Engine::default();
        let client_id = ClientId(1);
        let tx_id = TransactionId(100);

        engine
            .deposit(client_id, tx_id, Decimal::new(10, 0))
            .unwrap();

        engine
            .withdraw(client_id, TransactionId(101), Decimal::new(8, 0))
            .unwrap();

        engine.dispute(client_id, tx_id).unwrap();

        assert_eq!(
            engine.withdraw(client_id, TransactionId(102), Decimal::ONE),
            Err(EngineError::Account(AccountError::InsufficientAmount)),
        );

        let account = engine.account(client_id).unwrap();
        assert_eq!(account.available(), Decimal::new(-8, 0));
        assert_eq!(account.held(), Decimal::new(10, 0));
        assert_eq!(account.total(), Some(Decimal::new(2, 0)));
    }
    #[test]
    fn resolved_deposit_can_be_disputed_again() {
        let mut engine = Engine::default();
        let client_id = ClientId(1);
        let tx_id = TransactionId(100);

        engine
            .deposit(client_id, tx_id, Decimal::new(10, 0))
            .unwrap();

        engine.dispute(client_id, tx_id).unwrap();
        engine.resolve(client_id, tx_id).unwrap();
        engine.dispute(client_id, tx_id).unwrap();

        let account = engine.account(client_id).unwrap();
        assert_eq!(account.available(), Decimal::ZERO);
        assert_eq!(account.held(), Decimal::new(10, 0));
        assert_eq!(account.total(), Some(Decimal::new(10, 0)));
    }
    #[test]
    fn locked_account_keeps_other_disputed_funds_held() {
        let mut engine = Engine::default();
        let client_id = ClientId(1);
        let first_id = TransactionId(100);
        let second_id = TransactionId(101);

        engine
            .deposit(client_id, first_id, Decimal::new(10, 0))
            .unwrap();

        engine
            .deposit(client_id, second_id, Decimal::new(5, 0))
            .unwrap();

        engine.dispute(client_id, first_id).unwrap();
        engine.dispute(client_id, second_id).unwrap();
        engine.chargeback(client_id, first_id).unwrap();

        assert_eq!(
            engine.resolve(client_id, second_id),
            Err(EngineError::Account(AccountError::Locked)),
        );

        assert_eq!(
            engine.chargeback(client_id, second_id),
            Err(EngineError::Account(AccountError::Locked)),
        );

        let account = engine.account(client_id).unwrap();
        assert_eq!(account.available(), Decimal::ZERO);
        assert_eq!(account.held(), Decimal::new(5, 0));
        assert_eq!(account.total(), Some(Decimal::new(5, 0)));
        assert!(account.locked());
    }
    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn failed_first_deposit_creates_no_account_and_leaves_id_reusable() {
            let mut engine = Engine::default();
            let client = ClientId(1);
            let tx = TransactionId(10);

            assert_eq!(
                engine.deposit(client, tx, Decimal::ZERO),
                Err(EngineError::Account(AccountError::InvalidAmount)),
            );
            assert!(engine.account(client).is_none());
            assert!(!engine.transactions.contains_key(&tx));

            assert_eq!(engine.deposit(client, tx, Decimal::ONE), Ok(()));
            assert_eq!(engine.account(client).unwrap().available(), Decimal::ONE);
        }

        #[test]
        fn failed_withdrawal_can_succeed_with_same_id_after_funding() {
            let mut engine = Engine::default();
            let client = ClientId(1);
            let withdrawal = TransactionId(20);
            let amount = Decimal::new(2, 0);

            engine
                .deposit(client, TransactionId(10), Decimal::ONE)
                .unwrap();
            assert_eq!(
                engine.withdraw(client, withdrawal, amount),
                Err(EngineError::Account(AccountError::InsufficientAmount)),
            );
            assert_eq!(engine.account(client).unwrap().available(), Decimal::ONE);
            assert!(!engine.transactions.contains_key(&withdrawal));

            engine
                .deposit(client, TransactionId(11), Decimal::ONE)
                .unwrap();
            assert_eq!(engine.withdraw(client, withdrawal, amount), Ok(()));
            assert_eq!(engine.account(client).unwrap().available(), Decimal::ZERO);
            assert!(matches!(
                engine.transactions.get(&withdrawal),
                Some(TransactionRecord::Withdraw),
            ));
        }

        #[test]
        fn successful_withdrawal_reserves_id_across_clients_and_kinds() {
            let mut engine = Engine::default();
            let first_client = ClientId(1);
            let second_client = ClientId(2);
            let withdrawal = TransactionId(20);

            engine
                .deposit(first_client, TransactionId(10), Decimal::ONE)
                .unwrap();
            engine
                .withdraw(first_client, withdrawal, Decimal::ONE)
                .unwrap();

            assert_eq!(
                engine.deposit(second_client, withdrawal, Decimal::ONE),
                Err(EngineError::DuplicateTransaction),
            );
            assert!(engine.account(second_client).is_none());
        }

        #[test]
        fn dispute_requires_matching_client_and_can_reopen_after_resolve() {
            let mut engine = Engine::default();
            let client = ClientId(1);
            let other_client = ClientId(2);
            let tx = TransactionId(10);
            let amount = Decimal::new(10, 0);

            engine.deposit(client, tx, amount).unwrap();

            assert_eq!(engine.dispute(other_client, tx), Ok(()));
            assert_eq!(engine.account(client).unwrap().held(), Decimal::ZERO);
            assert!(engine.account(other_client).is_none());

            engine.dispute(client, tx).unwrap();
            engine.dispute(client, tx).unwrap();
            assert_eq!(engine.account(client).unwrap().available(), Decimal::ZERO);
            assert_eq!(engine.account(client).unwrap().held(), amount);

            engine.resolve(client, tx).unwrap();
            assert_eq!(engine.account(client).unwrap().available(), amount);
            assert_eq!(engine.account(client).unwrap().held(), Decimal::ZERO);

            engine.dispute(client, tx).unwrap();
            assert_eq!(engine.account(client).unwrap().available(), Decimal::ZERO);
            assert_eq!(engine.account(client).unwrap().held(), amount);
        }

        #[test]
        fn chargeback_freezes_other_open_dispute() {
            let mut engine = Engine::default();
            let client = ClientId(1);
            let first = TransactionId(10);
            let second = TransactionId(11);
            let remaining_hold = Decimal::new(5, 0);

            engine.deposit(client, first, Decimal::new(10, 0)).unwrap();
            engine.deposit(client, second, remaining_hold).unwrap();
            engine.dispute(client, first).unwrap();
            engine.dispute(client, second).unwrap();
            engine.chargeback(client, first).unwrap();

            assert_eq!(
                engine.resolve(client, second),
                Err(EngineError::Account(AccountError::Locked)),
            );

            let account = engine.account(client).unwrap();
            assert!(account.locked());
            assert_eq!(account.available(), Decimal::ZERO);
            assert_eq!(account.held(), remaining_hold);
            assert_eq!(account.total(), Some(remaining_hold));
            assert!(matches!(
                engine.transactions.get(&second),
                Some(TransactionRecord::Deposit(DepositRecord {
                    state: DepositState::Disputed,
                    ..
                })),
            ));
        }

        #[test]
        fn failed_hold_leaves_balances_and_deposit_state_unchanged() {
            let mut engine = Engine::default();
            let client = ClientId(1);
            let disputed_tx = TransactionId(10);
            let smallest_unit = Decimal::new(1, 4);

            engine.deposit(client, disputed_tx, smallest_unit).unwrap();
            engine
                .withdraw(client, TransactionId(11), smallest_unit)
                .unwrap();
            engine
                .deposit(client, TransactionId(12), Decimal::MAX)
                .unwrap();

            assert_eq!(
                engine.dispute(client, disputed_tx),
                Err(EngineError::Account(AccountError::Overflow)),
            );

            let account = engine.account(client).unwrap();
            assert_eq!(account.available(), Decimal::MAX);
            assert_eq!(account.held(), Decimal::ZERO);
            assert_eq!(account.total(), Some(Decimal::MAX));
            assert!(matches!(
                engine.transactions.get(&disputed_tx),
                Some(TransactionRecord::Deposit(DepositRecord {
                    state: DepositState::Settled,
                    ..
                })),
            ));
        }

        #[test]
        fn missing_account_for_recorded_deposit_is_an_invariant_error() {
            let mut engine = Engine::default();
            let client = ClientId(1);
            let settled = TransactionId(10);
            let disputed = TransactionId(11);

            engine.deposit(client, settled, Decimal::ONE).unwrap();
            engine.deposit(client, disputed, Decimal::ONE).unwrap();
            engine.dispute(client, disputed).unwrap();

            // Simulate inconsistent engine state that public operations cannot create.
            assert!(engine.accounts.remove(&client).is_some());

            assert_eq!(
                engine.withdraw(client, TransactionId(12), Decimal::ONE),
                Err(EngineError::AccountNotFound),
            );
            assert_eq!(
                engine.dispute(client, settled),
                Err(EngineError::MissingAccountForDeposit),
            );
            assert_eq!(
                engine.resolve(client, disputed),
                Err(EngineError::MissingAccountForDeposit),
            );
            assert_eq!(
                engine.chargeback(client, disputed),
                Err(EngineError::MissingAccountForDeposit),
            );
        }
    }
}
