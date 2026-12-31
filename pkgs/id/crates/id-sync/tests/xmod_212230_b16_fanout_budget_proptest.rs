#![forbid(unsafe_code)]
//! Property-based integration tests for `id_sync::federation::slices::b16_fanout_budget`.
//!
//! Exercises `ScopedLedger` atomic multi-scope reservation, idempotent retry
//! and binding conflict detection, held-to-spent conservation, close refund
//! semantics, auto-reclaim of expired reservations under cap pressure,
//! tombstone grace pruning, and `ChildAllocator` depth/breadth/local-use
//! partitioning invariants.

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn make_vec(entries: &[(Dimension, u64)]) -> Vector {
    entries.iter().copied().collect()
}

proptest! {
    #[test]
    fn prop_reserve_scope_validation_and_idempotent_retry(
        id in any::<[u8; 32]>(),
        tenant in "[a-z0-9_-]{1,12}",
        cap in 10u64..=10_000u64,
        want_frac in 1u64..=10_000u64,
        t0 in 0u64..=1_000_000u64,
        ttl in 1u64..=10_000u64,
    ) {
        let want = (want_frac % cap).max(1);
        let tenant_scope = Scope::Tenant(tenant);
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), cap);
        limits.insert((tenant_scope.clone(), Dimension::Work), cap);
        let mut ledger = ScopedLedger::new(limits, 60);

        let vec = make_vec(&[(Dimension::Work, want)]);
        let exp = t0 + ttl;

        // Duplicate scope rejected without mutation.
        prop_assert_eq!(
            ledger.reserve(id, vec.clone(), vec![Scope::Node, Scope::Node], exp, t0),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );
        // Missing Node scope rejected without mutation.
        prop_assert_eq!(
            ledger.reserve(id, vec.clone(), vec![tenant_scope.clone()], exp, t0),
            Err(BudgetError::MissingNodeScope)
        );
        // Unconfigured dimension rejected without mutation.
        prop_assert_eq!(
            ledger.reserve(
                id,
                make_vec(&[(Dimension::Bytes, 1)]),
                vec![Scope::Node],
                exp,
                t0,
            ),
            Err(BudgetError::NoLimit(Scope::Node, Dimension::Bytes))
        );
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);

        // Valid multi-scope reservation succeeds.
        let scopes = vec![Scope::Node, tenant_scope.clone()];
        prop_assert_eq!(ledger.reserve(id, vec.clone(), scopes.clone(), exp, t0), Ok(vec.clone()));
        prop_assert!(ledger.is_open(&id));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want);
        prop_assert_eq!(ledger.held(&tenant_scope, Dimension::Work), want);
        prop_assert_eq!(ledger.available(&Scope::Node, Dimension::Work), Some(cap - want));

        // Exact retry is idempotent and does not double-charge.
        prop_assert_eq!(ledger.reserve(id, vec.clone(), scopes.clone(), exp, t0), Ok(vec.clone()));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want);

        // Different vector or expiry for same id is a BindingConflict.
        let alt_vec = make_vec(&[(Dimension::Work, want.saturating_sub(1))]);
        prop_assert_eq!(
            ledger.reserve(id, alt_vec, scopes.clone(), exp, t0),
            Err(BudgetError::BindingConflict)
        );
        prop_assert_eq!(
            ledger.reserve(id, vec, scopes, exp + 1, t0),
            Err(BudgetError::BindingConflict)
        );
    }

    #[test]
    fn prop_record_use_and_close_conservation_invariants(
        id in any::<[u8; 32]>(),
        requester in "[a-z0-9_-]{1,12}",
        cap in 20u64..=10_000u64,
        res_frac in 1u64..=10_000u64,
        u1_frac in 0u64..=10_000u64,
        u2_frac in 0u64..=10_000u64,
        t0 in 0u64..=1_000_000u64,
    ) {
        let reserved = (res_frac % cap).max(1);
        let u1 = u1_frac % (reserved + 1);
        let rem = reserved - u1;
        let u2 = u2_frac % (rem + 1);
        let total_used = u1 + u2;

        let req_scope = Scope::Requester(requester);
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Bytes), cap);
        limits.insert((req_scope.clone(), Dimension::Bytes), cap);
        let mut ledger = ScopedLedger::new(limits, 30);

        let exp = t0 + 100;
        let scopes = vec![Scope::Node, req_scope.clone()];
        let Ok(_) = ledger.reserve(id, make_vec(&[(Dimension::Bytes, reserved)]), scopes.clone(), exp, t0) else {
            return Err(TestCaseError::fail("expected reserve to succeed"));
        };

        // Outside dimension and over-reservation are refused without mutation.
        prop_assert_eq!(
            ledger.record_use(&id, &make_vec(&[(Dimension::Work, 1)]), t0),
            Err(BudgetError::OutsideReservation(Dimension::Work))
        );
        prop_assert_eq!(
            ledger.record_use(&id, &make_vec(&[(Dimension::Bytes, reserved + 1)]), t0),
            Err(BudgetError::OverReservation(Dimension::Bytes))
        );
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Bytes), reserved);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Bytes), 0);

        // Two valid use increments conserve held + spent == reserved.
        prop_assert_eq!(ledger.record_use(&id, &make_vec(&[(Dimension::Bytes, u1)]), t0), Ok(()));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Bytes), reserved - u1);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Bytes), u1);
        prop_assert_eq!(ledger.spent(&req_scope, Dimension::Bytes), u1);

        prop_assert_eq!(ledger.record_use(&id, &make_vec(&[(Dimension::Bytes, u2)]), t0 + 1), Ok(()));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Bytes), reserved - total_used);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Bytes), total_used);

        // Close refunds exactly reserved - total_used; spent remains permanently charged.
        let Ok(refund) = ledger.close(&id) else {
            return Err(TestCaseError::fail("expected close to succeed"));
        };
        prop_assert_eq!(refund.get(&Dimension::Bytes).copied(), Some(reserved - total_used));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Bytes), 0);
        prop_assert_eq!(ledger.held(&req_scope, Dimension::Bytes), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Bytes), total_used);
        prop_assert_eq!(ledger.available(&Scope::Node, Dimension::Bytes), Some(cap - total_used));
        prop_assert!(!ledger.is_open(&id));
        prop_assert_eq!(ledger.tombstone_count(), 1);

        // Closing again refunds nothing; subsequent use/retry reports Closed.
        prop_assert_eq!(ledger.close(&id), Ok(Vector::new()));
        prop_assert_eq!(
            ledger.record_use(&id, &make_vec(&[(Dimension::Bytes, 0)]), t0 + 1),
            Err(BudgetError::Closed)
        );
        prop_assert_eq!(
            ledger.reserve(id, make_vec(&[(Dimension::Bytes, reserved)]), scopes, exp, t0 + 1),
            Err(BudgetError::Closed)
        );
    }

    #[test]
    fn prop_over_cap_auto_reclaims_expired_reservations(
        id1 in any::<[u8; 32]>(),
        id2 in any::<[u8; 32]>(),
        cap in 1u64..=5_000u64,
        t0 in 0u64..=1_000_000u64,
        ttl in 2u64..=1_000u64,
    ) {
        prop_assume!(id1 != id2);
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::PeerSlots), cap);
        let mut ledger = ScopedLedger::new(limits, 50);

        let exp1 = t0 + ttl;
        let full = make_vec(&[(Dimension::PeerSlots, cap)]);
        let Ok(_) = ledger.reserve(id1, full.clone(), vec![Scope::Node], exp1, t0) else {
            return Err(TestCaseError::fail("expected first reserve to succeed"));
        };

        // Before exp1, id2 is rejected with OverCap.
        prop_assert_eq!(
            ledger.reserve(id2, make_vec(&[(Dimension::PeerSlots, 1)]), vec![Scope::Node], exp1 + 10, exp1 - 1),
            Err(BudgetError::OverCap(Scope::Node, Dimension::PeerSlots))
        );
        prop_assert!(ledger.is_open(&id1));

        // At exp1, reserve auto-closes expired id1 and admits id2.
        prop_assert_eq!(
            ledger.reserve(id2, full.clone(), vec![Scope::Node], exp1 + ttl, exp1),
            Ok(full)
        );
        prop_assert!(!ledger.is_open(&id1));
        prop_assert!(ledger.is_open(&id2));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.tombstone_count(), 1);
    }

    #[test]
    fn prop_tombstone_retention_and_prune_boundaries(
        id_closed in any::<[u8; 32]>(),
        id_open in any::<[u8; 32]>(),
        t0 in 0u64..=1_000_000u64,
        ttl in 1u64..=1_000u64,
        grace in 1u64..=1_000u64,
    ) {
        prop_assume!(id_closed != id_open);
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), 100);
        let mut ledger = ScopedLedger::new(limits, grace);
        prop_assert_eq!(ledger.grace(), grace);

        let exp = t0 + ttl;
        let vec = make_vec(&[(Dimension::Work, 10)]);
        let Ok(_) = ledger.reserve(id_closed, vec.clone(), vec![Scope::Node], exp, t0) else {
            return Err(TestCaseError::fail("expected reserve id_closed"));
        };
        let Ok(_) = ledger.reserve(id_open, vec.clone(), vec![Scope::Node], exp, t0) else {
            return Err(TestCaseError::fail("expected reserve id_open"));
        };
        let Ok(_) = ledger.close(&id_closed) else {
            return Err(TestCaseError::fail("expected close id_closed"));
        };

        // Before exp + grace, tombstone is retained.
        let boundary = exp + grace;
        prop_assert_eq!(ledger.prune(boundary - 1), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.open_reservation_count(), 1);

        // At exp + grace, closed tombstone is pruned while open reservation stays untouched.
        prop_assert_eq!(ledger.prune(boundary), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert!(ledger.is_open(&id_open));

        // Pruned id can now be reserved fresh.
        prop_assert_eq!(
            ledger.reserve(id_closed, vec.clone(), vec![Scope::Node], boundary + 10, boundary),
            Ok(vec)
        );
    }

    #[test]
    fn prop_child_allocator_hop_depth_and_deadline_invariants(
        req_id_bytes in any::<[u8; 32]>(),
        hops in 0u64..=10u64,
        peer_slots in 1u64..=20u64,
        deadline in 10u64..=1_000_000u64,
        now_offset in 1u64..=10u64,
        extra_hops in 0u64..=5u64,
    ) {
        let now = deadline - now_offset;
        let grant = Grant {
            request_id: RequestId(req_id_bytes),
            vector: make_vec(&[
                (Dimension::Hops, hops),
                (Dimension::PeerSlots, peer_slots),
            ]),
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant.clone());
        prop_assert_eq!(alloc.remaining_hops(), hops);
        prop_assert_eq!(alloc.grant(), &grant);
        prop_assert!(!alloc.can_forward(deadline));

        // Expired allocation and consume fail at deadline.
        prop_assert_eq!(
            alloc.allocate("child-exp", make_vec(&[(Dimension::Hops, 0)]), deadline),
            Err(AllocError::Expired)
        );
        prop_assert_eq!(
            alloc.consume(&make_vec(&[(Dimension::PeerSlots, 1)]), deadline),
            Err(AllocError::Expired)
        );

        if hops == 0 {
            prop_assert!(!alloc.can_forward(now));
            prop_assert_eq!(
                alloc.allocate("child-a", make_vec(&[(Dimension::Hops, 0)]), now),
                Err(AllocError::NoHopsLeft)
            );
        } else {
            prop_assert!(alloc.can_forward(now));
            // Asking for >= parent hops returns TooDeep without mutating state.
            prop_assert_eq!(
                alloc.allocate("child-deep", make_vec(&[(Dimension::Hops, hops + extra_hops)]), now),
                Err(AllocError::TooDeep)
            );
            prop_assert!(alloc.children().is_empty());

            // Valid child allocation preserves request_id and deadline; retry is idempotent.
            let child_vec = make_vec(&[(Dimension::Hops, hops - 1)]);
            let expected_child = Grant {
                request_id: RequestId(req_id_bytes),
                vector: child_vec.clone(),
                deadline,
            };
            prop_assert_eq!(alloc.allocate("child-a", child_vec.clone(), now), Ok(expected_child.clone()));
            prop_assert_eq!(alloc.allocate("child-a", child_vec, now), Ok(expected_child));

            // Different vector for same child returns ChildConflict.
            prop_assert_eq!(
                alloc.allocate(
                    "child-a",
                    make_vec(&[(Dimension::Hops, hops - 1), (Dimension::PeerSlots, 1)]),
                    now,
                ),
                Err(AllocError::ChildConflict)
            );
        }
    }

    #[test]
    fn prop_child_allocator_partition_and_forward_slot_conservation(
        req_id_bytes in any::<[u8; 32]>(),
        total_slots in 2u64..=50u64,
        total_work in 10u64..=1_000u64,
        child1_slots_frac in 0u64..=50u64,
        child1_work_frac in 0u64..=1_000u64,
        local_work_frac in 0u64..=1_000u64,
    ) {
        let grant = Grant {
            request_id: RequestId(req_id_bytes),
            vector: make_vec(&[
                (Dimension::Hops, 3),
                (Dimension::PeerSlots, total_slots),
                (Dimension::Work, total_work),
            ]),
            deadline: 1_000,
        };
        let mut alloc = ChildAllocator::new(grant);

        // Overflowing PeerSlots (+1 for forward) must return Exhausted, never panic.
        prop_assert_eq!(
            alloc.allocate(
                "overflow-child",
                make_vec(&[(Dimension::Hops, 1), (Dimension::PeerSlots, u64::MAX)]),
                10,
            ),
            Err(AllocError::Exhausted(Dimension::PeerSlots))
        );

        let max_c1_slots = total_slots - 1;
        let c1_slots = child1_slots_frac % (max_c1_slots + 1);
        let c1_work = child1_work_frac % (total_work + 1);
        let c1_vec = make_vec(&[
            (Dimension::Hops, 2),
            (Dimension::PeerSlots, c1_slots),
            (Dimension::Work, c1_work),
        ]);
        prop_assert!(alloc.allocate("child-1", c1_vec, 10).is_ok());

        let rem_after_c1 = alloc.remaining();
        prop_assert!(!rem_after_c1.contains_key(&Dimension::Hops));
        prop_assert_eq!(
            rem_after_c1.get(&Dimension::PeerSlots).copied(),
            Some(total_slots - (c1_slots + 1))
        );
        prop_assert_eq!(
            rem_after_c1.get(&Dimension::Work).copied(),
            Some(total_work - c1_work)
        );

        let rem_work = total_work - c1_work;
        let local_work = local_work_frac % (rem_work + 1);
        prop_assert_eq!(alloc.consume(&make_vec(&[(Dimension::Work, local_work)]), 20), Ok(()));
        prop_assert_eq!(
            alloc.remaining().get(&Dimension::Work).copied(),
            Some(rem_work - local_work)
        );

        let rem_slots = total_slots - (c1_slots + 1);
        prop_assert_eq!(alloc.can_forward(20), rem_slots > 0);
    }

    #[test]
    fn prop_child_allocator_consume_rejects_hops_and_outside_grant(
        req_id_bytes in any::<[u8; 32]>(),
        work_cap in 1u64..=1_000u64,
        over_delta in 1u64..=100u64,
    ) {
        let grant = Grant {
            request_id: RequestId(req_id_bytes),
            vector: make_vec(&[(Dimension::Hops, 2), (Dimension::Work, work_cap)]),
            deadline: 500,
        };
        let mut alloc = ChildAllocator::new(grant);

        prop_assert_eq!(
            alloc.consume(&make_vec(&[(Dimension::Hops, 1)]), 10),
            Err(AllocError::OutsideGrant(Dimension::Hops))
        );
        prop_assert_eq!(
            alloc.consume(&make_vec(&[(Dimension::Bytes, 1)]), 10),
            Err(AllocError::OutsideGrant(Dimension::Bytes))
        );
        prop_assert_eq!(
            alloc.consume(&make_vec(&[(Dimension::Work, work_cap + over_delta)]), 10),
            Err(AllocError::Exhausted(Dimension::Work))
        );
        prop_assert_eq!(alloc.remaining().get(&Dimension::Work).copied(), Some(work_cap));
    }
}
