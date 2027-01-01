//! Complementary boundary and edge-case property-based tests for
//! `id_sync::federation::slices::b16_fanout_budget` (Run 237, Refs #10263).

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn make_vector(entries: &[(Dimension, u64)]) -> Vector {
    let mut vec = BTreeMap::new();
    for &(dim, val) in entries {
        vec.insert(dim, val);
    }
    vec
}

proptest! {
    #[test]
    fn scoped_ledger_saturates_overflow_and_rejects_checked_add_wrap(
        id_a in any::<[u8; 32]>(),
        id_b in any::<[u8; 32]>(),
        now in 0u64..=10_000,
    ) {
        prop_assume!(id_a != id_b);
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Bytes), u64::MAX);
        let mut ledger = ScopedLedger::new(limits, u64::MAX);

        let full = make_vector(&[(Dimension::Bytes, u64::MAX)]);
        prop_assert_eq!(
            ledger.reserve(id_a, full, vec![Scope::Node], now.saturating_add(10), now),
            Ok(make_vector(&[(Dimension::Bytes, u64::MAX)]))
        );
        prop_assert_eq!(ledger.available(&Scope::Node, Dimension::Bytes), Some(0));

        // Adding 1 byte over u64::MAX must fail cleanly with OverCap, never wrap.
        let one_more = make_vector(&[(Dimension::Bytes, 1)]);
        prop_assert_eq!(
            ledger.reserve(id_b, one_more, vec![Scope::Node], now.saturating_add(10), now),
            Err(BudgetError::OverCap(Scope::Node, Dimension::Bytes))
        );

        // Closed tombstone with grace = u64::MAX never prunes due to saturating_add.
        prop_assert!(ledger.close(&id_a).is_ok());
        prop_assert_eq!(ledger.prune(u64::MAX.saturating_sub(1)), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
    }

    #[test]
    fn scoped_ledger_close_expired_reclaims_held_capacity_for_new_reservation(
        id_a in any::<[u8; 32]>(),
        id_b in any::<[u8; 32]>(),
        cap in 1u64..=500,
        start in 0u64..=10_000,
        ttl in 1u64..=100,
    ) {
        prop_assume!(id_a != id_b);
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::PeerSlots), cap);
        let mut ledger = ScopedLedger::new(limits, 50);

        let all_slots = make_vector(&[(Dimension::PeerSlots, cap)]);
        let exp = start + ttl;
        prop_assert_eq!(
            ledger.reserve(id_a, all_slots.clone(), vec![Scope::Node], exp, start),
            Ok(all_slots.clone())
        );

        // At exp, reserving id_b triggers close_expired(exp) automatically and succeeds.
        prop_assert_eq!(
            ledger.reserve(id_b, all_slots.clone(), vec![Scope::Node], exp + ttl, exp),
            Ok(all_slots)
        );
        prop_assert!(!ledger.is_open(&id_a));
        prop_assert!(ledger.is_open(&id_b));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.tombstone_count(), 1);

        // Re-opening expired id_a fails as Closed (tombstone still retained).
        let retry = ledger.reserve(
            id_a,
            make_vector(&[(Dimension::PeerSlots, cap)]),
            vec![Scope::Node],
            exp,
            exp,
        );
        prop_assert_eq!(retry, Err(BudgetError::Closed));
    }

    #[test]
    fn child_allocator_refuses_forwarding_with_zero_hops_or_exhausted_slots(
        req_bytes in any::<[u8; 32]>(),
        slot_count in 1u64..=6,
        now in 0u64..=10_000,
    ) {
        let deadline = now + 100;

        // Zero hops grant cannot forward at all.
        let zero_hops_grant = Grant {
            request_id: RequestId(req_bytes),
            vector: make_vector(&[(Dimension::Hops, 0), (Dimension::PeerSlots, 10)]),
            deadline,
        };
        let mut zero_alloc = ChildAllocator::new(zero_hops_grant);
        prop_assert!(!zero_alloc.can_forward(now));
        prop_assert_eq!(
            zero_alloc.allocate("c0", make_vector(&[(Dimension::Hops, 0)]), now),
            Err(AllocError::NoHopsLeft)
        );

        // Forwarding N zero-slot children consumes exactly N peer slots and refuses the (N+1)th.
        let fanout_grant = Grant {
            request_id: RequestId(req_bytes),
            vector: make_vector(&[(Dimension::Hops, 2), (Dimension::PeerSlots, slot_count)]),
            deadline,
        };
        let mut alloc = ChildAllocator::new(fanout_grant);
        for i in 0..slot_count {
            let name = format!("child-{i}");
            prop_assert!(alloc.can_forward(now));
            prop_assert!(alloc.allocate(&name, make_vector(&[(Dimension::Hops, 1)]), now).is_ok());
        }
        prop_assert!(!alloc.can_forward(now));
        prop_assert_eq!(alloc.remaining().get(&Dimension::PeerSlots).copied(), Some(0));
        prop_assert_eq!(
            alloc.allocate("overflow", make_vector(&[(Dimension::Hops, 1)]), now),
            Err(AllocError::Exhausted(Dimension::PeerSlots))
        );
    }
}
