//! Property-based integration tests for `id_sync::federation::slices::b16_fanout_budget`
//! (Refs #10263).

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, ReservationId, Scope, ScopedLedger,
    Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn vec_with(slots: u64, work: u64) -> Vector {
    let mut v = Vector::new();
    v.insert(Dimension::PeerSlots, slots);
    v.insert(Dimension::Work, work);
    v
}

proptest! {
    #[test]
    fn scoped_ledger_validates_scopes_idempotency_and_conflicts(
        id in any::<ReservationId>(),
        slots in 1_u64..=50,
        work in 1_u64..=500,
        now in 0_u64..10_000,
        ttl in 10_u64..=500,
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::PeerSlots), 100);
        limits.insert((Scope::Node, Dimension::Work), 1_000);
        limits.insert((Scope::Tenant("t1".to_owned()), Dimension::PeerSlots), 100);
        limits.insert((Scope::Tenant("t1".to_owned()), Dimension::Work), 1_000);

        let mut ledger = ScopedLedger::new(limits, 60);
        let expires = now.saturating_add(ttl);
        let req_vec = vec_with(slots, work);

        // Missing Scope::Node is refused.
        prop_assert_eq!(
            ledger.reserve(id, req_vec.clone(), vec![Scope::Tenant("t1".to_owned())], expires, now),
            Err(BudgetError::MissingNodeScope)
        );

        // Duplicate scopes are refused.
        prop_assert_eq!(
            ledger.reserve(id, req_vec.clone(), vec![Scope::Node, Scope::Node], expires, now),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );

        // Valid reservation succeeds and exact retry is idempotent without double-charging.
        let scopes = vec![Scope::Node, Scope::Tenant("t1".to_owned())];
        prop_assert_eq!(
            ledger.reserve(id, req_vec.clone(), scopes.clone(), expires, now),
            Ok(req_vec.clone())
        );
        let held_after_first = ledger.held(&Scope::Node, Dimension::PeerSlots);
        prop_assert_eq!(
            ledger.reserve(id, req_vec.clone(), scopes.clone(), expires, now),
            Ok(req_vec)
        );
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), held_after_first);

        // Mutated expiry under the same reservation id triggers BindingConflict.
        prop_assert_eq!(
            ledger.reserve(id, vec_with(slots, work), scopes, expires.saturating_add(1), now),
            Err(BudgetError::BindingConflict)
        );
    }

    #[test]
    fn scoped_ledger_conserves_held_and_spent_and_refunds_unused_on_close(
        id in any::<ReservationId>(),
        cap_slots in 20_u64..=200,
        cap_work in 50_u64..=1_000,
        req_slots_pct in 1_u64..=100,
        use_slots_pct in 0_u64..=100,
        use_work_pct in 0_u64..=100,
        now in 0_u64..10_000,
    ) {
        let req_slots = ((cap_slots * req_slots_pct) / 100).max(1);
        let req_work = ((cap_work * req_slots_pct) / 100).max(1);
        let used_slots = (req_slots * use_slots_pct) / 100;
        let used_work = (req_work * use_work_pct) / 100;

        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::PeerSlots), cap_slots);
        limits.insert((Scope::Node, Dimension::Work), cap_work);

        let mut ledger = ScopedLedger::new(limits, 30);
        let expires = now.saturating_add(100);
        let _ = ledger
            .reserve(id, vec_with(req_slots, req_work), vec![Scope::Node], expires, now)
            .map_err(|err| TestCaseError::fail(format!("reserve failed: {err:?}")))?;

        prop_assert!(ledger.is_open(&id));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), req_slots);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::PeerSlots), 0);
        prop_assert_eq!(
            ledger.available(&Scope::Node, Dimension::PeerSlots),
            Some(cap_slots - req_slots)
        );

        let delta = vec_with(used_slots, used_work);
        ledger
            .record_use(&id, &delta, now)
            .map_err(|err| TestCaseError::fail(format!("record_use failed: {err:?}")))?;

        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), req_slots - used_slots);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::PeerSlots), used_slots);
        prop_assert!(
            ledger.held(&Scope::Node, Dimension::PeerSlots)
                + ledger.spent(&Scope::Node, Dimension::PeerSlots)
                <= cap_slots
        );

        let refund = ledger
            .close(&id)
            .map_err(|err| TestCaseError::fail(format!("close failed: {err:?}")))?;
        prop_assert!(!ledger.is_open(&id));
        prop_assert_eq!(refund.get(&Dimension::PeerSlots).copied(), Some(req_slots - used_slots));
        prop_assert_eq!(refund.get(&Dimension::Work).copied(), Some(req_work - used_work));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::PeerSlots), used_slots);
        prop_assert_eq!(
            ledger.available(&Scope::Node, Dimension::PeerSlots),
            Some(cap_slots - used_slots)
        );

        // Second close is a no-op refunding empty vector.
        let second = ledger
            .close(&id)
            .map_err(|err| TestCaseError::fail(format!("second close failed: {err:?}")))?;
        prop_assert!(second.is_empty());
    }

    #[test]
    fn scoped_ledger_refuses_outside_or_over_reservation_without_mutation(
        id in any::<ReservationId>(),
        reserved in 1_u64..=100,
        excess in 1_u64..=50,
        now in 0_u64..10_000,
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), 200);
        let mut ledger = ScopedLedger::new(limits, 30);

        let mut vec = Vector::new();
        vec.insert(Dimension::Work, reserved);
        let _ = ledger
            .reserve(id, vec, vec![Scope::Node], now.saturating_add(100), now)
            .map_err(|err| TestCaseError::fail(format!("reserve failed: {err:?}")))?;

        let mut outside = Vector::new();
        outside.insert(Dimension::Bytes, 1);
        prop_assert_eq!(
            ledger.record_use(&id, &outside, now),
            Err(BudgetError::OutsideReservation(Dimension::Bytes))
        );

        let mut over = Vector::new();
        over.insert(Dimension::Work, reserved + excess);
        prop_assert_eq!(
            ledger.record_use(&id, &over, now),
            Err(BudgetError::OverReservation(Dimension::Work))
        );

        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), reserved);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);
    }

    #[test]
    fn scoped_ledger_tombstone_retained_through_grace_then_pruned(
        id in any::<ReservationId>(),
        now in 1_000_u64..10_000,
        ttl in 10_u64..=200,
        grace in 1_u64..=200,
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), 100);
        let mut ledger = ScopedLedger::new(limits, grace);
        let expires = now.saturating_add(ttl);
        let mut vec = Vector::new();
        vec.insert(Dimension::Work, 10);

        let _ = ledger
            .reserve(id, vec.clone(), vec![Scope::Node], expires, now)
            .map_err(|err| TestCaseError::fail(format!("reserve failed: {err:?}")))?;
        let _ = ledger
            .close(&id)
            .map_err(|err| TestCaseError::fail(format!("close failed: {err:?}")))?;

        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(
            ledger.reserve(id, vec, vec![Scope::Node], expires, now),
            Err(BudgetError::Closed)
        );

        let before_prune = expires.saturating_add(grace).saturating_sub(1);
        prop_assert_eq!(ledger.prune(before_prune), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);

        let at_prune = expires.saturating_add(grace);
        prop_assert_eq!(ledger.prune(at_prune), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
    }

    #[test]
    fn child_allocator_enforces_hops_forward_slot_tax_and_idempotency(
        req_bytes in any::<[u8; 32]>(),
        hops in 1_u64..=6,
        total_slots in 4_u64..=20,
        total_work in 20_u64..=200,
        now in 0_u64..5_000,
        ttl in 10_u64..=500,
    ) {
        let deadline = now.saturating_add(ttl);
        let mut grant_vec = Vector::new();
        grant_vec.insert(Dimension::Hops, hops);
        grant_vec.insert(Dimension::PeerSlots, total_slots);
        grant_vec.insert(Dimension::Work, total_work);

        let grant = Grant {
            request_id: RequestId(req_bytes),
            vector: grant_vec,
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);
        prop_assert_eq!(alloc.remaining_hops(), hops);
        prop_assert!(alloc.can_forward(now));

        // Asking for >= grant hops is TooDeep.
        let mut too_deep = Vector::new();
        too_deep.insert(Dimension::Hops, hops);
        too_deep.insert(Dimension::PeerSlots, 0);
        prop_assert_eq!(alloc.allocate("child-deep", too_deep, now), Err(AllocError::TooDeep));

        // Valid child allocation consumes child_slots + 1 for the forward itself.
        let child_slots = (total_slots / 2).saturating_sub(1);
        let child_work = total_work / 2;
        let mut child_vec = Vector::new();
        child_vec.insert(Dimension::Hops, hops - 1);
        child_vec.insert(Dimension::PeerSlots, child_slots);
        child_vec.insert(Dimension::Work, child_work);

        let issued = alloc
            .allocate("child-a", child_vec.clone(), now)
            .map_err(|err| TestCaseError::fail(format!("allocate failed: {err:?}")))?;
        prop_assert_eq!(issued.deadline, deadline);
        prop_assert_eq!(issued.request_id, RequestId(req_bytes));

        let rem = alloc.remaining();
        prop_assert_eq!(
            rem.get(&Dimension::PeerSlots).copied(),
            Some(total_slots - (child_slots + 1))
        );
        prop_assert_eq!(rem.get(&Dimension::Work).copied(), Some(total_work - child_work));

        // Exact retry is idempotent; differing vector for same child is ChildConflict.
        let retry = alloc
            .allocate("child-a", child_vec, now)
            .map_err(|err| TestCaseError::fail(format!("retry failed: {err:?}")))?;
        prop_assert_eq!(retry, issued);

        let mut conflict = Vector::new();
        conflict.insert(Dimension::Hops, 0);
        conflict.insert(Dimension::PeerSlots, 0);
        conflict.insert(Dimension::Work, child_work.saturating_add(1));
        prop_assert_eq!(alloc.allocate("child-a", conflict, now), Err(AllocError::ChildConflict));
    }

    #[test]
    fn child_allocator_consume_rejects_hops_and_expiry(
        req_bytes in any::<[u8; 32]>(),
        total_work in 10_u64..=200,
        use_work in 1_u64..=10,
        now in 0_u64..5_000,
        ttl in 10_u64..=500,
    ) {
        let deadline = now.saturating_add(ttl);
        let mut grant_vec = Vector::new();
        grant_vec.insert(Dimension::Hops, 0);
        grant_vec.insert(Dimension::PeerSlots, 2);
        grant_vec.insert(Dimension::Work, total_work);

        let mut alloc = ChildAllocator::new(Grant {
            request_id: RequestId(req_bytes),
            vector: grant_vec,
            deadline,
        });

        // Zero hops cannot forward.
        prop_assert!(!alloc.can_forward(now));
        prop_assert_eq!(alloc.allocate("c1", Vector::new(), now), Err(AllocError::NoHopsLeft));

        // Cannot consume Hops locally.
        let mut bad_hops = Vector::new();
        bad_hops.insert(Dimension::Hops, 1);
        prop_assert_eq!(
            alloc.consume(&bad_hops, now),
            Err(AllocError::OutsideGrant(Dimension::Hops))
        );

        // Valid local consume reduces remaining Work.
        let mut ok_use = Vector::new();
        ok_use.insert(Dimension::Work, use_work);
        prop_assert_eq!(alloc.consume(&ok_use, now), Ok(()));
        prop_assert_eq!(
            alloc.remaining().get(&Dimension::Work).copied(),
            Some(total_work - use_work)
        );

        // At deadline, consume is Expired.
        prop_assert_eq!(alloc.consume(&ok_use, deadline), Err(AllocError::Expired));
    }
}
