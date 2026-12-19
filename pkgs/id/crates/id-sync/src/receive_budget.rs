//! Local admission accounting for one receiving share (#5800 §5).
//!
//! Pass measurements of a whole verified chunk or update, not a claimed remote
//! total. On pause the caller keeps its last committed position. This helper
//! does not parse a stream, persist a position, or implement resume.

/// Which local cap would be exceeded by the next complete unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReceivePause {
    /// The next unit would exceed the remaining object allowance.
    ObjectLimit,
    /// The next unit would exceed the remaining byte allowance.
    ByteLimit,
}

/// The locally chosen remaining allowance for one transfer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReceiveBudget {
    remaining_objects: u64,
    remaining_bytes: u64,
}

impl ReceiveBudget {
    /// Creates a new receiving-side budget with the given object and byte caps.
    #[must_use]
    pub const fn new(max_objects: u64, max_bytes: u64) -> Self {
        Self {
            remaining_objects: max_objects,
            remaining_bytes: max_bytes,
        }
    }

    /// Returns the remaining object allowance for this transfer.
    #[must_use]
    pub const fn remaining_objects(&self) -> u64 {
        self.remaining_objects
    }

    /// Returns the remaining byte allowance for this transfer.
    #[must_use]
    pub const fn remaining_bytes(&self) -> u64 {
        self.remaining_bytes
    }

    /// Returns `true` when either the object or byte allowance has reached zero.
    #[must_use]
    pub const fn is_exhausted(&self) -> bool {
        self.remaining_objects == 0 || self.remaining_bytes == 0
    }

    /// Charges the complete unit or leaves the budget unchanged.
    ///
    /// An exact fit is accepted. A denied unit is neither truncated nor
    /// partially charged. The pause reason is for local use, not the wire.
    ///
    /// # Errors
    /// Returns the first exhausted dimension, object count before bytes.
    pub fn accept(&mut self, objects: u64, bytes: u64) -> Result<(), ReceivePause> {
        let remaining_objects = self
            .remaining_objects
            .checked_sub(objects)
            .ok_or(ReceivePause::ObjectLimit)?;
        let remaining_bytes = self
            .remaining_bytes
            .checked_sub(bytes)
            .ok_or(ReceivePause::ByteLimit)?;
        self.remaining_objects = remaining_objects;
        self.remaining_bytes = remaining_bytes;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_unit_can_use_the_exact_remaining_budget() {
        let mut budget = ReceiveBudget::new(3, 90);
        assert_eq!(budget.accept(1, 10), Ok(()));
        assert_eq!(budget.accept(2, 80), Ok(()));
        assert_eq!(budget.accept(1, 0), Err(ReceivePause::ObjectLimit));
        assert_eq!(budget.accept(0, 1), Err(ReceivePause::ByteLimit));
    }

    #[test]
    fn paused_units_do_not_spend_either_dimension() {
        let mut budget = ReceiveBudget::new(2, 40);
        let before = budget;
        assert_eq!(budget.accept(3, 10), Err(ReceivePause::ObjectLimit));
        assert_eq!(budget, before);
        assert_eq!(budget.accept(1, 41), Err(ReceivePause::ByteLimit));
        assert_eq!(budget, before);
        assert_eq!(budget.accept(2, 40), Ok(()));
    }

    #[test]
    fn extreme_values_do_not_wrap_and_reopen_capacity() {
        let mut budget = ReceiveBudget::new(u64::MAX, u64::MAX);
        assert_eq!(budget.accept(0, u64::MAX), Ok(()));
        assert_eq!(budget.accept(u64::MAX, 1), Err(ReceivePause::ByteLimit));
        assert_eq!(budget.accept(u64::MAX, 0), Ok(()));
        assert_eq!(budget, ReceiveBudget::new(0, 0));
    }

    #[test]
    fn accessors_report_remaining_headroom_and_exhaustion() {
        let mut budget = ReceiveBudget::new(3, 128);
        assert_eq!(budget.remaining_objects(), 3);
        assert_eq!(budget.remaining_bytes(), 128);
        assert!(!budget.is_exhausted());

        assert_eq!(budget.accept(1, 28), Ok(()));
        assert_eq!(budget.remaining_objects(), 2);
        assert_eq!(budget.remaining_bytes(), 100);
        assert!(!budget.is_exhausted());

        // A denied unit leaves headroom unchanged.
        assert_eq!(budget.accept(0, 101), Err(ReceivePause::ByteLimit));
        assert_eq!(budget.remaining_objects(), 2);
        assert_eq!(budget.remaining_bytes(), 100);
        assert!(!budget.is_exhausted());

        // Exhausting bytes alone marks the budget exhausted for non-empty chunks.
        assert_eq!(budget.accept(1, 100), Ok(()));
        assert_eq!(budget.remaining_objects(), 1);
        assert_eq!(budget.remaining_bytes(), 0);
        assert!(budget.is_exhausted());
    }
}
