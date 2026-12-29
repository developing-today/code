//! Property-based invariants for `id_sync::federation::slices::b16_fanout_budget`
//! (Refs #10263, #9110, #4406).
//!
//! Strictly additive integration test suite with zero fallible-aborting helpers.
//! Covers `ScopedLedger` atomic reservation guards, idempotent retries and
//! tombstone conflict handling, `record_use`/`close` refund and spent
//! monotonicity, expiry/grace pruning, randomized trace invariants,
//! `ChildAllocator` depth/breadth partition conservation, local `consume`,
//! and `u64::MAX` overflow safety.

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, ReservationId, Scope, ScopedLedger,
    Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn res_id(tag: u8) -> ReservationId {
    let mut id = [0u8; 32];
    id[0] = tag;
    id
}

fn vec_from(pairs: &[(Dimension, u64)]) -> Vector {
    let mut v = Vector::new();
    for &(d, amt) in pairs {
        v.insert(d, amt);
    }
    v
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_scoped_ledger_reserve_validation_guards_atomic(
        node_cap in 10u64..1_000,
        tenant_cap in 1u64..500,
        over_by in 1u64..200,
        now in 100u64..10_000,
        ttl in 1u64..1_000,
    ) {
        let tenant = Scope::Tenant("t-alpha".to_string());
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::PeerSlots), node_cap);
        limits.insert((tenant.clone(), Dimension::PeerSlots), tenant_cap);
        let mut ledger = ScopedLedger::new(limits, 30);

        let small = vec_from(&[(Dimension::PeerSlots, 1)]);
        let exp = now.saturating_add(ttl);

        // DuplicateScope rejected.
        prop_assert_eq!(
            ledger.reserve(res_id(1), small.clone(), vec![Scope::Node, Scope::Node], exp, now),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );

        // MissingNodeScope rejected.
        prop_assert_eq!(
            ledger.reserve(res_id(2), small.clone(), vec![tenant.clone()], exp, now),
            Err(BudgetError::MissingNodeScope)
        );

        // Expired at now == expires_at rejected.
        prop_assert_eq!(
            ledger.reserve(res_id(3), small.clone(), vec![Scope::Node], now, now),
            Err(BudgetError::Expired)
        );

        // Unconfigured dimension -> NoLimit.
        let unconf = vec_from(&[(Dimension::Bytes, 1)]);
        prop_assert_eq!(
            ledger.reserve(res_id(4), unconf, vec![Scope::Node], exp, now),
            Err(BudgetError::NoLimit(Scope::Node, Dimension::Bytes))
        );

        // OverCap on tenant leaves Node held untouched (atomicity).
        let want = tenant_cap.saturating_add(over_by);
        if want <= node_cap {
            let over_vec = vec_from(&[(Dimension::PeerSlots, want)]);
            prop_assert_eq!(
                ledger.reserve(res_id(5), over_vec, vec![Scope::Node, tenant.clone()], exp, now),
                Err(BudgetError::OverCap(tenant.clone(), Dimension::PeerSlots))
            );
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 0);
            prop_assert_eq!(ledger.held(&tenant, Dimension::PeerSlots), 0);
            prop_assert_eq!(ledger.reservation_count(), 0);
        }
    }

    #[test]
    fn prop_scoped_ledger_idempotent_retry_conflict_and_closed_tombstone(
        cap in 20u64..1_000,
        want in 1u64..20,
        now in 100u64..10_000,
        ttl in 5u64..500,
        grace in 1u64..100,
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), cap);
        let mut ledger = ScopedLedger::new(limits, grace);

        let id = res_id(7);
        let v = vec_from(&[(Dimension::Work, want)]);
        let exp = now.saturating_add(ttl);
        prop_assert_eq!(ledger.reserve(id, v.clone(), vec![Scope::Node], exp, now), Ok(v.clone()));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want);
        prop_assert!(ledger.is_open(&id));

        // Exact retry before expiry returns same vector without double-charging.
        let mid = now.saturating_add(ttl / 2);
        prop_assert_eq!(ledger.reserve(id, v.clone(), vec![Scope::Node], exp, mid), Ok(v.clone()));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want);

        // Different vector or expiry on same id -> BindingConflict.
        let alt_v = vec_from(&[(Dimension::Work, want.saturating_add(1))]);
        prop_assert_eq!(
            ledger.reserve(id, alt_v, vec![Scope::Node], exp, mid),
            Err(BudgetError::BindingConflict)
        );
        prop_assert_eq!(
            ledger.reserve(id, v.clone(), vec![Scope::Node], exp.saturating_add(1), mid),
            Err(BudgetError::BindingConflict)
        );

        // Retry of exact binding at expiry -> Expired.
        prop_assert_eq!(
            ledger.reserve(id, v.clone(), vec![Scope::Node], exp, exp),
            Err(BudgetError::Expired)
        );

        // Close refunds full unused amount; second close refunds nothing; retry -> Closed.
        prop_assert_eq!(ledger.close(&id), Ok(v.clone()));
        prop_assert!(!ledger.is_open(&id));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.close(&id), Ok(Vector::new()));
        prop_assert_eq!(
            ledger.reserve(id, v, vec![Scope::Node], exp, mid),
            Err(BudgetError::Closed)
        );
    }

    #[test]
    fn prop_scoped_ledger_record_use_close_refund_and_spent_monotonicity(
        cap in 50u64..2_000,
        res_work in 1u64..50,
        use_pct in 0u64..=100,
        now in 100u64..10_000,
        ttl in 10u64..500,
    ) {
        let tenant = Scope::Tenant("t-1".to_string());
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), cap);
        limits.insert((tenant.clone(), Dimension::Work), cap);
        let mut ledger = ScopedLedger::new(limits, 20);

        let id = res_id(11);
        let v = vec_from(&[(Dimension::Work, res_work)]);
        let exp = now.saturating_add(ttl);
        prop_assert!(ledger.reserve(id, v, vec![Scope::Node, tenant.clone()], exp, now).is_ok());

        let used = res_work.saturating_mul(use_pct) / 100;
        let use_vec = vec_from(&[(Dimension::Work, used)]);
        prop_assert_eq!(ledger.record_use(&id, &use_vec, now), Ok(()));

        for scope in [&Scope::Node, &tenant] {
            prop_assert_eq!(ledger.spent(scope, Dimension::Work), used);
            prop_assert_eq!(ledger.held(scope, Dimension::Work), res_work.saturating_sub(used));
            prop_assert_eq!(
                ledger.available(scope, Dimension::Work),
                Some(cap.saturating_sub(res_work))
            );
        }

        // Unreserved dimension -> OutsideReservation; excess use -> OverReservation.
        let outside = vec_from(&[(Dimension::Bytes, 1)]);
        prop_assert_eq!(
            ledger.record_use(&id, &outside, now),
            Err(BudgetError::OutsideReservation(Dimension::Bytes))
        );
        let over = vec_from(&[(Dimension::Work, res_work.saturating_sub(used).saturating_add(1))]);
        prop_assert_eq!(
            ledger.record_use(&id, &over, now),
            Err(BudgetError::OverReservation(Dimension::Work))
        );

        // Expired record_use rejected.
        prop_assert_eq!(
            ledger.record_use(&id, &vec_from(&[(Dimension::Work, 0)]), exp),
            Err(BudgetError::Expired)
        );

        // Close refunds exact unused remainder and preserves spent.
        let expected_refund = res_work.saturating_sub(used);
        prop_assert_eq!(
            ledger.close(&id),
            Ok(vec_from(&[(Dimension::Work, expected_refund)]))
        );
        for scope in [&Scope::Node, &tenant] {
            prop_assert_eq!(ledger.held(scope, Dimension::Work), 0);
            prop_assert_eq!(ledger.spent(scope, Dimension::Work), used);
            prop_assert_eq!(
                ledger.available(scope, Dimension::Work),
                Some(cap.saturating_sub(used))
            );
        }

        // Post-close record_use -> Closed; unknown id -> Unknown.
        prop_assert_eq!(
            ledger.record_use(&id, &vec_from(&[(Dimension::Work, 0)]), now),
            Err(BudgetError::Closed)
        );
        prop_assert_eq!(
            ledger.record_use(&res_id(99), &vec_from(&[(Dimension::Work, 0)]), now),
            Err(BudgetError::Unknown)
        );
    }

    #[test]
    fn prop_scoped_ledger_close_expired_and_prune_grace_boundaries(
        cap in 10u64..200,
        t0 in 1_000u64..10_000,
        ttl1 in 5u64..100,
        extra_ttl2 in 1u64..100,
        grace in 1u64..100,
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::PeerSlots), cap);
        let mut ledger = ScopedLedger::new(limits, grace);
        prop_assert_eq!(ledger.grace(), grace);

        let e1 = t0.saturating_add(ttl1);
        let e2 = e1.saturating_add(extra_ttl2);
        let half = cap / 2;
        let rem = cap.saturating_sub(half);
        prop_assume!(half > 0 && rem > 0);

        let id1 = res_id(21);
        let id2 = res_id(22);
        prop_assert!(ledger
            .reserve(id1, vec_from(&[(Dimension::PeerSlots, half)]), vec![Scope::Node], e1, t0)
            .is_ok());
        prop_assert!(ledger
            .reserve(id2, vec_from(&[(Dimension::PeerSlots, rem)]), vec![Scope::Node], e2, t0)
            .is_ok());
        prop_assert_eq!(ledger.available(&Scope::Node, Dimension::PeerSlots), Some(0));

        // At e1, reserving `half` auto-closes expired id1 and succeeds!
        let id3 = res_id(23);
        let e3 = e2.saturating_add(10);
        prop_assert!(ledger
            .reserve(id3, vec_from(&[(Dimension::PeerSlots, half)]), vec![Scope::Node], e3, e1)
            .is_ok());
        prop_assert!(!ledger.is_open(&id1));
        prop_assert!(ledger.is_open(&id2));
        prop_assert!(ledger.is_open(&id3));
        prop_assert_eq!(ledger.open_reservation_count(), 2);
        prop_assert_eq!(ledger.tombstone_count(), 1);

        // Before e1 + grace: tombstone retained.
        prop_assert_eq!(ledger.prune(e1.saturating_add(grace).saturating_sub(1)), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);

        // At e1 + grace: id1 tombstone pruned; open id2/id3 never pruned even if past e2 + grace.
        prop_assert_eq!(ledger.prune(e1.saturating_add(grace)), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
        prop_assert_eq!(ledger.open_reservation_count(), 2);
        prop_assert_eq!(ledger.prune(e3.saturating_add(grace).saturating_add(100)), 0);
        prop_assert_eq!(ledger.open_reservation_count(), 2);
    }

    #[test]
    fn prop_scoped_ledger_random_trace_accounting_invariant(
        node_cap in 20u64..200,
        tenant_cap in 10u64..150,
        grace in 1u64..30,
        start in 100u64..1_000,
        ops in prop::collection::vec((0u8..5, 1u8..=6, 0u64..40, 1u64..40, 0u64..10), 1..=35),
    ) {
        let tenant = Scope::Tenant("t-trace".to_string());
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), node_cap);
        limits.insert((tenant.clone(), Dimension::Work), tenant_cap);
        let mut ledger = ScopedLedger::new(limits, grace);

        let mut now = start;
        let mut prev_node_spent = 0u64;
        let mut prev_tenant_spent = 0u64;

        for (op, tag, amt, ttl, dt) in ops {
            now = now.saturating_add(dt);
            let id = res_id(tag);
            match op {
                0 => {
                    let _ = ledger.reserve(
                        id,
                        vec_from(&[(Dimension::Work, amt)]),
                        vec![Scope::Node, tenant.clone()],
                        now.saturating_add(ttl),
                        now,
                    );
                }
                1 => {
                    let _ = ledger.record_use(&id, &vec_from(&[(Dimension::Work, amt % 10)]), now);
                }
                2 => {
                    let _ = ledger.close(&id);
                }
                3 => {
                    let _ = ledger.close_expired(now);
                }
                _ => {
                    let _ = ledger.prune(now);
                }
            }

            let ns = ledger.spent(&Scope::Node, Dimension::Work);
            let nh = ledger.held(&Scope::Node, Dimension::Work);
            let ts = ledger.spent(&tenant, Dimension::Work);
            let th = ledger.held(&tenant, Dimension::Work);

            prop_assert!(ns >= prev_node_spent);
            prop_assert!(ts >= prev_tenant_spent);
            prev_node_spent = ns;
            prev_tenant_spent = ts;

            prop_assert!(nh.saturating_add(ns) <= node_cap);
            prop_assert!(th.saturating_add(ts) <= tenant_cap);
            prop_assert_eq!(
                ledger.available(&Scope::Node, Dimension::Work),
                Some(node_cap.saturating_sub(nh.saturating_add(ns)))
            );
            prop_assert_eq!(
                ledger.available(&tenant, Dimension::Work),
                Some(tenant_cap.saturating_sub(th.saturating_add(ts)))
            );
            prop_assert_eq!(
                ledger.open_reservation_count().saturating_add(ledger.tombstone_count()),
                ledger.reservation_count()
            );
        }
    }

    #[test]
    fn prop_child_allocator_depth_and_slot_budget_guards(
        hops in 1u64..8,
        slots in 1u64..20,
        work in 10u64..500,
        deadline in 100u64..5_000,
        now_offset in 1u64..100,
        req_id_bytes in any::<[u8; 32]>(),
    ) {
        let now = deadline.saturating_sub(now_offset.min(deadline));
        prop_assume!(now < deadline);
        let grant = Grant {
            request_id: RequestId(req_id_bytes),
            vector: vec_from(&[
                (Dimension::Hops, hops),
                (Dimension::PeerSlots, slots),
                (Dimension::Work, work),
            ]),
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant.clone());
        prop_assert_eq!(alloc.remaining_hops(), hops);
        prop_assert_eq!(alloc.grant(), &grant);
        prop_assert!(alloc.can_forward(now));
        prop_assert!(!alloc.can_forward(deadline));

        // Expired allocate rejected.
        let valid_child_vec = vec_from(&[
            (Dimension::Hops, hops.saturating_sub(1)),
            (Dimension::PeerSlots, 0),
            (Dimension::Work, 1),
        ]);
        prop_assert_eq!(
            alloc.allocate("c-exp", valid_child_vec.clone(), deadline),
            Err(AllocError::Expired)
        );

        // TooDeep rejected.
        let too_deep = vec_from(&[(Dimension::Hops, hops), (Dimension::PeerSlots, 0)]);
        prop_assert_eq!(alloc.allocate("c-deep", too_deep, now), Err(AllocError::TooDeep));

        // OutsideGrant dimension rejected.
        let outside = vec_from(&[
            (Dimension::Hops, hops.saturating_sub(1)),
            (Dimension::Bytes, 1),
        ]);
        prop_assert_eq!(
            alloc.allocate("c-out", outside, now),
            Err(AllocError::OutsideGrant(Dimension::Bytes))
        );

        // Valid allocation succeeds and preserves request_id and deadline.
        let cg = alloc.allocate("c-1", valid_child_vec.clone(), now);
        prop_assert_eq!(
            cg,
            Ok(Grant {
                request_id: RequestId(req_id_bytes),
                vector: valid_child_vec.clone(),
                deadline,
            })
        );
        prop_assert_eq!(
            alloc.remaining().get(&Dimension::PeerSlots).copied(),
            Some(slots.saturating_sub(1))
        );

        // Idempotent retry for c-1 succeeds without consuming another slot.
        prop_assert!(alloc.allocate("c-1", valid_child_vec, now).is_ok());
        prop_assert_eq!(
            alloc.remaining().get(&Dimension::PeerSlots).copied(),
            Some(slots.saturating_sub(1))
        );

        // Conflicting allocation for c-1 -> ChildConflict.
        let diff_vec = vec_from(&[
            (Dimension::Hops, hops.saturating_sub(1)),
            (Dimension::Work, 2),
        ]);
        prop_assert_eq!(
            alloc.allocate("c-1", diff_vec, now),
            Err(AllocError::ChildConflict)
        );

        // Zero-hop grant rejects forwarding with NoHopsLeft.
        let zero_hop_grant = Grant {
            request_id: RequestId(req_id_bytes),
            vector: vec_from(&[(Dimension::Hops, 0), (Dimension::PeerSlots, slots)]),
            deadline,
        };
        let mut z_alloc = ChildAllocator::new(zero_hop_grant);
        prop_assert!(!z_alloc.can_forward(now));
        prop_assert_eq!(
            z_alloc.allocate("c-z", vec_from(&[(Dimension::Hops, 0)]), now),
            Err(AllocError::NoHopsLeft)
        );
    }

    #[test]
    fn prop_child_allocator_partition_conservation_and_local_consume(
        hops in 1u64..6,
        total_slots in 3u64..40,
        total_work in 20u64..400,
        total_bytes in 20u64..400,
        local_work in 0u64..50,
        local_bytes in 0u64..50,
        children_specs in prop::collection::vec((0u64..5, 0u64..40, 0u64..40), 1..=8),
    ) {
        let deadline = 1_000u64;
        let now = 500u64;
        let grant = Grant {
            request_id: RequestId([9u8; 32]),
            vector: vec_from(&[
                (Dimension::Hops, hops),
                (Dimension::PeerSlots, total_slots),
                (Dimension::Work, total_work),
                (Dimension::Bytes, total_bytes),
            ]),
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);

        // Local consume forbids Hops and expired timestamps.
        prop_assert_eq!(
            alloc.consume(&vec_from(&[(Dimension::Hops, 1)]), now),
            Err(AllocError::OutsideGrant(Dimension::Hops))
        );
        prop_assert_eq!(
            alloc.consume(&vec_from(&[(Dimension::Work, 1)]), deadline),
            Err(AllocError::Expired)
        );

        let mut local_w = 0u64;
        let mut local_b = 0u64;
        let lw = local_work.min(total_work);
        let lb = local_bytes.min(total_bytes);
        if alloc
            .consume(&vec_from(&[(Dimension::Work, lw), (Dimension::Bytes, lb)]), now)
            .is_ok()
        {
            local_w = lw;
            local_b = lb;
        }

        for (i, (c_slots, c_work, c_bytes)) in children_specs.into_iter().enumerate() {
            let child_name = format!("child-{i}");
            let c_vec = vec_from(&[
                (Dimension::Hops, hops.saturating_sub(1)),
                (Dimension::PeerSlots, c_slots),
                (Dimension::Work, c_work),
                (Dimension::Bytes, c_bytes),
            ]);
            let _ = alloc.allocate(&child_name, c_vec, now);
        }

        let rem = alloc.remaining();
        let sum_slots: u64 = alloc
            .children()
            .values()
            .filter_map(|v| v.get(&Dimension::PeerSlots))
            .copied()
            .fold(0u64, u64::saturating_add);
        let sum_work: u64 = alloc
            .children()
            .values()
            .filter_map(|v| v.get(&Dimension::Work))
            .copied()
            .fold(0u64, u64::saturating_add);
        let sum_bytes: u64 = alloc
            .children()
            .values()
            .filter_map(|v| v.get(&Dimension::Bytes))
            .copied()
            .fold(0u64, u64::saturating_add);
        let forwards = u64::try_from(alloc.children().len()).unwrap_or(u64::MAX);

        prop_assert_eq!(
            rem.get(&Dimension::PeerSlots)
                .copied()
                .unwrap_or(0)
                .saturating_add(sum_slots)
                .saturating_add(forwards),
            total_slots
        );
        prop_assert_eq!(
            rem.get(&Dimension::Work)
                .copied()
                .unwrap_or(0)
                .saturating_add(sum_work)
                .saturating_add(local_w),
            total_work
        );
        prop_assert_eq!(
            rem.get(&Dimension::Bytes)
                .copied()
                .unwrap_or(0)
                .saturating_add(sum_bytes)
                .saturating_add(local_b),
            total_bytes
        );
        prop_assert_eq!(
            alloc.can_forward(now),
            rem.get(&Dimension::PeerSlots).copied().unwrap_or(0) > 0
        );
    }

    #[test]
    fn prop_u64_max_overflow_guards_fail_closed(
        initial_hold in 1u64..1_000,
        now in 10u64..1_000,
    ) {
        // ScopedLedger checked_add prevents u64::MAX wraparound.
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Bytes), u64::MAX);
        let mut ledger = ScopedLedger::new(limits, 10);
        prop_assert!(ledger
            .reserve(
                res_id(81),
                vec_from(&[(Dimension::Bytes, initial_hold)]),
                vec![Scope::Node],
                now.saturating_add(100),
                now,
            )
            .is_ok());
        prop_assert_eq!(
            ledger.reserve(
                res_id(82),
                vec_from(&[(Dimension::Bytes, u64::MAX)]),
                vec![Scope::Node],
                now.saturating_add(100),
                now,
            ),
            Err(BudgetError::OverCap(Scope::Node, Dimension::Bytes))
        );

        // ChildAllocator checked_add(1) prevents PeerSlots u64::MAX wraparound.
        let grant = Grant {
            request_id: RequestId([2u8; 32]),
            vector: vec_from(&[(Dimension::Hops, 2), (Dimension::PeerSlots, u64::MAX)]),
            deadline: now.saturating_add(100),
        };
        let mut alloc = ChildAllocator::new(grant);
        prop_assert_eq!(
            alloc.allocate(
                "c-max",
                vec_from(&[(Dimension::Hops, 1), (Dimension::PeerSlots, u64::MAX)]),
                now,
            ),
            Err(AllocError::Exhausted(Dimension::PeerSlots))
        );
    }
}
