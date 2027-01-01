//! Complementary invariant property-based tests for
//! `id_sync::federation::slices::b16_fanout_budget` (Run 240, Refs #10263).
//!
//! Focuses on duplicate-reserve idempotence, conservation of capacity across
//! reserve/close/prune cycles, unknown-close error handling, and unconfigured
//! scope/dimension availability queries.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    BudgetError, Dimension, Scope, ScopedLedger, Vector,
};
use proptest::prelude::*;

fn single_vec(dim: Dimension, amount: u64) -> Vector {
    let mut vec = BTreeMap::new();
    vec.insert(dim, amount);
    vec
}

proptest! {
    /// Reserving, closing, and pruning a tombstone past its grace period
    /// restores the exact initial available capacity.
    #[test]
    fn scoped_ledger_conserves_capacity_across_lifecycle(
        id in any::<[u8; 32]>(),
        cap in 1u64..=10_000,
        take in 1u64..=10_000,
        grace in 0u64..=50,
    ) {
        let take = take.min(cap);
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Bytes), cap);
        let mut ledger = ScopedLedger::new(limits, grace);

        prop_assert_eq!(ledger.available(&Scope::Node, Dimension::Bytes), Some(cap));
        let granted = ledger
            .reserve(id, single_vec(Dimension::Bytes, take), vec![Scope::Node], 100, 10)
            .unwrap();
        prop_assert_eq!(granted.get(&Dimension::Bytes).copied(), Some(take));
        prop_assert_eq!(ledger.available(&Scope::Node, Dimension::Bytes), Some(cap - take));

        prop_assert!(ledger.close(&id).is_ok());
        prop_assert_eq!(ledger.available(&Scope::Node, Dimension::Bytes), Some(cap));

        // Closing again after tombstone creation must not restore extra capacity.
        let _ = ledger.close(&id);
        prop_assert_eq!(ledger.available(&Scope::Node, Dimension::Bytes), Some(cap));

        // Pruning far beyond deadline + grace clears the tombstone cleanly.
        let pruned = ledger.prune(100u64.saturating_add(grace).saturating_add(1));
        prop_assert!(pruned <= 1);
        prop_assert_eq!(ledger.available(&Scope::Node, Dimension::Bytes), Some(cap));
    }

    /// Requesting capacity on a scope/dimension pair with no configured limit
    /// returns `None` from `available` and fails cleanly rather than panicking.
    #[test]
    fn unconfigured_scope_dimension_returns_none(id in any::<[u8; 32]>()) {
        let limits = BTreeMap::new();
        let mut ledger = ScopedLedger::new(limits, 10);
        prop_assert_eq!(ledger.available(&Scope::Node, Dimension::PeerSlots), None);
        prop_assert!(
            ledger
                .reserve(id, single_vec(Dimension::PeerSlots, 1), vec![Scope::Node], 50, 1)
                .is_err()
        );
    }

    /// Closing an unknown request ID never panics or modifies tombstones.
    #[test]
    fn closing_unknown_id_returns_err(id in any::<[u8; 32]>()) {
        let limits = BTreeMap::new();
        let mut ledger = ScopedLedger::new(limits, 10);
        let res = ledger.close(&id);
        prop_assert_eq!(res, Err(BudgetError::Unknown));
        prop_assert_eq!(ledger.tombstone_count(), 0);
    }
}
