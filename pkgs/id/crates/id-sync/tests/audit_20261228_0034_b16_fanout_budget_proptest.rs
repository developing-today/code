//! Property-based tests for [`id_sync::federation::slices::b16_fanout_budget`].
//!
//! Covers [`ScopedLedger`] atomic multi-scope reservation, `held + spent <= limit`
//! invariants, idempotent retry and conflict detection, usage accounting, refund
//! on close, tombstone grace pruning, and [`ChildAllocator`] hop/breadth/work
//! partitioning and deadline preservation.

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, ReservationId, Scope, ScopedLedger,
    Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

proptest! {
    #[test]
    fn scoped_ledger_atomic_reserve_use_close_and_tombstone_prune(
        res_id in any::<ReservationId>(),
        cap_work in 10u64..=10_000u64,
        cap_bytes in 10u64..=10_000u64,
        want_work in 1u64..=10_000u64,
        want_bytes in 1u64..=10_000u64,
        used_frac_num in 0u64..=100u64,
        now in 0u64..=100_000u64,
        ttl in 1u64..=10_000u64,
        grace in 1u64..=1_000u64,
    ) {
        let tenant = Scope::Tenant("t1".to_owned());
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), cap_work);
        limits.insert((Scope::Node, Dimension::Bytes), cap_bytes);
        limits.insert((tenant.clone(), Dimension::Work), cap_work);
        limits.insert((tenant.clone(), Dimension::Bytes), cap_bytes);

        let mut ledger = ScopedLedger::new(limits, grace);
        prop_assert_eq!(ledger.grace(), grace);
        prop_assert_eq!(ledger.reservation_count(), 0);

        let want_w = want_work.min(cap_work);
        let want_b = want_bytes.min(cap_bytes);
        let mut vec_req = Vector::new();
        vec_req.insert(Dimension::Work, want_w);
        vec_req.insert(Dimension::Bytes, want_b);

        let expires_at = now.saturating_add(ttl);
        let scopes = vec![Scope::Node, tenant.clone()];

        // Missing Scope::Node and duplicate scope both refuse without mutating state.
        prop_assert_eq!(
            ledger.reserve(res_id, vec_req.clone(), vec![tenant.clone()], expires_at, now),
            Err(BudgetError::MissingNodeScope)
        );
        prop_assert_eq!(
            ledger.reserve(
                res_id,
                vec_req.clone(),
                vec![Scope::Node, Scope::Node],
                expires_at,
                now,
            ),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );

        // Over-cap request refuses atomically.
        let mut over = Vector::new();
        over.insert(Dimension::Work, cap_work.saturating_add(1));
        prop_assert_eq!(
            ledger.reserve(res_id, over, scopes.clone(), expires_at, now),
            Err(BudgetError::OverCap(Scope::Node, Dimension::Work))
        );
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);

        // Valid atomic reservation succeeds and is idempotent on identical retry.
        prop_assert_eq!(
            ledger.reserve(res_id, vec_req.clone(), scopes.clone(), expires_at, now),
            Ok(vec_req.clone())
        );
        prop_assert_eq!(
            ledger.reserve(res_id, vec_req.clone(), scopes.clone(), expires_at, now),
            Ok(vec_req.clone())
        );
        prop_assert!(ledger.is_open(&res_id));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);

        // Conflicting vector under same reservation id fails.
        let mut conflict_vec = vec_req.clone();
        conflict_vec.insert(Dimension::Work, want_w.saturating_sub(1));
        prop_assert_eq!(
            ledger.reserve(res_id, conflict_vec, scopes, expires_at, now),
            Err(BudgetError::BindingConflict)
        );

        for scope in [&Scope::Node, &tenant] {
            prop_assert_eq!(ledger.held(scope, Dimension::Work), want_w);
            prop_assert_eq!(ledger.spent(scope, Dimension::Work), 0);
            prop_assert_eq!(ledger.available(scope, Dimension::Work), Some(cap_work - want_w));
        }

        // Record partial use within reservation.
        let use_w = want_w.saturating_mul(used_frac_num) / 100;
        let mut delta = Vector::new();
        delta.insert(Dimension::Work, use_w);
        prop_assert_eq!(ledger.record_use(&res_id, &delta, now), Ok(()));

        // Recording use outside reserved dimensions or above reserved amount fails.
        let mut unreserved = Vector::new();
        unreserved.insert(Dimension::PeerSlots, 1);
        prop_assert_eq!(
            ledger.record_use(&res_id, &unreserved, now),
            Err(BudgetError::OutsideReservation(Dimension::PeerSlots))
        );
        let mut too_much = Vector::new();
        too_much.insert(Dimension::Work, want_w.saturating_sub(use_w).saturating_add(1));
        prop_assert_eq!(
            ledger.record_use(&res_id, &too_much, now),
            Err(BudgetError::OverReservation(Dimension::Work))
        );

        for scope in [&Scope::Node, &tenant] {
            prop_assert_eq!(ledger.held(scope, Dimension::Work), want_w - use_w);
            prop_assert_eq!(ledger.spent(scope, Dimension::Work), use_w);
            prop_assert!(
                ledger.held(scope, Dimension::Work) + ledger.spent(scope, Dimension::Work) <= cap_work
            );
        }

        // Close refunds unused held amounts; spent stays charged.
        let Ok(refund) = ledger.close(&res_id) else {
            return Err(TestCaseError::fail("closing open reservation must succeed"));
        };
        prop_assert_eq!(refund.get(&Dimension::Work).copied(), Some(want_w - use_w));
        prop_assert_eq!(refund.get(&Dimension::Bytes).copied(), Some(want_b));
        prop_assert!(!ledger.is_open(&res_id));
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.close(&res_id), Ok(Vector::new()));

        for scope in [&Scope::Node, &tenant] {
            prop_assert_eq!(ledger.held(scope, Dimension::Work), 0);
            prop_assert_eq!(ledger.spent(scope, Dimension::Work), use_w);
            prop_assert_eq!(ledger.held(scope, Dimension::Bytes), 0);
            prop_assert_eq!(ledger.spent(scope, Dimension::Bytes), 0);
        }

        // Tombstone survives until expires_at + grace, then prunes cleanly.
        let prune_at = expires_at.saturating_add(grace);
        prop_assert_eq!(ledger.prune(prune_at - 1), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.prune(prune_at), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
    }

    #[test]
    fn child_allocator_enforces_hops_peer_slots_local_use_and_deadline(
        req_bytes in any::<[u8; 32]>(),
        hops in 1u64..=8u64,
        peer_slots in 2u64..=16u64,
        work in 10u64..=1_000u64,
        deadline in 10u64..=10_000u64,
    ) {
        let mut grant_vec = Vector::new();
        grant_vec.insert(Dimension::Hops, hops);
        grant_vec.insert(Dimension::PeerSlots, peer_slots);
        grant_vec.insert(Dimension::Work, work);

        let grant = Grant {
            request_id: RequestId(req_bytes),
            vector: grant_vec,
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);

        // Asking for >= parent hops fails with TooDeep.
        let mut too_deep = Vector::new();
        too_deep.insert(Dimension::Hops, hops);
        too_deep.insert(Dimension::PeerSlots, 0);
        prop_assert_eq!(
            alloc.allocate("child-deep", too_deep, deadline - 1),
            Err(AllocError::TooDeep)
        );

        // Valid child allocation consumes child_slots + 1 for the forward itself.
        let child_slots = (peer_slots - 1) / 2;
        let child_work = work / 2;
        let mut child_vec = Vector::new();
        child_vec.insert(Dimension::Hops, hops - 1);
        child_vec.insert(Dimension::PeerSlots, child_slots);
        child_vec.insert(Dimension::Work, child_work);

        let Ok(child_grant) = alloc.allocate("child-a", child_vec.clone(), deadline - 1) else {
            return Err(TestCaseError::fail("valid child allocation must succeed"));
        };
        prop_assert_eq!(child_grant.request_id, RequestId(req_bytes));
        prop_assert_eq!(child_grant.deadline, deadline);
        prop_assert_eq!(&child_grant.vector, &child_vec);

        // Retry for same child with identical vector is idempotent; different vector conflicts.
        prop_assert_eq!(
            alloc.allocate("child-a", child_vec, deadline - 1),
            Ok(child_grant.clone())
        );
        let mut diff_vec = Vector::new();
        diff_vec.insert(Dimension::Hops, 0);
        diff_vec.insert(Dimension::Work, 0);
        prop_assert_eq!(
            alloc.allocate("child-a", diff_vec, deadline - 1),
            Err(AllocError::ChildConflict)
        );

        let rem = alloc.remaining();
        prop_assert_eq!(
            rem.get(&Dimension::PeerSlots).copied(),
            Some(peer_slots - child_slots - 1)
        );
        prop_assert_eq!(rem.get(&Dimension::Work).copied(), Some(work - child_work));

        // Local consume cannot touch Hops, and obeys remaining work & deadline.
        let mut bad_local = Vector::new();
        bad_local.insert(Dimension::Hops, 1);
        prop_assert_eq!(
            alloc.consume(&bad_local, deadline - 1),
            Err(AllocError::OutsideGrant(Dimension::Hops))
        );

        let mut local_work = Vector::new();
        local_work.insert(Dimension::Work, work - child_work);
        prop_assert_eq!(alloc.consume(&local_work, deadline - 1), Ok(()));
        prop_assert_eq!(alloc.remaining().get(&Dimension::Work).copied(), Some(0));

        // Past deadline refuses both allocate and consume.
        prop_assert_eq!(
            alloc.consume(&Vector::new(), deadline),
            Err(AllocError::Expired)
        );
        prop_assert_eq!(
            alloc.allocate("child-b", Vector::new(), deadline),
            Err(AllocError::Expired)
        );
    }
}

#[test]
fn zero_hop_grant_cannot_forward_to_children() {
    let mut vec = Vector::new();
    vec.insert(Dimension::Hops, 0);
    vec.insert(Dimension::PeerSlots, 4);
    let grant = Grant {
        request_id: RequestId([7u8; 32]),
        vector: vec,
        deadline: 100,
    };
    let mut alloc = ChildAllocator::new(grant);
    assert_eq!(
        alloc.allocate("child-x", Vector::new(), 10),
        Err(AllocError::NoHopsLeft)
    );
}
