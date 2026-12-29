#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::federation::slices::b16_fanout_budget`] (Run 119).
//!
//! Covers `ScopedLedger` atomic multi-scope reservation, `held + spent <= limit`
//! conservation, idempotent retry vs. `BindingConflict`, `record_use` bounds,
//! close refunds, tombstone grace pruning, expired-reservation reclamation, and
//! `ChildAllocator` hop-depth decrement, peer-slot breadth partitioning, local
//! consumption, and `can_forward` predicates.
//!
//! Refs #10263, #9110.

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn make_vec(pairs: &[(Dimension, u64)]) -> Vector {
    pairs.iter().copied().collect()
}

proptest! {
    #[test]
    fn scoped_ledger_conservation_retry_and_tombstone_invariants(
        id in any::<[u8; 32]>(),
        tenant in "tenant-[a-z0-9]{1,8}",
        cap_work in 10u64..1_000,
        cap_bytes in 100u64..10_000,
        res_work_pct in 1u64..=100,
        res_bytes_pct in 1u64..=100,
        use_work_pct in 0u64..=100,
        now in 0u64..10_000,
        ttl in 1u64..5_000,
        grace in 1u64..5_000,
    ) {
        let tenant_scope = Scope::Tenant(tenant);
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), cap_work);
        limits.insert((Scope::Node, Dimension::Bytes), cap_bytes);
        limits.insert((tenant_scope.clone(), Dimension::Work), cap_work);
        limits.insert((tenant_scope.clone(), Dimension::Bytes), cap_bytes);

        let mut ledger = ScopedLedger::new(limits, grace);
        prop_assert_eq!(ledger.grace(), grace);

        let res_work = (cap_work * res_work_pct / 100).max(1);
        let res_bytes = (cap_bytes * res_bytes_pct / 100).max(1);
        let want = make_vec(&[(Dimension::Work, res_work), (Dimension::Bytes, res_bytes)]);
        let scopes = vec![Scope::Node, tenant_scope.clone()];
        let expires_at = now + ttl;

        // Initial reservation succeeds and charges both scopes identically.
        let got = ledger.reserve(id, want.clone(), scopes.clone(), expires_at, now).unwrap();
        prop_assert_eq!(&got, &want);
        prop_assert!(ledger.is_open(&id));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
        for s in [&Scope::Node, &tenant_scope] {
            prop_assert_eq!(ledger.held(s, Dimension::Work), res_work);
            prop_assert_eq!(ledger.spent(s, Dimension::Work), 0);
            prop_assert_eq!(ledger.available(s, Dimension::Work), Some(cap_work - res_work));
        }

        // Exact retry is idempotent and does not double-charge.
        prop_assert_eq!(
            ledger.reserve(id, want.clone(), scopes.clone(), expires_at, now),
            Ok(want.clone())
        );
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), res_work);

        // Retry with altered expiry is a BindingConflict.
        prop_assert_eq!(
            ledger.reserve(id, want, scopes.clone(), expires_at + 1, now),
            Err(BudgetError::BindingConflict)
        );

        // Record partial use; moves from held -> spent across all scopes.
        let use_work = res_work * use_work_pct / 100;
        let delta = make_vec(&[(Dimension::Work, use_work)]);
        prop_assert_eq!(ledger.record_use(&id, &delta, now), Ok(()));
        for s in [&Scope::Node, &tenant_scope] {
            prop_assert_eq!(ledger.held(s, Dimension::Work), res_work - use_work);
            prop_assert_eq!(ledger.spent(s, Dimension::Work), use_work);
            prop_assert_eq!(ledger.available(s, Dimension::Work), Some(cap_work - res_work));
        }

        // Recording use in an unreserved dimension or beyond remaining reserved fails cleanly.
        prop_assert_eq!(
            ledger.record_use(&id, &make_vec(&[(Dimension::PeerSlots, 1)]), now),
            Err(BudgetError::OutsideReservation(Dimension::PeerSlots))
        );
        prop_assert_eq!(
            ledger.record_use(&id, &make_vec(&[(Dimension::Work, (res_work - use_work) + 1)]), now),
            Err(BudgetError::OverReservation(Dimension::Work))
        );

        // Close refunds only unused held amounts; spent stays charged.
        let refund = ledger.close(&id).unwrap();
        prop_assert_eq!(refund.get(&Dimension::Work).copied(), Some(res_work - use_work));
        prop_assert_eq!(refund.get(&Dimension::Bytes).copied(), Some(res_bytes));
        prop_assert!(!ledger.is_open(&id));
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        for s in [&Scope::Node, &tenant_scope] {
            prop_assert_eq!(ledger.held(s, Dimension::Work), 0);
            prop_assert_eq!(ledger.spent(s, Dimension::Work), use_work);
            prop_assert_eq!(ledger.available(s, Dimension::Work), Some(cap_work - use_work));
        }

        // Second close refunds nothing; tombstone blocks reopen until expires_at + grace.
        prop_assert_eq!(ledger.close(&id), Ok(Vector::new()));
        prop_assert_eq!(
            ledger.reserve(id, make_vec(&[(Dimension::Work, res_work), (Dimension::Bytes, res_bytes)]), scopes, expires_at, now),
            Err(BudgetError::Closed)
        );
        prop_assert_eq!(ledger.prune(expires_at + grace - 1), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.prune(expires_at + grace), 1);
        prop_assert_eq!(ledger.reservation_count(), 0);
    }

    #[test]
    fn scoped_ledger_rejects_malformed_scopes_and_reclaims_expired_on_pressure(
        id1 in any::<[u8; 32]>(),
        id2 in any::<[u8; 32]>(),
        cap in 1u64..500,
        t0 in 0u64..10_000,
        ttl in 1u64..1_000,
    ) {
        prop_assume!(id1 != id2);
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::PeerSlots), cap);
        let mut ledger = ScopedLedger::new(limits, 100);

        let full = make_vec(&[(Dimension::PeerSlots, cap)]);

        // Missing Scope::Node and duplicate scope both fail with zero mutation.
        prop_assert_eq!(
            ledger.reserve(id1, full.clone(), vec![Scope::Requester("alice".to_owned())], t0 + ttl, t0),
            Err(BudgetError::MissingNodeScope)
        );
        prop_assert_eq!(
            ledger.reserve(id1, full.clone(), vec![Scope::Node, Scope::Node], t0 + ttl, t0),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );
        prop_assert_eq!(
            ledger.reserve(id1, full.clone(), vec![Scope::Node], t0, t0),
            Err(BudgetError::Expired)
        );
        prop_assert_eq!(ledger.reservation_count(), 0);

        // Fill entire cap with id1 expiring at t0 + ttl.
        ledger.reserve(id1, full.clone(), vec![Scope::Node], t0 + ttl, t0).unwrap();

        // While id1 is live, id2 is OverCap.
        prop_assert_eq!(
            ledger.reserve(id2, full.clone(), vec![Scope::Node], t0 + ttl + 10, t0 + ttl - 1),
            Err(BudgetError::OverCap(Scope::Node, Dimension::PeerSlots))
        );

        // Once id1 expires at t0 + ttl, reserving id2 auto-closes id1 and succeeds.
        prop_assert_eq!(
            ledger.reserve(id2, full.clone(), vec![Scope::Node], t0 + ttl + 10, t0 + ttl),
            Ok(full)
        );
        prop_assert!(!ledger.is_open(&id1));
        prop_assert!(ledger.is_open(&id2));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), cap);
    }

    #[test]
    fn child_allocator_hop_decrement_peer_slots_and_local_consumption_invariants(
        req_bytes in any::<[u8; 32]>(),
        hops in 1u64..8,
        slots in 1u64..16,
        work in 10u64..1_000,
        deadline in 10u64..10_000,
        local_work_pct in 0u64..=50,
    ) {
        let grant = Grant {
            request_id: RequestId(req_bytes),
            vector: make_vec(&[
                (Dimension::Hops, hops),
                (Dimension::PeerSlots, slots),
                (Dimension::Work, work),
            ]),
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant.clone());
        let now = deadline - 1;

        prop_assert_eq!(alloc.remaining_hops(), hops);
        prop_assert!(alloc.can_forward(now));
        prop_assert!(!alloc.can_forward(deadline));

        // Asking for >= grant hops is TooDeep; past deadline is Expired.
        prop_assert_eq!(
            alloc.allocate("too-deep", make_vec(&[(Dimension::Hops, hops)]), now),
            Err(AllocError::TooDeep)
        );
        prop_assert_eq!(
            alloc.allocate("late", make_vec(&[(Dimension::Hops, hops - 1)]), deadline),
            Err(AllocError::Expired)
        );

        // Consume local work; consuming Hops is always OutsideGrant.
        prop_assert_eq!(
            alloc.consume(&make_vec(&[(Dimension::Hops, 1)]), now),
            Err(AllocError::OutsideGrant(Dimension::Hops))
        );
        let local_w = work * local_work_pct / 100;
        prop_assert_eq!(alloc.consume(&make_vec(&[(Dimension::Work, local_w)]), now), Ok(()));
        prop_assert_eq!(alloc.remaining().get(&Dimension::Work).copied(), Some(work - local_w));

        // Allocate a child using at most `slots - 1` sub-slots (plus 1 for the forward itself).
        let child_sub_slots = slots - 1;
        let child_work = work - local_w;
        let child_vec = make_vec(&[
            (Dimension::Hops, hops - 1),
            (Dimension::PeerSlots, child_sub_slots),
            (Dimension::Work, child_work),
        ]);
        let child_grant = alloc.allocate("peer-1", child_vec.clone(), now).unwrap();
        prop_assert_eq!(child_grant.request_id, grant.request_id);
        prop_assert_eq!(child_grant.deadline, grant.deadline);
        prop_assert_eq!(child_grant.vector.clone(), child_vec.clone());
        prop_assert_eq!(alloc.children().len(), 1);
        prop_assert_eq!(alloc.remaining().get(&Dimension::PeerSlots).copied(), Some(0));
        prop_assert!(!alloc.can_forward(now));

        // Exact retry for peer-1 returns identical grant; differing vector is ChildConflict.
        prop_assert_eq!(alloc.allocate("peer-1", child_vec, now), Ok(child_grant));
        prop_assert_eq!(
            alloc.allocate("peer-1", make_vec(&[(Dimension::Hops, 0)]), now),
            Err(AllocError::ChildConflict)
        );

        // Any second child now exhausts PeerSlots.
        prop_assert_eq!(
            alloc.allocate("peer-2", make_vec(&[(Dimension::Hops, 0)]), now),
            Err(AllocError::Exhausted(Dimension::PeerSlots))
        );
    }

    #[test]
    fn child_allocator_zero_hops_refuses_all_forwards(
        req_bytes in any::<[u8; 32]>(),
        slots in 1u64..10,
        deadline in 5u64..1_000,
    ) {
        let grant = Grant {
            request_id: RequestId(req_bytes),
            vector: make_vec(&[(Dimension::Hops, 0), (Dimension::PeerSlots, slots)]),
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);
        prop_assert!(!alloc.can_forward(deadline - 1));
        prop_assert_eq!(
            alloc.allocate("peer-a", Vector::new(), deadline - 1),
            Err(AllocError::NoHopsLeft)
        );
    }
}
