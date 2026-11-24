use rust_decimal::Decimal;
use std::result::Result;

#[derive(Debug, PartialEq, Eq)]
pub enum AccountError {
    Locked,
    InvalidAmount,
    Overflow,
    InsufficientAmount,
    InsufficientHeldFunds,
}

#[derive(Debug, Default)]
pub struct Account {
    available: Decimal,
    held: Decimal,
    locked: bool,
}

impl Account {
    pub fn available(&self) -> Decimal {
        self.available
    }
    pub fn held(&self) -> Decimal {
        self.held
    }

    pub fn locked(&self) -> bool {
        self.locked
    }
    pub fn total(&self) -> Option<Decimal> {
        exact_add(self.available, self.held)
    }
    pub fn deposit(&mut self, amount: Decimal) -> Result<(), AccountError> {
        if self.locked {
            return Err(AccountError::Locked);
        }

        if amount <= Decimal::ZERO || amount.scale() > 4 {
            return Err(AccountError::InvalidAmount);
        }

        let available = exact_add(self.available, amount).ok_or(AccountError::Overflow)?;
        exact_add(available, self.held).ok_or(AccountError::Overflow)?;
        self.available = available;
        Ok(())
    }

    pub fn withdraw(&mut self, amount: Decimal) -> Result<(), AccountError> {
        if self.locked {
            return Err(AccountError::Locked);
        }

        if amount <= Decimal::ZERO || amount.scale() > 4 {
            return Err(AccountError::InvalidAmount);
        }

        if amount > self.available {
            return Err(AccountError::InsufficientAmount);
        }

        let available = exact_sub(self.available, amount).ok_or(AccountError::Overflow)?;

        exact_add(available, self.held).ok_or(AccountError::Overflow)?;

        self.available = available;

        Ok(())
    }

    pub fn hold(&mut self, amount: Decimal) -> Result<(), AccountError> {
        if self.locked {
            return Err(AccountError::Locked);
        }

        if amount <= Decimal::ZERO || amount.scale() > 4 {
            return Err(AccountError::InvalidAmount);
        }

        let available = exact_sub(self.available, amount).ok_or(AccountError::Overflow)?;
        let held = exact_add(self.held, amount).ok_or(AccountError::Overflow)?;
        self.available = available;
        self.held = held;
        Ok(())
    }
    pub(crate) fn release(&mut self, amount: Decimal) -> Result<(), AccountError> {
        if self.locked {
            return Err(AccountError::Locked);
        }

        if amount <= Decimal::ZERO || amount.scale() > 4 {
            return Err(AccountError::InvalidAmount);
        }
        if amount > self.held {
            return Err(AccountError::InsufficientHeldFunds);
        }

        let available = exact_add(self.available, amount).ok_or(AccountError::Overflow)?;
        let held = exact_sub(self.held, amount).ok_or(AccountError::Overflow)?;
        self.available = available;
        self.held = held;
        Ok(())
    }

    pub(crate) fn chargeback(&mut self, amount: Decimal) -> Result<(), AccountError> {
        if self.locked {
            return Err(AccountError::Locked);
        }
        if amount <= Decimal::ZERO || amount.scale() > 4 {
            return Err(AccountError::InvalidAmount);
        }
        if amount > self.held {
            return Err(AccountError::InsufficientHeldFunds);
        }

        let held = exact_sub(self.held, amount).ok_or(AccountError::Overflow)?;
        exact_add(self.available, held).ok_or(AccountError::Overflow)?;
        self.held = held;
        self.locked = true;

        Ok(())
    }
}
fn units(value: Decimal) -> Option<i128> {
    let extra_places = 4_u32.checked_sub(value.scale())?;
    let multiplier = 10_i128.checked_pow(extra_places)?;

    value.mantissa().checked_mul(multiplier)
}

fn exact_add(left: Decimal, right: Decimal) -> Option<Decimal> {
    let expected = units(left)?.checked_add(units(right)?)?;
    let result = left.checked_add(right)?;

    if units(result)? == expected {
        Some(result)
    } else {
        None
    }
}

