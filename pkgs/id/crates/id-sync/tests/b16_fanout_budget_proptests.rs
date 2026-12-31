//! Property-based tests for `id_sync::federation::slices::b16_fanout_budget`.
//!
//! Covers `ScopedLedger` atomic reservation conservation, idempotent retry vs
//! binding conflict, usage charging, close refund idempotence, expiry
//! reclamation, grace tombstone pruning, and `ChildAllocator` hop-decrement,
//! breadth-slot, local-use partitioning, and error paths.
//!
//! Refs #10263.

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, ReservationId, Scope, ScopedLedger,
    Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn make_vec(hops: u64, slots: u64, work: u64, bytes: u64) -> Vector {
    BTreeMap::from([
        (Dimension::Hops, hops),
        (Dimension::PeerSlots, slots),
        (Dimension::Work, work),
        (Dimension::Bytes, bytes),
    ])
}

fn make_limits(
    scopes: &[Scope],
    cap_work: u64,
    cap_bytes: u64,
    cap_slots: u64,
) -> BTreeMap<(Scope, Dimension), u64> {
    let mut limits = BTreeMap::new();
    for scope in scopes {
        limits.insert((scope.clone(), Dimension::Work), cap_work);
        limits.insert((scope.clone(), Dimension::Bytes), cap_bytes);
        limits.insert((scope.clone(), Dimension::PeerSlots), cap_slots);
    }
    limits
}

