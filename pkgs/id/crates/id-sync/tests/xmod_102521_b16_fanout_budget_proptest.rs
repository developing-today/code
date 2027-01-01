//! Property-based integration tests for `id_sync::federation::slices::b16_fanout_budget` (Refs #10263).
//!
//! Covers `ScopedLedger` and `ChildAllocator` invariants (S1.54–S1.57, S1.61):
//! atomic multi-scope reservation, cap enforcement, idempotent retry vs. binding
//! conflict, use-to-spent conservation, refund-on-close, tombstone grace pruning,
//! lazy expiry reclamation, hop-depth monotonic decrement, peer-slot tree
//! conservation, and local consumption bounds.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn vec_of(entries: &[(Dimension, u64)]) -> Vector {
    entries.iter().copied().collect()
}

fn limits_of(entries: &[(Scope, Dimension, u64)]) -> BTreeMap<(Scope, Dimension), u64> {
    entries
        .iter()
        .map(|(scope, dim, cap)| ((scope.clone(), *dim), *cap))
        .collect()
}

proptest! {
    #[test]
    fn prop_scoped_ledger_rejects_duplicate_missing_node_no_limit_and_expired(
        id in any::<[u8; 32]>(),
        cap in 1u64..10_000u64,
        want in 1u64..10_000u64,
        expires_at in 0u64..1_000_000u64,
        extra in 0u64..10_000u64,
        grace in 0u64..1_000u64,
    ) {
        let tenant = Scope::Tenant(String::from("tenant-a"));
        let mut ledger = ScopedLedger::new(
            limits_of(&[
                (Scope::Node, Dimension::Work, cap),
                (tenant.clone(), Dimension::Work, cap),
            ]),
            grace,
        );
        prop_assert_eq!(ledger.grace(), grace);

        let v = vec_of(&[(Dimension::Work, want.min(cap))]);
        let dup = ledger.reserve(
            id,
            v.clone(),
            vec![Scope::Node, Scope::Node],
            expires_at.saturating_add(10),
            expires_at,
        );
        prop_assert_eq!(dup, Err(BudgetError::DuplicateScope(Scope::Node)));

        let missing = ledger.reserve(
            id,
            v.clone(),
            vec![tenant.clone()],
            expires_at.saturating_add(10),
            expires_at,
        );
        prop_assert_eq!(missing, Err(BudgetError::MissingNodeScope));

        let expired = ledger.reserve(
            id,
            v,
            vec![Scope::Node, tenant.clone()],
            expires_at,
            expires_at.saturating_add(extra),
        );
        prop_assert_eq!(expired, Err(BudgetError::Expired));

        let unconfigured = ledger.reserve(
            id,
            vec_of(&[(Dimension::Bytes, 1)]),
            vec![Scope::Node, tenant],
            expires_at.saturating_add(10),
            expires_at,
        );
        prop_assert_eq!(
            unconfigured,
            Err(BudgetError::NoLimit(Scope::Node, Dimension::Bytes))
        );

        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.reservation_count(), 0);
    }

    #[test]
    fn prop_scoped_ledger_atomic_multi_scope_reserve_retry_and_conflict(
        id_a in any::<[u8; 32]>(),
        id_b in any::<[u8; 32]>(),
        req_bytes in any::<[u8; 32]>(),
        tenant_cap in 1u64..1_000u64,
        node_extra in 1u64..1_000u64,
        want_raw in 0u64..1_000u64,
        now in 0u64..100_000u64,
        ttl in 1u64..10_000u64,
    ) {
        prop_assume!(id_a != id_b);
        let node_cap = tenant_cap.saturating_add(node_extra);
        let tenant = Scope::Tenant(String::from("tenant-x"));
        let query = Scope::Query(RequestId(req_bytes));
        let mut ledger = ScopedLedger::new(
            limits_of(&[
                (Scope::Node, Dimension::Work, node_cap),
                (tenant.clone(), Dimension::Work, tenant_cap),
                (query.clone(), Dimension::Work, node_cap),
            ]),
            30,
        );

        let want = want_raw % (tenant_cap + 1);
        let expires_at = now.saturating_add(ttl);
        let scopes = vec![Scope::Node, tenant.clone(), query.clone()];
        let vec = vec_of(&[(Dimension::Work, want)]);

        let res = ledger.reserve(id_a, vec.clone(), scopes.clone(), expires_at, now);
        prop_assert_eq!(res, Ok(vec.clone()));
        prop_assert!(ledger.is_open(&id_a));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want);
        prop_assert_eq!(ledger.held(&tenant, Dimension::Work), want);
        prop_assert_eq!(ledger.held(&query, Dimension::Work), want);

        // Idempotent retry returns the same vector without double-counting held.
        let retry = ledger.reserve(id_a, vec.clone(), scopes.clone(), expires_at, now);
        prop_assert_eq!(retry, Ok(vec));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want);

        // Different expiry for same id is a binding conflict and mutates nothing.
        let conflict = ledger.reserve(
            id_a,
            vec_of(&[(Dimension::Work, want)]),
            scopes.clone(),
            expires_at.saturating_add(1),
            now,
        );
        prop_assert_eq!(conflict, Err(BudgetError::BindingConflict));

        // Exceeding tenant cap refuses atomically and leaves Node held untouched.
        let over_tenant = tenant_cap.saturating_sub(want).saturating_add(1);
        let over_res = ledger.reserve(
            id_b,
            vec_of(&[(Dimension::Work, over_tenant)]),
            scopes,
            expires_at,
            now,
        );
        prop_assert_eq!(
            over_res,
            Err(BudgetError::OverCap(tenant, Dimension::Work))
        );
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want);
        prop_assert_eq!(ledger.open_reservation_count(), 1);
    }

    #[test]
    fn prop_scoped_ledger_use_close_refund_and_tombstone_pruning(
        id in any::<[u8; 32]>(),
        cap in 2u64..10_000u64,
        reserve_raw in 1u64..10_000u64,
        use1_raw in 0u64..10_000u64,
        use2_raw in 0u64..10_000u64,
        now in 0u64..100_000u64,
        ttl in 1u64..5_000u64,
        grace in 1u64..5_000u64,
    ) {
        let mut ledger = ScopedLedger::new(
            limits_of(&[(Scope::Node, Dimension::Bytes, cap)]),
            grace,
        );
        let reserved = 1 + (reserve_raw % cap);
        let expires_at = now.saturating_add(ttl);
        let vec = vec_of(&[(Dimension::Bytes, reserved)]);
        prop_assert_eq!(
            ledger.reserve(id, vec.clone(), vec![Scope::Node], expires_at, now),
            Ok(vec.clone())
        );

        let use1 = use1_raw % (reserved + 1);
        let rem1 = reserved - use1;
        let use2 = use2_raw % (rem1 + 1);
        let total_used = use1 + use2;

        prop_assert_eq!(
            ledger.record_use(&id, &vec_of(&[(Dimension::Bytes, use1)]), now),
            Ok(())
        );
        prop_assert_eq!(
            ledger.record_use(&id, &vec_of(&[(Dimension::Bytes, use2)]), now),
            Ok(())
        );
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Bytes), reserved - total_used);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Bytes), total_used);
        prop_assert_eq!(ledger.available(&Scope::Node, Dimension::Bytes), Some(cap - reserved));

        // Recording use outside reserved dimensions or past remaining is refused cleanly.
        prop_assert_eq!(
            ledger.record_use(&id, &vec_of(&[(Dimension::Work, 1)]), now),
            Err(BudgetError::OutsideReservation(Dimension::Work))
        );
        prop_assert_eq!(
            ledger.record_use(&id, &vec_of(&[(Dimension::Bytes, (reserved - total_used) + 1)]), now),
            Err(BudgetError::OverReservation(Dimension::Bytes))
        );
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Bytes), total_used);

        // Close refunds unused held budget, preserves spent, and second close refunds nothing.
        let refund = ledger.close(&id);
        prop_assert_eq!(refund, Ok(vec_of(&[(Dimension::Bytes, reserved - total_used)])));
        prop_assert_eq!(ledger.close(&id), Ok(Vector::new()));
        prop_assert!(!ledger.is_open(&id));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Bytes), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Bytes), total_used);
        prop_assert_eq!(ledger.available(&Scope::Node, Dimension::Bytes), Some(cap - total_used));
        prop_assert_eq!(ledger.tombstone_count(), 1);

        // Closed reservation cannot be reopened before tombstone prune.
        prop_assert_eq!(
            ledger.reserve(id, vec.clone(), vec![Scope::Node], expires_at, now),
            Err(BudgetError::Closed)
        );
        let before_prune = expires_at.saturating_add(grace).saturating_sub(1);
        prop_assert_eq!(ledger.prune(before_prune), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);

        let at_prune = expires_at.saturating_add(grace);
        prop_assert_eq!(ledger.prune(at_prune), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
        prop_assert_eq!(ledger.reservation_count(), 0);
    }

    #[test]
    fn prop_scoped_ledger_lazy_expiry_reclaims_cap_and_prune_keeps_open(
        id_a in any::<[u8; 32]>(),
        id_b in any::<[u8; 32]>(),
        cap in 1u64..10_000u64,
        t0 in 0u64..100_000u64,
        ttl in 1u64..5_000u64,
        grace in 0u64..5_000u64,
    ) {
        prop_assume!(id_a != id_b);
        let mut ledger = ScopedLedger::new(
            limits_of(&[(Scope::Node, Dimension::PeerSlots, cap)]),
            grace,
        );
        let exp_a = t0.saturating_add(ttl);
        let full = vec_of(&[(Dimension::PeerSlots, cap)]);
        prop_assert_eq!(
            ledger.reserve(id_a, full.clone(), vec![Scope::Node], exp_a, t0),
            Ok(full.clone())
        );

        // Prune must never drop an open reservation even far past expiry + grace.
        prop_assert_eq!(ledger.prune(exp_a.saturating_add(grace).saturating_add(100)), 0);
        prop_assert!(ledger.is_open(&id_a));

        // Reserving full cap for id_b at exp_a lazily closes expired id_a and succeeds.
        let exp_b = exp_a.saturating_add(ttl);
        prop_assert_eq!(
            ledger.reserve(id_b, full.clone(), vec![Scope::Node], exp_b, exp_a),
            Ok(full)
        );
        prop_assert!(!ledger.is_open(&id_a));
        prop_assert!(ledger.is_open(&id_b));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), cap);
    }

    #[test]
    fn prop_child_allocator_conserves_peer_slots_and_work_across_children(
        req_bytes in any::<[u8; 32]>(),
        hops in 1u64..16u64,
        total_slots in 2u64..200u64,
        total_work in 2u64..10_000u64,
        deadline in 10u64..100_000u64,
        s1_raw in 0u64..100u64,
        s2_raw in 0u64..100u64,
        w1_raw in 0u64..5_000u64,
        w2_raw in 0u64..5_000u64,
    ) {
        let grant = Grant {
            request_id: RequestId(req_bytes),
            vector: vec_of(&[
                (Dimension::Hops, hops),
                (Dimension::PeerSlots, total_slots),
                (Dimension::Work, total_work),
            ]),
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant.clone());
        prop_assert_eq!(alloc.remaining_hops(), hops);
        prop_assert_eq!(alloc.grant(), &grant);
        prop_assert!(alloc.can_forward(deadline - 1));
        prop_assert!(!alloc.can_forward(deadline));

        // Allocate two children; each forward costs child_slots + 1 peer slot.
        let max_s1 = total_slots - 2;
        let s1 = s1_raw % (max_s1 + 1);
        let max_s2 = total_slots - 2 - s1;
        let s2 = s2_raw % (max_s2 + 1);

        let w1 = w1_raw % (total_work + 1);
        let w2 = w2_raw % (total_work - w1 + 1);

        let v1 = vec_of(&[
            (Dimension::Hops, hops - 1),
            (Dimension::PeerSlots, s1),
            (Dimension::Work, w1),
        ]);
        let v2 = vec_of(&[
            (Dimension::Hops, hops - 1),
            (Dimension::PeerSlots, s2),
            (Dimension::Work, w2),
        ]);

        let Ok(g1) = alloc.allocate("child-1", v1.clone(), deadline - 1) else {
            prop_assert!(false, "first child allocation within grant must succeed");
            return Ok(());
        };
        let Ok(g2) = alloc.allocate("child-2", v2.clone(), deadline - 1) else {
            prop_assert!(false, "second child allocation within grant must succeed");
            return Ok(());
        };
        prop_assert_eq!(g1.deadline, deadline);
        prop_assert_eq!(g2.deadline, deadline);
        prop_assert_eq!(g1.request_id, RequestId(req_bytes));
        prop_assert_eq!(g2.request_id, RequestId(req_bytes));
        prop_assert_eq!(alloc.children().len(), 2);

        let rem = alloc.remaining();
        let rem_slots = rem.get(&Dimension::PeerSlots).copied().unwrap_or(0);
        let rem_work = rem.get(&Dimension::Work).copied().unwrap_or(0);
        prop_assert_eq!(s1 + s2 + 2 + rem_slots, total_slots);
        prop_assert_eq!(w1 + w2 + rem_work, total_work);
        prop_assert_eq!(alloc.can_forward(deadline - 1), rem_slots > 0);
    }

    #[test]
    fn prop_child_allocator_retry_conflict_and_hop_errors(
        req_bytes in any::<[u8; 32]>(),
        hops in 1u64..16u64,
        deadline in 10u64..100_000u64,
        extra_late in 0u64..10_000u64,
    ) {
        let grant = Grant {
            request_id: RequestId(req_bytes),
            vector: vec_of(&[(Dimension::Hops, hops), (Dimension::PeerSlots, 2)]),
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);
        let child_vec = vec_of(&[(Dimension::Hops, hops - 1), (Dimension::PeerSlots, 0)]);

        // Expired allocation is refused.
        prop_assert_eq!(
            alloc.allocate("c1", child_vec.clone(), deadline.saturating_add(extra_late)),
            Err(AllocError::Expired)
        );

        // Requesting >= grant hops is TooDeep.
        prop_assert_eq!(
            alloc.allocate(
                "c1",
                vec_of(&[(Dimension::Hops, hops), (Dimension::PeerSlots, 0)]),
                deadline - 1
            ),
            Err(AllocError::TooDeep)
        );

        let Ok(first) = alloc.allocate("c1", child_vec.clone(), deadline - 1) else {
            prop_assert!(false, "valid allocation must succeed");
            return Ok(());
        };
        let rem_after_first = alloc.remaining();

        // Exact retry returns same grant and consumes no extra slot.
        prop_assert_eq!(alloc.allocate("c1", child_vec, deadline - 1), Ok(first));
        prop_assert_eq!(alloc.remaining(), rem_after_first);

        // Different vector for same child returns ChildConflict.
        prop_assert_eq!(
            alloc.allocate(
                "c1",
                vec_of(&[(Dimension::Hops, hops - 1), (Dimension::PeerSlots, 1)]),
                deadline - 1
            ),
            Err(AllocError::ChildConflict)
        );

        // Zero-hop grant refuses forwarding with NoHopsLeft.
        let mut leaf = ChildAllocator::new(Grant {
            request_id: RequestId(req_bytes),
            vector: vec_of(&[(Dimension::Hops, 0), (Dimension::PeerSlots, 5)]),
            deadline,
        });
        prop_assert!(!leaf.can_forward(deadline - 1));
        prop_assert_eq!(
            leaf.allocate("c2", vec_of(&[(Dimension::PeerSlots, 0)]), deadline - 1),
            Err(AllocError::NoHopsLeft)
        );
    }

    #[test]
    fn prop_child_allocator_consume_enforces_bounds_and_rejects_hops(
        req_bytes in any::<[u8; 32]>(),
        total_work in 1u64..10_000u64,
        spend_raw in 0u64..10_000u64,
        deadline in 10u64..100_000u64,
    ) {
        let mut alloc = ChildAllocator::new(Grant {
            request_id: RequestId(req_bytes),
            vector: vec_of(&[
                (Dimension::Hops, 3),
                (Dimension::PeerSlots, 4),
                (Dimension::Work, total_work),
            ]),
            deadline,
        });

        prop_assert_eq!(
            alloc.consume(&vec_of(&[(Dimension::Hops, 1)]), deadline - 1),
            Err(AllocError::OutsideGrant(Dimension::Hops))
        );
        prop_assert_eq!(
            alloc.consume(&vec_of(&[(Dimension::Bytes, 1)]), deadline - 1),
            Err(AllocError::OutsideGrant(Dimension::Bytes))
        );
        prop_assert_eq!(
            alloc.consume(&vec_of(&[(Dimension::Work, 1)]), deadline),
            Err(AllocError::Expired)
        );

        let spend = spend_raw % (total_work + 1);
        prop_assert_eq!(
            alloc.consume(&vec_of(&[(Dimension::Work, spend)]), deadline - 1),
            Ok(())
        );
        let expected_rem = total_work - spend;
        prop_assert_eq!(
            alloc.remaining().get(&Dimension::Work).copied(),
            Some(expected_rem)
        );

        // Exceeding remaining or overflowing u64 returns Exhausted and preserves remaining.
        prop_assert_eq!(
            alloc.consume(&vec_of(&[(Dimension::Work, expected_rem + 1)]), deadline - 1),
            Err(AllocError::Exhausted(Dimension::Work))
        );
        prop_assert_eq!(
            alloc.consume(&vec_of(&[(Dimension::Work, u64::MAX)]), deadline - 1),
            Err(AllocError::Exhausted(Dimension::Work))
        );
        prop_assert_eq!(
            alloc.remaining().get(&Dimension::Work).copied(),
            Some(expected_rem)
        );
    }
}
