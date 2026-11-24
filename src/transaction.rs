use rust_decimal::Decimal;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ClientId(pub u16);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TransactionId(pub u32);

#[derive(Debug)]
pub struct Transaction {
    pub client_id: ClientId,
    pub tx_id: TransactionId,
    pub kind: TransactionKind,
}

#[derive(Debug)]
pub enum TransactionKind {
    Deposit { amount: Decimal },
    Withdraw { amount: Decimal },
    Dispute,
    Resolve,
    ChargeBack,
}