proptest! {
    #[test]
    fn scoped_ledger_conservation_retry_use_and_close_invariants(
        res_id in any::<ReservationId>(),
        req_id in any::<[u8; 32]>().prop_map(RequestId),
        cap_work in 20_u64..=10_000,
        cap_bytes in 20_u64..=50_000,
        want_work in 1_u64..=20,
        want_bytes in 1_u64..=20,
        use_work_pct in 0_u64..=100,
        use_bytes_pct in 0_u64..=100,
        now in 100_u64..=50_000,
        ttl in 10_u64..=2_000,
        grace in 1_u64..=500,
    ) {
        let scopes = vec![
            Scope::Node,
            Scope::Tenant(String::from("tenant-a")),
            Scope::Query(req_id),
            Scope::Requester(String::from("req-origin")),
            Scope::SupplyingPeer(String::from("peer-supply")),
        ];
        let limits = make_limits(&scopes, cap_work, cap_bytes, 100);
        let mut ledger = ScopedLedger::new(limits, grace);
        prop_assert_eq!(ledger.grace(), grace);
        prop_assert_eq!(ledger.reservation_count(), 0);
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 0);

        let expires_at = now.saturating_add(ttl);
        let vec_req = BTreeMap::from([
            (Dimension::Work, want_work),
            (Dimension::Bytes, want_bytes),
        ]);

        let reserved = ledger.reserve(res_id, vec_req.clone(), scopes.clone(), expires_at, now);
        prop_assert_eq!(reserved, Ok(vec_req.clone()));
        prop_assert!(ledger.is_open(&res_id));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);

        // Idempotent retry returns the same vector without double-charging.
        let retry = ledger.reserve(res_id, vec_req.clone(), scopes.clone(), expires_at, now);
        prop_assert_eq!(retry, Ok(vec_req.clone()));
        for scope in &scopes {
            prop_assert_eq!(ledger.held(scope, Dimension::Work), want_work);
            prop_assert_eq!(ledger.held(scope, Dimension::Bytes), want_bytes);
            prop_assert_eq!(ledger.spent(scope, Dimension::Work), 0);
            prop_assert_eq!(
                ledger.available(scope, Dimension::Work),
                Some(cap_work.saturating_sub(want_work))
            );
        }

        // Altered binding for same reservation id is rejected as BindingConflict.
        let altered = ledger.reserve(
            res_id,
            vec_req.clone(),
            scopes.clone(),
            expires_at.saturating_add(1),
            now,
        );
        prop_assert_eq!(altered, Err(BudgetError::BindingConflict));

        // Record partial or full usage and verify held -> spent conservation.
        let used_work = want_work.saturating_mul(use_work_pct) / 100;
        let used_bytes = want_bytes.saturating_mul(use_bytes_pct) / 100;
        let delta = BTreeMap::from([
            (Dimension::Work, used_work),
            (Dimension::Bytes, used_bytes),
        ]);
        prop_assert_eq!(ledger.record_use(&res_id, &delta, now), Ok(()));

        for scope in &scopes {
            let h_work = ledger.held(scope, Dimension::Work);
            let s_work = ledger.spent(scope, Dimension::Work);
            prop_assert_eq!(h_work, want_work.saturating_sub(used_work));
            prop_assert_eq!(s_work, used_work);
            prop_assert!(h_work.saturating_add(s_work) <= cap_work);
            prop_assert_eq!(
                ledger.available(scope, Dimension::Work),
                Some(cap_work.saturating_sub(want_work))
            );
        }

        // Close refunds exact unused amounts; second close refunds empty vector.
        let refund = ledger.close(&res_id);
        let expected_refund = BTreeMap::from([
            (Dimension::Work, want_work.saturating_sub(used_work)),
            (Dimension::Bytes, want_bytes.saturating_sub(used_bytes)),
        ]);
        prop_assert_eq!(refund, Ok(expected_refund));
        prop_assert_eq!(ledger.close(&res_id), Ok(Vector::new()));
        prop_assert!(!ledger.is_open(&res_id));
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.reservation_count(), 1);

        // Spent stays permanently charged; held returns to zero.
        for scope in &scopes {
            prop_assert_eq!(ledger.held(scope, Dimension::Work), 0);
            prop_assert_eq!(ledger.spent(scope, Dimension::Work), used_work);
            prop_assert_eq!(ledger.held(scope, Dimension::Bytes), 0);
            prop_assert_eq!(ledger.spent(scope, Dimension::Bytes), used_bytes);
            prop_assert_eq!(
                ledger.available(scope, Dimension::Work),
                Some(cap_work.saturating_sub(used_work))
            );
        }

        // Closed reservation cannot be reused or re-reserved with the same binding.
        prop_assert_eq!(
            ledger.reserve(res_id, vec_req, scopes, expires_at, now),
            Err(BudgetError::Closed)
        );
        prop_assert_eq!(
            ledger.record_use(&res_id, &delta, now),
            Err(BudgetError::Closed)
        );
    }

    #[test]
    fn scoped_ledger_error_paths_and_atomic_refusals(
        id_a in any::<ReservationId>(),
        id_b in any::<ReservationId>(),
        cap in 5_u64..=1_000,
        now in 10_u64..=5_000,
    ) {
        prop_assume!(id_a != id_b);
        let tenant = Scope::Tenant(String::from("t-err"));
        let limits = BTreeMap::from([
            ((Scope::Node, Dimension::Work), cap),
            ((tenant.clone(), Dimension::Work), cap),
        ]);
        let mut ledger = ScopedLedger::new(limits, 20);
        let ok_vec = BTreeMap::from([(Dimension::Work, 1)]);
        let ok_scopes = vec![Scope::Node, tenant.clone()];

        // MissingNodeScope.
        prop_assert_eq!(
            ledger.reserve(id_a, ok_vec.clone(), vec![tenant.clone()], now.saturating_add(50), now),
            Err(BudgetError::MissingNodeScope)
        );

        // DuplicateScope.
        prop_assert_eq!(
            ledger.reserve(
                id_a,
                ok_vec.clone(),
                vec![Scope::Node, Scope::Node],
                now.saturating_add(50),
                now,
            ),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );

        // Expired at boundary (now == expires_at) and past boundary.
        prop_assert_eq!(
            ledger.reserve(id_a, ok_vec.clone(), ok_scopes.clone(), now, now),
            Err(BudgetError::Expired)
        );
        prop_assert_eq!(
            ledger.reserve(id_a, ok_vec.clone(), ok_scopes.clone(), now.saturating_sub(1), now),
            Err(BudgetError::Expired)
        );

        // NoLimit for unconfigured dimension.
        let unconfigured = BTreeMap::from([(Dimension::Bytes, 1)]);
        prop_assert_eq!(
            ledger.reserve(id_a, unconfigured, ok_scopes.clone(), now.saturating_add(50), now),
            Err(BudgetError::NoLimit(Scope::Node, Dimension::Bytes))
        );

        // OverCap including u64::MAX overflow boundary.
        let huge = BTreeMap::from([(Dimension::Work, u64::MAX)]);
        prop_assert_eq!(
            ledger.reserve(id_a, huge, ok_scopes.clone(), now.saturating_add(50), now),
            Err(BudgetError::OverCap(Scope::Node, Dimension::Work))
        );

        // Unknown reservation errors.
        prop_assert_eq!(ledger.record_use(&id_a, &ok_vec, now), Err(BudgetError::Unknown));
        prop_assert_eq!(ledger.close(&id_a), Err(BudgetError::Unknown));

        // All refusals left ledger state completely clean.
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.reservation_count(), 0);

        // Reserve valid amount, then test OutsideReservation and OverReservation (including overflow).
        let exp = now.saturating_add(50);
        prop_assert!(ledger.reserve(id_a, BTreeMap::from([(Dimension::Work, 3)]), ok_scopes, exp, now).is_ok());
        prop_assert_eq!(
            ledger.record_use(&id_a, &BTreeMap::from([(Dimension::Bytes, 1)]), now),
            Err(BudgetError::OutsideReservation(Dimension::Bytes))
        );
        prop_assert_eq!(
            ledger.record_use(&id_a, &BTreeMap::from([(Dimension::Work, 4)]), now),
            Err(BudgetError::OverReservation(Dimension::Work))
        );
        prop_assert_eq!(
            ledger.record_use(&id_a, &BTreeMap::from([(Dimension::Work, u64::MAX)]), now),
            Err(BudgetError::OverReservation(Dimension::Work))
        );
        prop_assert_eq!(
            ledger.record_use(&id_a, &BTreeMap::from([(Dimension::Work, 1)]), exp),
            Err(BudgetError::Expired)
        );
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 3);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);
    }

    #[test]
    fn scoped_ledger_expiry_reclamation_and_grace_pruning_boundaries(
        id_a in any::<ReservationId>(),
        id_b in any::<ReservationId>(),
        cap in 10_u64..=500,
        now in 100_u64..=10_000,
        ttl in 1_u64..=500,
        grace in 1_u64..=500,
    ) {
        prop_assume!(id_a != id_b);
        let limits = BTreeMap::from([((Scope::Node, Dimension::Work), cap)]);
        let mut ledger = ScopedLedger::new(limits, grace);
        let full = BTreeMap::from([(Dimension::Work, cap)]);
        let exp_a = now.saturating_add(ttl);

        prop_assert!(ledger.reserve(id_a, full.clone(), vec![Scope::Node], exp_a, now).is_ok());
        // Before expiry, a second full reservation is OverCap.
        prop_assert_eq!(
            ledger.reserve(id_b, full.clone(), vec![Scope::Node], exp_a.saturating_add(50), now),
            Err(BudgetError::OverCap(Scope::Node, Dimension::Work))
        );

        // At exp_a, reserving id_b automatically reclaims expired id_a.
        let exp_b = exp_a.saturating_add(ttl);
        prop_assert!(ledger.reserve(id_b, full, vec![Scope::Node], exp_b, exp_a).is_ok());
        prop_assert!(!ledger.is_open(&id_a));
        prop_assert!(ledger.is_open(&id_b));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.tombstone_count(), 1);

        // Pruning before exp_a + grace keeps tombstone; pruning at exp_a + grace drops only tombstone.
        let prune_at = exp_a.saturating_add(grace);
        prop_assert_eq!(ledger.prune(prune_at.saturating_sub(1)), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.prune(prune_at), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
        // Open reservation id_b is never pruned even if prune_at >= exp_b + grace.
        prop_assert_eq!(ledger.prune(u64::MAX), 0);
        prop_assert!(ledger.is_open(&id_b));
    }

    #[test]
    fn child_allocator_partition_hops_breadth_and_error_paths(
        req_id in any::<[u8; 32]>().prop_map(RequestId),
        parent_hops in 1_u64..=8,
        total_slots in 2_u64..=30,
        total_work in 10_u64..=1_000,
        total_bytes in 10_u64..=5_000,
        child_a_slots in 0_u64..=5,
        child_a_work in 0_u64..=200,
        child_a_bytes in 0_u64..=500,
        local_work in 0_u64..=200,
        now in 10_u64..=1_000,
        ttl in 10_u64..=500,
    ) {
        let deadline = now.saturating_add(ttl);
        let grant = Grant {
            request_id: req_id,
            vector: make_vec(parent_hops, total_slots, total_work, total_bytes),
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant.clone());
        prop_assert_eq!(alloc.grant(), &grant);
        prop_assert_eq!(alloc.remaining_hops(), parent_hops);
        prop_assert!(alloc.can_forward(now));
        prop_assert!(!alloc.can_forward(deadline));

        // TooDeep: child asking for parent_hops is refused.
        let too_deep = make_vec(parent_hops, 0, 0, 0);
        prop_assert_eq!(alloc.allocate("child-deep", too_deep, now), Err(AllocError::TooDeep));

        // Expired at deadline.
        let valid_hops = parent_hops.saturating_sub(1);
        let small = make_vec(valid_hops, 0, 0, 0);
        prop_assert_eq!(alloc.allocate("child-exp", small.clone(), deadline), Err(AllocError::Expired));
        prop_assert_eq!(alloc.consume(&BTreeMap::from([(Dimension::Work, 1)]), deadline), Err(AllocError::Expired));

        // Consuming Hops directly is rejected as OutsideGrant.
        prop_assert_eq!(
            alloc.consume(&BTreeMap::from([(Dimension::Hops, 1)]), now),
            Err(AllocError::OutsideGrant(Dimension::Hops))
        );

        // Overflow on PeerSlots + 1 during allocate is Exhausted(PeerSlots).
        let max_slots = make_vec(valid_hops, u64::MAX, 0, 0);
        prop_assert_eq!(
            alloc.allocate("child-overflow", max_slots, now),
            Err(AllocError::Exhausted(Dimension::PeerSlots))
        );

        // Valid child allocation if within budget.
        let c_slots = child_a_slots.min(total_slots.saturating_sub(1));
        let c_work = child_a_work.min(total_work);
        let c_bytes = child_a_bytes.min(total_bytes);
        let c_vec = make_vec(valid_hops, c_slots, c_work, c_bytes);
        let child_grant = alloc.allocate("child-a", c_vec.clone(), now);
        prop_assert_eq!(
            child_grant,
            Ok(Grant {
                request_id: req_id,
                vector: c_vec.clone(),
                deadline,
            })
        );

        // Retry with exact same vector succeeds; different vector is ChildConflict.
        prop_assert!(alloc.allocate("child-a", c_vec, now).is_ok());
        prop_assert_eq!(
            alloc.allocate("child-a", small, now),
            Err(AllocError::ChildConflict)
        );
        prop_assert_eq!(alloc.children().len(), 1);

        // Local consume within remaining work.
        let rem_work_before = total_work.saturating_sub(c_work);
        let l_work = local_work.min(rem_work_before);
        prop_assert_eq!(
            alloc.consume(&BTreeMap::from([(Dimension::Work, l_work)]), now),
            Ok(())
        );

        // Verify conservation across PeerSlots, Work, Bytes.
        let rem = alloc.remaining();
        prop_assert!(!rem.contains_key(&Dimension::Hops));
        let rem_slots = rem.get(&Dimension::PeerSlots).copied().unwrap_or(0);
        let rem_work = rem.get(&Dimension::Work).copied().unwrap_or(0);
        let rem_bytes = rem.get(&Dimension::Bytes).copied().unwrap_or(0);

        prop_assert_eq!(c_slots.saturating_add(1).saturating_add(rem_slots), total_slots);
        prop_assert_eq!(c_work.saturating_add(l_work).saturating_add(rem_work), total_work);
        prop_assert_eq!(c_bytes.saturating_add(rem_bytes), total_bytes);
        prop_assert_eq!(alloc.can_forward(now), rem_slots > 0);

        // Zero-hop grant cannot forward.
        let zero_hop_alloc = ChildAllocator::new(Grant {
            request_id: req_id,
            vector: make_vec(0, total_slots, total_work, total_bytes),
            deadline,
        });
        prop_assert_eq!(zero_hop_alloc.remaining_hops(), 0);
        prop_assert!(!zero_hop_alloc.can_forward(now));
        let mut zero_mut = zero_hop_alloc;
        prop_assert_eq!(
            zero_mut.allocate("leaf", make_vec(0, 0, 0, 0), now),
            Err(AllocError::NoHopsLeft)
        );
    }
}
