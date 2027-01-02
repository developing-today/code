//! Property-based tests for federation slice `b16_fanout_budget`.

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    Dimension, Scope, ScopedLedger, Vector,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn scoped_ledger_reserve_and_close_conserves_node_budget(
        limit in 1u64..10_000,
        amount in 1u64..10_000,
        grace in any::<u64>(),
        id in any::<[u8; 32]>(),
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Bytes), limit);
        let mut ledger = ScopedLedger::new(limits, grace);
        prop_assert_eq!(ledger.grace(), grace);
        prop_assert_eq!(ledger.limit(&Scope::Node, Dimension::Bytes), Some(limit));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Bytes), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Bytes), 0);
        prop_assert_eq!(ledger.available(&Scope::Node, Dimension::Bytes), Some(limit));

        let mut vec = Vector::new();
        vec.insert(Dimension::Bytes, amount);
        let res = ledger.reserve(id, vec, vec![Scope::Node], 100, 10);
        if amount <= limit {
            prop_assert!(res.is_ok());
            prop_assert!(ledger.is_open(&id));
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Bytes), amount);
            prop_assert_eq!(ledger.available(&Scope::Node, Dimension::Bytes), Some(limit - amount));
            let closed = ledger.close(&id);
            prop_assert!(closed.is_ok());
            prop_assert!(!ledger.is_open(&id));
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Bytes), 0);
            prop_assert_eq!(ledger.available(&Scope::Node, Dimension::Bytes), Some(limit));
        } else {
            prop_assert!(res.is_err());
            prop_assert!(!ledger.is_open(&id));
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Bytes), 0);
        }
    }

    #[test]
    fn scoped_ledger_rejects_duplicate_node_scope(
        amount in 1u64..100,
        id in any::<[u8; 32]>(),
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), 1000);
        let mut ledger = ScopedLedger::new(limits, 10);
        let mut vec = Vector::new();
        vec.insert(Dimension::Work, amount);
        prop_assert!(ledger.reserve(id, vec, vec![Scope::Node, Scope::Node], 50, 0).is_err());
        prop_assert_eq!(ledger.open_reservation_count(), 0);
    }
}
