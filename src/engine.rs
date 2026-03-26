use std::collections::HashMap;
use std::io;

use rust_decimal::Decimal;

use crate::types::*;

pub struct Engine {
    accounts: HashMap<u16, Account>,
}

impl Engine {
    pub fn new() -> Self {
        Engine {
            accounts: HashMap::new(),
        }
    }

    pub fn process<R: io::Read>(&mut self, reader: R) -> Result<(), Box<dyn std::error::Error>> {
        let mut csv_reader = csv::ReaderBuilder::new()
            .trim(csv::Trim::All)
            .flexible(true)
            .from_reader(reader);

        for (row_num, result) in csv_reader.deserialize().enumerate() {
            let tx: Transaction = match result {
                Ok(tx) => tx,
                Err(e) => {
                    eprintln!("warning: skipping row {}: {}", row_num + 2, e);
                    continue;
                }
            };

            self.process_transaction(tx);
        }

        Ok(())
    }

    fn process_transaction(&mut self, tx: Transaction) {
        // Locked accounts reject everything
        if let Some(account) = self.accounts.get(&tx.client)
            && account.locked
        {
            return;
        }

        match tx.r#type {
            TransactionType::Deposit => self.deposit(tx.client, tx.tx, tx.amount),
            TransactionType::Withdrawal => self.withdrawal(tx.client, tx.amount),
            TransactionType::Dispute => self.dispute(tx.client, tx.tx),
            TransactionType::Resolve => self.resolve(tx.client, tx.tx),
            TransactionType::Chargeback => self.chargeback(tx.client, tx.tx),
        }
    }

    fn deposit(&mut self, client: u16, tx_id: u32, amount: Option<Decimal>) {
        let amount = match amount {
            Some(a) if a > Decimal::ZERO => a,
            _ => return,
        };

        let account = self.accounts.entry(client).or_insert_with(Account::new);

        // Duplicate tx_id check — first deposit wins
        if account.deposits.contains_key(&tx_id) {
            return;
        }

        account.available += amount;
        account.deposits.insert(
            tx_id,
            DepositRecord {
                amount,
                disputed: false,
            },
        );
    }

    fn withdrawal(&mut self, client: u16, amount: Option<Decimal>) {
        let amount = match amount {
            Some(a) if a > Decimal::ZERO => a,
            _ => return,
        };

        let account = match self.accounts.get_mut(&client) {
            Some(a) => a,
            None => return,
        };

        if account.available < amount {
            return;
        }

        account.available -= amount;
    }

    fn dispute(&mut self, client: u16, tx_id: u32) {
        let account = match self.accounts.get_mut(&client) {
            Some(a) => a,
            None => return,
        };

        let deposit = match account.deposits.get_mut(&tx_id) {
            Some(d) => d,
            None => return,
        };

        if deposit.disputed {
            return;
        }

        let amount = deposit.amount;
        deposit.disputed = true;

        account.available -= amount;
        account.held += amount;
    }

    fn resolve(&mut self, client: u16, tx_id: u32) {
        let account = match self.accounts.get_mut(&client) {
            Some(a) => a,
            None => return,
        };

        let deposit = match account.deposits.get_mut(&tx_id) {
            Some(d) => d,
            None => return,
        };

        if !deposit.disputed {
            return;
        }

        let amount = deposit.amount;
        deposit.disputed = false;

        account.held -= amount;
        account.available += amount;
    }

    fn chargeback(&mut self, client: u16, tx_id: u32) {
        let account = match self.accounts.get_mut(&client) {
            Some(a) => a,
            None => return,
        };

        let deposit = match account.deposits.get(&tx_id) {
            Some(d) => d,
            None => return,
        };

        if !deposit.disputed {
            return;
        }

        let amount = deposit.amount;

        account.held -= amount;
        account.locked = true;
    }

    pub fn output<W: io::Write>(&self, writer: W) -> Result<(), Box<dyn std::error::Error>> {
        let mut csv_writer = csv::Writer::from_writer(writer);

        csv_writer.write_record(["client", "available", "held", "total", "locked"])?;

        let mut sorted_accounts: Vec<_> = self.accounts.iter().collect();
        sorted_accounts.sort_by_key(|&(&id, _)| id);

        for (&client_id, account) in sorted_accounts {
            csv_writer.write_record(&[
                client_id.to_string(),
                account.available.round_dp(4).normalize().to_string(),
                account.held.round_dp(4).normalize().to_string(),
                account.total().round_dp(4).normalize().to_string(),
                account.locked.to_string(),
            ])?;
        }

        csv_writer.flush()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    fn run(csv_input: &str) -> Engine {
        let mut engine = Engine::new();
        engine.process(csv_input.as_bytes()).unwrap();
        engine
    }

    #[allow(dead_code)]
    fn output_string(engine: &Engine) -> String {
        let mut buf = Vec::new();
        engine.output(&mut buf).unwrap();
        String::from_utf8(buf).unwrap()
    }

    #[test]
    fn test_basic_deposit() {
        let engine = run("type,client,tx,amount\ndeposit,1,1,1.0\n");
        let account = engine.accounts.get(&1).unwrap();
        assert_eq!(account.available, dec!(1.0));
        assert_eq!(account.held, Decimal::ZERO);
        assert!(!account.locked);
    }

    #[test]
    fn test_basic_withdrawal() {
        let engine = run("type,client,tx,amount\ndeposit,1,1,10.0\nwithdrawal,1,2,4.0\n");
        let account = engine.accounts.get(&1).unwrap();
        assert_eq!(account.available, dec!(6.0));
    }

    #[test]
    fn test_withdrawal_insufficient_funds() {
        let engine = run("type,client,tx,amount\ndeposit,1,1,5.0\nwithdrawal,1,2,10.0\n");
        let account = engine.accounts.get(&1).unwrap();
        assert_eq!(account.available, dec!(5.0));
    }

    #[test]
    fn test_dispute_and_resolve() {
        let engine = run("type,client,tx,amount\ndeposit,1,1,10.0\ndispute,1,1,\nresolve,1,1,\n");
        let account = engine.accounts.get(&1).unwrap();
        assert_eq!(account.available, dec!(10.0));
        assert_eq!(account.held, Decimal::ZERO);
        assert!(!account.locked);
    }

    #[test]
    fn test_dispute_and_chargeback() {
        let engine =
            run("type,client,tx,amount\ndeposit,1,1,10.0\ndispute,1,1,\nchargeback,1,1,\n");
        let account = engine.accounts.get(&1).unwrap();
        assert_eq!(account.available, Decimal::ZERO);
        assert_eq!(account.held, Decimal::ZERO);
        assert_eq!(account.total(), Decimal::ZERO);
        assert!(account.locked);
    }

    #[test]
    fn test_dispute_nonexistent_tx() {
        let engine = run("type,client,tx,amount\ndeposit,1,1,10.0\ndispute,1,99,\n");
        let account = engine.accounts.get(&1).unwrap();
        assert_eq!(account.available, dec!(10.0));
        assert_eq!(account.held, Decimal::ZERO);
    }

    #[test]
    fn test_double_dispute() {
        let engine = run("type,client,tx,amount\ndeposit,1,1,50.0\ndispute,1,1,\ndispute,1,1,\n");
        let account = engine.accounts.get(&1).unwrap();
        assert_eq!(account.available, Decimal::ZERO);
        assert_eq!(account.held, dec!(50.0));
    }

    #[test]
    fn test_resolve_without_dispute() {
        let engine = run("type,client,tx,amount\ndeposit,1,1,10.0\nresolve,1,1,\n");
        let account = engine.accounts.get(&1).unwrap();
        assert_eq!(account.available, dec!(10.0));
        assert_eq!(account.held, Decimal::ZERO);
    }

    #[test]
    fn test_chargeback_without_dispute() {
        let engine = run("type,client,tx,amount\ndeposit,1,1,10.0\nchargeback,1,1,\n");
        let account = engine.accounts.get(&1).unwrap();
        assert_eq!(account.available, dec!(10.0));
        assert!(!account.locked);
    }

    #[test]
    fn test_locked_account_rejects_ops() {
        let engine = run(
            "type,client,tx,amount\ndeposit,1,1,100.0\ndispute,1,1,\nchargeback,1,1,\ndeposit,1,2,50.0\nwithdrawal,1,3,10.0\n",
        );
        let account = engine.accounts.get(&1).unwrap();
        assert_eq!(account.available, Decimal::ZERO);
        assert_eq!(account.held, Decimal::ZERO);
        assert!(account.locked);
    }

    #[test]
    fn test_duplicate_tx_id() {
        let engine = run("type,client,tx,amount\ndeposit,1,1,10.0\ndeposit,1,1,999.0\n");
        let account = engine.accounts.get(&1).unwrap();
        assert_eq!(account.available, dec!(10.0));
    }

    #[test]
    fn test_precision() {
        let engine = run(
            "type,client,tx,amount\ndeposit,1,1,1.1111\ndeposit,1,2,2.2222\ndeposit,1,3,3.3333\nwithdrawal,1,4,0.0001\n",
        );
        let account = engine.accounts.get(&1).unwrap();
        assert_eq!(account.available, dec!(6.6665));
    }

    #[test]
    fn test_whitespace() {
        let engine = run("type , client , tx , amount\n  deposit , 1 , 1 , 5.0  \n");
        let account = engine.accounts.get(&1).unwrap();
        assert_eq!(account.available, dec!(5.0));
    }

    #[test]
    fn test_spec_example() {
        let engine = run(
            "type, client, tx, amount\ndeposit, 1, 1, 1.0\ndeposit, 2, 2, 2.0\ndeposit, 1, 3, 2.0\nwithdrawal, 1, 4, 1.5\nwithdrawal, 2, 5, 3.0\n",
        );
        let c1 = engine.accounts.get(&1).unwrap();
        assert_eq!(c1.available, dec!(1.5));
        assert_eq!(c1.total(), dec!(1.5));

        let c2 = engine.accounts.get(&2).unwrap();
        assert_eq!(c2.available, dec!(2.0));
        assert_eq!(c2.total(), dec!(2.0));
    }

    #[test]
    fn test_negative_available_from_dispute() {
        let engine = run(
            "type,client,tx,amount\ndeposit,1,1,50.0\ndeposit,1,2,30.0\ndispute,1,1,\nwithdrawal,1,3,20.0\ndispute,1,2,\n",
        );
        let account = engine.accounts.get(&1).unwrap();
        assert_eq!(account.available, dec!(-20.0));
        assert_eq!(account.held, dec!(80.0));
        assert_eq!(account.total(), dec!(60.0));
    }

    #[test]
    fn test_chargeback_after_resolve() {
        let engine = run(
            "type,client,tx,amount\ndeposit,1,1,50.0\ndispute,1,1,\nresolve,1,1,\nchargeback,1,1,\n",
        );
        let account = engine.accounts.get(&1).unwrap();
        assert_eq!(account.available, dec!(50.0));
        assert_eq!(account.held, Decimal::ZERO);
        assert!(!account.locked);
    }

    #[test]
    fn test_withdrawal_nonexistent_client() {
        let engine = run("type,client,tx,amount\nwithdrawal,1,1,10.0\n");
        // Client 1 was never created — withdrawal ignored, no account created
        assert!(engine.accounts.get(&1).is_none());
    }

    #[test]
    fn test_empty_csv() {
        let engine = run("type,client,tx,amount\n");
        assert!(engine.accounts.is_empty());
    }

    #[test]
    fn test_negative_amount() {
        let engine = run("type,client,tx,amount\ndeposit,1,1,-5.0\ndeposit,1,2,10.0\n");
        let account = engine.accounts.get(&1).unwrap();
        // Negative deposit ignored, only the 10.0 deposit counts
        assert_eq!(account.available, dec!(10.0));
    }

    #[test]
    fn test_zero_amount() {
        let engine = run("type,client,tx,amount\ndeposit,1,1,0.0\ndeposit,1,2,10.0\n");
        let account = engine.accounts.get(&1).unwrap();
        // Zero deposit ignored, only the 10.0 deposit counts
        assert_eq!(account.available, dec!(10.0));
    }

    #[test]
    fn test_redispute_after_resolve() {
        let engine = run(
            "type,client,tx,amount\ndeposit,1,1,50.0\ndispute,1,1,\nresolve,1,1,\ndispute,1,1,\n",
        );
        let account = engine.accounts.get(&1).unwrap();
        // After resolve, the tx is no longer disputed. Re-disputing should work.
        assert_eq!(account.available, Decimal::ZERO);
        assert_eq!(account.held, dec!(50.0));
    }

    #[test]
    fn test_mixed_valid_and_invalid_rows() {
        let engine = run(
            "type,client,tx,amount\ndeposit,1,1,10.0\ngarbage,row,here\ndeposit,1,2,5.0\n,,,\nwithdrawal,1,3,3.0\n",
        );
        let account = engine.accounts.get(&1).unwrap();
        // Invalid rows skipped, valid rows processed: 10 + 5 - 3 = 12
        assert_eq!(account.available, dec!(12.0));
    }

    #[test]
    fn test_large_decimal_values() {
        let engine = run(
            "type,client,tx,amount\ndeposit,1,1,999999999999.9999\ndeposit,1,2,0.0001\nwithdrawal,1,3,1000000000000.0000\n",
        );
        let account = engine.accounts.get(&1).unwrap();
        // 999999999999.9999 + 0.0001 - 1000000000000.0 = 0
        assert_eq!(account.available, Decimal::ZERO);
    }
}
