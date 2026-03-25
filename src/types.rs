use rust_decimal::Decimal;
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "lowercase")]
pub enum TransactionType {
    Deposit,
    Withdrawal,
    Dispute,
    Resolve,
    Chargeback,
}

#[derive(Debug, Deserialize)]
pub struct Transaction {
    pub r#type: TransactionType,
    pub client: u16,
    pub tx: u32,
    pub amount: Option<Decimal>,
}

/// Stored per deposit for dispute lookups.
/// No client_id needed — it lives inside that client's Account.
pub struct DepositRecord {
    pub amount: Decimal,
    pub disputed: bool,
}

/// Per-client account. Contains running balances AND that client's deposit history.
pub struct Account {
    pub available: Decimal,
    pub held: Decimal,
    pub locked: bool,
    /// Only deposits. Keyed by tx_id.
    /// Ownership is enforced by structure — you can only access
    /// your own deposits because they live inside your Account.
    pub deposits: HashMap<u32, DepositRecord>,
}

impl Account {
    pub fn new() -> Self {
        Account {
            available: Decimal::ZERO,
            held: Decimal::ZERO,
            locked: false,
            deposits: HashMap::new(),
        }
    }

    /// Total is derived, never stored.
    pub fn total(&self) -> Decimal {
        self.available + self.held
    }
}
