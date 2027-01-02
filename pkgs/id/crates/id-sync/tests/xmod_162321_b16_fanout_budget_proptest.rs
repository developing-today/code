//! Integration property-based tests for `id_sync::federation::slices::b16_fanout_budget`.
//!
//! Covers `ScopedLedger` availability/tombstone/pruning observability and
//! `ChildAllocator` hop-depth/peer-slot/`can_forward` invariants (`Refs #10263`).

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn limits_with_node(slots: u64, work: u64) -> BTreeMap<(Scope, Dimension), u64> {
    let mut map = BTreeMap::new();
    map.insert((Scope::Node, Dimension::PeerSlots), slots);
    map.insert((Scope::Node, Dimension::Work), work);
    map
}

proptest! {
    #[test]
    fn ledger_available_equals_limit_minus_held_and_spent(
        cap in 0u64..1000,
        want in 0u64..1000,
        spend in 0u64..1000,
        grace in 0u64..500,
        id in any::<[u8; 32]>(),
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), cap);
        let mut ledger = ScopedLedger::new(limits, grace);
        prop_assert_eq!(ledger.grace(), grace);
        prop_assert_eq!(ledger.available(&Scope::Node, Dimension::Work), Some(cap));
        prop_assert_eq!(ledger.available(&Scope::Node, Dimension::Bytes), None);

        let mut vec = Vector::new();
        vec.insert(Dimension::Work, want);
        let res = ledger.reserve(id, vec, vec![Scope::Node], 100, 10);
        if want <= cap {
            prop_assert!(res.is_ok());
            prop_assert_eq!(ledger.open_reservation_count(), 1);
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want);
            prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);
            prop_assert_eq!(
                ledger.available(&Scope::Node, Dimension::Work),
                Some(cap.saturating_sub(want))
            );

            let mut delta = Vector::new();
            delta.insert(Dimension::Work, spend);
            let use_res = ledger.record_use(&id, &delta, 20);
            if spend <= want {
                prop_assert!(use_res.is_ok());
                prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want - spend);
                prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), spend);
                prop_assert_eq!(
                    ledger.available(&Scope::Node, Dimension::Work),
                    Some(cap.saturating_sub(want))
                );
            } else {
                prop_assert_eq!(use_res, Err(BudgetError::OverReservation(Dimension::Work)));
                prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want);
                prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);
            }

            let actual_spent = ledger.spent(&Scope::Node, Dimension::Work);
            let close_res = ledger.close(&id);
            prop_assert!(close_res.is_ok());
            if let Ok(refund) = close_res {
                prop_assert_eq!(refund.get(&Dimension::Work).copied().unwrap_or(0), want - actual_spent);
            }
            prop_assert_eq!(ledger.open_reservation_count(), 0);
            prop_assert_eq!(ledger.tombstone_count(), 1);
            prop_assert_eq!(ledger.reservation_count(), 1);
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
            prop_assert_eq!(
                ledger.available(&Scope::Node, Dimension::Work),
                Some(cap.saturating_sub(actual_spent))
            );
        } else {
            prop_assert_eq!(res, Err(BudgetError::OverCap(Scope::Node, Dimension::Work)));
            prop_assert_eq!(ledger.reservation_count(), 0);
            prop_assert_eq!(ledger.available(&Scope::Node, Dimension::Work), Some(cap));
        }
    }

    #[test]
    fn ledger_prune_respects_saturating_grace_near_u64_max(
        near_max_offset in 0u64..1000,
        grace in 0u64..2000,
        id in any::<[u8; 32]>(),
    ) {
        let expires_at = u64::MAX.saturating_sub(near_max_offset);
        let now = expires_at.saturating_sub(1);
        let mut ledger = ScopedLedger::new(limits_with_node(10, 10), grace);

        let mut vec = Vector::new();
        vec.insert(Dimension::PeerSlots, 1);
        prop_assert!(ledger.reserve(id, vec, vec![Scope::Node], expires_at, now).is_ok());
        prop_assert!(ledger.close(&id).is_ok());
        prop_assert_eq!(ledger.tombstone_count(), 1);

        let keep_at = expires_at.saturating_add(grace).saturating_sub(1);
        prop_assert_eq!(ledger.prune(keep_at), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);

        if expires_at.saturating_add(grace) < u64::MAX {
            let drop_at = expires_at.saturating_add(grace);
            prop_assert_eq!(ledger.prune(drop_at), 1);
            prop_assert_eq!(ledger.tombstone_count(), 0);
        }
    }

    #[test]
    fn child_allocator_can_forward_and_slot_accounting(
        hops in 0u64..5,
        slots in 0u64..10,
        deadline in 10u64..100,
        child_slots in 0u64..5,
        req_id in any::<[u8; 32]>(),
    ) {
        let mut vec = Vector::new();
        vec.insert(Dimension::Hops, hops);
        vec.insert(Dimension::PeerSlots, slots);
        let grant = Grant {
            request_id: RequestId(req_id),
            vector: vec,
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);
        prop_assert_eq!(alloc.remaining_hops(), hops);
        prop_assert_eq!(alloc.grant().deadline, deadline);
        prop_assert_eq!(alloc.can_forward(deadline - 1), hops > 0 && slots > 0);
        prop_assert!(!alloc.can_forward(deadline));

        let mut child_vec = Vector::new();
        if hops > 0 {
            child_vec.insert(Dimension::Hops, hops - 1);
        }
        child_vec.insert(Dimension::PeerSlots, child_slots);
        let res = alloc.allocate("child-0", child_vec, deadline - 1);
        if hops == 0 {
            prop_assert_eq!(res, Err(AllocError::NoHopsLeft));
        } else if child_slots.saturating_add(1) > slots {
            prop_assert_eq!(res, Err(AllocError::Exhausted(Dimension::PeerSlots)));
        } else {
            prop_assert!(res.is_ok());
            if let Ok(child_grant) = res {
                prop_assert_eq!(child_grant.deadline, deadline);
                prop_assert_eq!(child_grant.request_id, RequestId(req_id));
            }
            let expected_left = slots - (child_slots + 1);
            prop_assert_eq!(
                alloc.remaining().get(&Dimension::PeerSlots).copied().unwrap_or(0),
                expected_left
            );
            prop_assert_eq!(alloc.can_forward(deadline - 1), expected_left > 0);
        }
    }
}
