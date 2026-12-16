//! Local admission accounting for one receiving share (#5800 §5).
//!
//! Pass measurements of a whole verified chunk or update, not a claimed remote
//! total. On pause the caller keeps its last committed position. This helper
//! does not parse a stream, persist a position, or implement resume.

/// Which local cap would be exceeded by the next complete unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReceivePause {
    ObjectLimit,
    ByteLimit,
}

/// The locally chosen remaining allowance for one transfer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReceiveBudget {
    remaining_objects: u64,
    remaining_bytes: u64,
}

impl ReceiveBudget {
    #[must_use]
    pub const fn new(max_objects: u64, max_bytes: u64) -> Self {
        Self {
            remaining_objects: max_objects,
            remaining_bytes: max_bytes,
        }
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
}