fn exact_sub(left: Decimal, right: Decimal) -> Option<Decimal> {
    let expected = units(left)?.checked_sub(units(right)?)?;
    let result = left.checked_sub(right)?;

    if units(result)? == expected {
        Some(result)
    } else {
        None
    }
}

#[cfg(test)]
mod test {
    use super::*;
    #[test]
    fn deposit_check() {
        let mut account = Account::default();
        let amount = Decimal::new(15_000, 4);

        assert_eq!(account.deposit(amount), Ok(()));
        assert_eq!(account.available(), amount);
        assert_eq!(account.held(), Decimal::ZERO);
        assert_eq!(account.total(), Some(amount));
    }
    #[test]
    fn overflow_check() {
        let mut account = Account::default();
        assert_eq!(account.deposit(Decimal::MAX), Ok(()));
        assert_eq!(account.deposit(Decimal::ONE), Err(AccountError::Overflow));
        assert_eq!(account.available(), Decimal::MAX);
    }

    #[test]
    fn withrawal_decreases_available_total_check() {
        let mut account = Account::default();
        account.deposit(Decimal::new(5, 0)).unwrap();

        assert_eq!(account.withdraw(Decimal::new(15, 1)), Ok(()));
        assert_eq!(account.available(), Decimal::new(35, 1));
        assert_eq!(account.held(), Decimal::ZERO);

        assert_eq!(account.total(), Some(Decimal::new(35, 1)));
    }

    #[test]
    fn insuffcient_funds_balance_unchanged() {
        let mut account = Account::default();
        account.deposit(Decimal::new(6, 0)).unwrap();

        assert_eq!(
            account.withdraw(Decimal::new(8, 0)),
            Err(AccountError::InsufficientAmount)
        );
        assert_eq!(account.available(), Decimal::new(6, 0));
        assert_eq!(account.total(), Some(Decimal::new(6, 0)));
    }

    #[test]
    fn deposit_rejects_amount_that_cannot_be_added_exactly() {
        let mut account = Account::default();

        account.deposit(Decimal::MAX).unwrap();

        let result = account.deposit(Decimal::new(1, 4)); // 0.0001

        assert_eq!(result, Err(AccountError::Overflow));
        assert_eq!(account.available(), Decimal::MAX);
        assert_eq!(account.held(), Decimal::ZERO);
    }

    #[test]
    fn withdraw_exact_available_balance_preserves_held_funds() {
        let mut account = Account {
            available: Decimal::new(5, 0),
            held: Decimal::new(2, 0),
            locked: false,
        };

        assert_eq!(account.withdraw(Decimal::new(5, 0)), Ok(()));

        assert_eq!(account.available(), Decimal::ZERO);
        assert_eq!(account.held(), Decimal::new(2, 0));
        assert_eq!(account.total(), Some(Decimal::new(2, 0)));
        assert!(!account.locked());
    }

    #[test]
    fn withdraw_rejects_when_total_covers_amount_but_available_does_not() {
        let mut account = Account {
            available: Decimal::new(2, 0),
            held: Decimal::new(8, 0),
            locked: false,
        };

        assert_eq!(
            account.withdraw(Decimal::new(3, 0)),
            Err(AccountError::InsufficientAmount),
        );

        assert_eq!(account.available(), Decimal::new(2, 0));
        assert_eq!(account.held(), Decimal::new(8, 0));
        assert_eq!(account.total(), Some(Decimal::new(10, 0)));
        assert!(!account.locked());
    }

    #[test]
    fn withdraw_rejects_when_candidate_total_loses_precision() {
        let held = Decimal::MAX - Decimal::ONE;
        let amount = Decimal::new(1, 4); // 0.0001
        let mut account = Account {
            available: Decimal::ONE,
            held,
            locked: false,
        };

        assert_eq!(account.total(), Some(Decimal::MAX));
        assert_eq!(
            exact_sub(account.available(), amount),
            Some(Decimal::new(9_999, 4)),
        );

        assert_eq!(account.withdraw(amount), Err(AccountError::Overflow));

        assert_eq!(account.available(), Decimal::ONE);
        assert_eq!(account.held(), held);
        assert_eq!(account.total(), Some(Decimal::MAX));
        assert!(!account.locked());
    }
}
