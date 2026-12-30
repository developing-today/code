//! Property-based tests for `id_sync::federation::slices::b16_fanout_budget`
//! (Run 189, seed `cd1683a633eb7023`).
//!
//! Refs #10263.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, ReservationId, Scope, ScopedLedger,
    Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn make_vec(entries: &[(Dimension, u64)]) -> Vector {
    entries.iter().copied().collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_ledger_reserve_record_use_close_conservation(
        id in any::<ReservationId>(),
        cap in 1u64..=10_000,
        want_raw in 0u64..=10_000,
        use_raw in 0u64..=10_000,
        grace in 0u64..=500,
        now in 0u64..=10_000,
        ttl in 1u64..=10_000,
    ) {
        let want = want_raw % (cap + 1);
        let use_amt = if want == 0 { 0 } else { use_raw % (want + 1) };
        let expires_at = now.saturating_add(ttl);
        let tenant = Scope::Tenant("t1".to_owned());

        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), cap);
        limits.insert((tenant.clone(), Dimension::Work), cap);

        let mut ledger = ScopedLedger::new(limits, grace);
        prop_assert_eq!(ledger.grace(), grace);

        let vec = make_vec(&[(Dimension::Work, want)]);
        let scopes = vec![Scope::Node, tenant.clone()];

        let reserved = ledger.reserve(id, vec.clone(), scopes.clone(), expires_at, now).unwrap();
        prop_assert_eq!(reserved, vec);
        prop_assert!(ledger.is_open(&id));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
        for scope in &scopes {
            prop_assert_eq!(ledger.held(scope, Dimension::Work), want);
            prop_assert_eq!(ledger.spent(scope, Dimension::Work), 0);
            prop_assert_eq!(ledger.available(scope, Dimension::Work), Some(cap - want));
        }

        let delta = make_vec(&[(Dimension::Work, use_amt)]);
        ledger.record_use(&id, &delta, now).unwrap();
        for scope in &scopes {
            prop_assert_eq!(ledger.held(scope, Dimension::Work), want - use_amt);
            prop_assert_eq!(ledger.spent(scope, Dimension::Work), use_amt);
            prop_assert_eq!(ledger.available(scope, Dimension::Work), Some(cap - want));
        }

        let refund = ledger.close(&id).unwrap();
        prop_assert_eq!(refund.get(&Dimension::Work).copied(), Some(want - use_amt));
        prop_assert!(!ledger.is_open(&id));
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.reservation_count(), 1);
        for scope in &scopes {
            prop_assert_eq!(ledger.held(scope, Dimension::Work), 0);
            prop_assert_eq!(ledger.spent(scope, Dimension::Work), use_amt);
            prop_assert_eq!(ledger.available(scope, Dimension::Work), Some(cap - use_amt));
        }

        let second_refund = ledger.close(&id).unwrap();
        prop_assert!(second_refund.is_empty());
    }

    #[test]
    fn prop_ledger_retry_idempotence_and_binding_conflict(
        id in any::<ReservationId>(),
        cap in 2u64..=1_000,
        want in 1u64..=500,
        now in 0u64..=5_000,
        ttl in 1u64..=5_000,
    ) {
        let want = want.min(cap);
        let expires_at = now.saturating_add(ttl);
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Bytes), cap);
        let mut ledger = ScopedLedger::new(limits, 100);

        let vec = make_vec(&[(Dimension::Bytes, want)]);
        let scopes = vec![Scope::Node];
        let first = ledger.reserve(id, vec.clone(), scopes.clone(), expires_at, now).unwrap();
        let retry = ledger.reserve(id, vec, scopes.clone(), expires_at, now).unwrap();
        prop_assert_eq!(first, retry);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Bytes), want);
        prop_assert_eq!(ledger.reservation_count(), 1);

        let different_vec = make_vec(&[(Dimension::Bytes, want.saturating_sub(1))]);
        prop_assert_eq!(
            ledger.reserve(id, different_vec, scopes.clone(), expires_at, now),
            Err(BudgetError::BindingConflict)
        );
        prop_assert_eq!(
            ledger.reserve(id, make_vec(&[(Dimension::Bytes, want)]), scopes, expires_at + 1, now),
            Err(BudgetError::BindingConflict)
        );
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Bytes), want);
    }

    #[test]
    fn prop_ledger_scope_validation_and_missing_limit_atomicity(
        id in any::<ReservationId>(),
        node_cap in 10u64..=1_000,
        tenant_cap in 1u64..=500,
        now in 0u64..=1_000,
    ) {
        let tenant = Scope::Tenant("acme".to_owned());
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::PeerSlots), node_cap);
        limits.insert((tenant.clone(), Dimension::PeerSlots), tenant_cap);
        let mut ledger = ScopedLedger::new(limits, 50);

        let expires_at = now + 100;
        let small = make_vec(&[(Dimension::PeerSlots, 1)]);

        prop_assert_eq!(
            ledger.reserve(id, small.clone(), vec![tenant.clone()], expires_at, now),
            Err(BudgetError::MissingNodeScope)
        );
        prop_assert_eq!(
            ledger.reserve(id, small.clone(), vec![Scope::Node, Scope::Node], expires_at, now),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );
        prop_assert_eq!(
            ledger.reserve(id, make_vec(&[(Dimension::Bytes, 1)]), vec![Scope::Node], expires_at, now),
            Err(BudgetError::NoLimit(Scope::Node, Dimension::Bytes))
        );

        let over_tenant = make_vec(&[(Dimension::PeerSlots, tenant_cap + 1)]);
        let err = ledger.reserve(id, over_tenant, vec![Scope::Node, tenant.clone()], expires_at, now);
        prop_assert!(matches!(err, Err(BudgetError::OverCap(_, Dimension::PeerSlots))));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 0);
        prop_assert_eq!(ledger.held(&tenant, Dimension::PeerSlots), 0);
        prop_assert_eq!(ledger.reservation_count(), 0);
    }

    #[test]
    fn prop_ledger_record_use_bounds_and_outside_dimension(
        id in any::<ReservationId>(),
        cap in 1u64..=1_000,
        want in 1u64..=1_000,
        extra in 1u64..=100,
        now in 0u64..=1_000,
    ) {
        let want = want.min(cap);
        let expires_at = now + 50;
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), cap);
        let mut ledger = ScopedLedger::new(limits, 10);

        ledger
            .reserve(id, make_vec(&[(Dimension::Work, want)]), vec![Scope::Node], expires_at, now)
            .unwrap();

        prop_assert_eq!(
            ledger.record_use(&id, &make_vec(&[(Dimension::Bytes, 1)]), now),
            Err(BudgetError::OutsideReservation(Dimension::Bytes))
        );
        prop_assert_eq!(
            ledger.record_use(&id, &make_vec(&[(Dimension::Work, want + extra)]), now),
            Err(BudgetError::OverReservation(Dimension::Work))
        );
        prop_assert_eq!(
            ledger.record_use(&id, &make_vec(&[(Dimension::Work, 1)]), expires_at),
            Err(BudgetError::Expired)
        );
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);
    }

    #[test]
    fn prop_ledger_expiry_and_tombstone_pruning_lifecycle(
        id in any::<ReservationId>(),
        want in 1u64..=500,
        now in 0u64..=5_000,
        ttl in 1u64..=1_000,
        grace in 1u64..=1_000,
    ) {
        let expires_at = now + ttl;
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), want);
        let mut ledger = ScopedLedger::new(limits, grace);

        let vec = make_vec(&[(Dimension::Work, want)]);
        ledger.reserve(id, vec.clone(), vec![Scope::Node], expires_at, now).unwrap();

        // Open reservations are never pruned even past expiry + grace.
        prop_assert_eq!(ledger.prune(expires_at.saturating_add(grace).saturating_add(1)), 0);
        prop_assert_eq!(ledger.open_reservation_count(), 1);

        let closed = ledger.close_expired(expires_at);
        prop_assert_eq!(closed, vec![id]);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);

        // Before expiry + grace, tombstone stays and blocks reopening.
        let before_prune = expires_at.saturating_add(grace) - 1;
        prop_assert_eq!(ledger.prune(before_prune), 0);
        prop_assert_eq!(
            ledger.reserve(id, vec, vec![Scope::Node], expires_at, now),
            Err(BudgetError::Closed)
        );

        // At expiry + grace, tombstone is pruned.
        prop_assert_eq!(ledger.prune(expires_at.saturating_add(grace)), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
        prop_assert_eq!(ledger.reservation_count(), 0);
    }

    #[test]
    fn prop_child_allocator_depth_and_deadline_invariants(
        req_bytes in any::<[u8; 32]>(),
        hops in 0u64..=8,
        slots in 1u64..=16,
        deadline in 10u64..=1_000,
        extra_depth in 0u64..=4,
    ) {
        let grant = Grant {
            request_id: RequestId(req_bytes),
            vector: make_vec(&[(Dimension::Hops, hops), (Dimension::PeerSlots, slots)]),
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant.clone());
        prop_assert_eq!(alloc.remaining_hops(), hops);
        prop_assert_eq!(alloc.grant(), &grant);

        if hops == 0 {
            prop_assert!(!alloc.can_forward(deadline - 1));
            prop_assert_eq!(
                alloc.allocate("child-0", make_vec(&[(Dimension::Hops, 0)]), deadline - 1),
                Err(AllocError::NoHopsLeft)
            );
        } else {
            prop_assert!(alloc.can_forward(deadline - 1));
            prop_assert!(!alloc.can_forward(deadline));

            // Asking for >= parent hops fails with TooDeep.
            prop_assert_eq!(
                alloc.allocate(
                    "too-deep",
                    make_vec(&[(Dimension::Hops, hops + extra_depth)]),
                    deadline - 1,
                ),
                Err(AllocError::TooDeep)
            );
            prop_assert!(alloc.children().is_empty());

            // At or past deadline fails with Expired.
            prop_assert_eq!(
                alloc.allocate(
                    "late",
                    make_vec(&[(Dimension::Hops, hops - 1)]),
                    deadline,
                ),
                Err(AllocError::Expired)
            );

            // Valid child receives identical request_id and deadline.
            let child_grant = alloc
                .allocate("ok-child", make_vec(&[(Dimension::Hops, hops - 1)]), deadline - 1)
                .unwrap();
            prop_assert_eq!(child_grant.request_id, grant.request_id);
            prop_assert_eq!(child_grant.deadline, grant.deadline);
        }
    }

    #[test]
    fn prop_child_allocator_partition_conservation_and_idempotent_retry(
        req_bytes in any::<[u8; 32]>(),
        total_slots in 1u64..=20,
        total_work in 0u64..=200,
        requests in proptest::collection::vec((0u64..=5, 0u64..=50), 1..=6),
        local_work in 0u64..=100,
    ) {
        let grant = Grant {
            request_id: RequestId(req_bytes),
            vector: make_vec(&[
                (Dimension::Hops, 4),
                (Dimension::PeerSlots, total_slots),
                (Dimension::Work, total_work),
            ]),
            deadline: 1_000,
        };
        let mut alloc = ChildAllocator::new(grant);
        let mut used_local_work = 0u64;

        if alloc.consume(&make_vec(&[(Dimension::Work, local_work)]), 100).is_ok() {
            used_local_work += local_work;
        }

        for (idx, &(c_slots, c_work)) in requests.iter().enumerate() {
            let name = format!("peer-{idx}");
            let child_vec = make_vec(&[
                (Dimension::Hops, 3),
                (Dimension::PeerSlots, c_slots),
                (Dimension::Work, c_work),
            ]);
            let before_rem = alloc.remaining();
            if let Ok(granted) = alloc.allocate(&name, child_vec.clone(), 100) {
                // Retry with identical vector is idempotent.
                let retry = alloc.allocate(&name, child_vec.clone(), 100).unwrap();
                prop_assert_eq!(granted, retry);
                // Retry with different vector is a conflict.
                let conflict_vec = make_vec(&[
                    (Dimension::Hops, 2),
                    (Dimension::PeerSlots, c_slots),
                    (Dimension::Work, c_work),
                ]);
                prop_assert_eq!(
                    alloc.allocate(&name, conflict_vec, 100),
                    Err(AllocError::ChildConflict)
                );
            } else {
                prop_assert_eq!(alloc.remaining(), before_rem);
            }

            // Conservation check across PeerSlots and Work.
            let rem = alloc.remaining();
            let sum_child_slots: u64 = alloc
                .children()
                .values()
                .filter_map(|v| v.get(&Dimension::PeerSlots))
                .sum();
            let sum_child_work: u64 = alloc
                .children()
                .values()
                .filter_map(|v| v.get(&Dimension::Work))
                .sum();
            let forwards = alloc.children().len() as u64;
            prop_assert_eq!(
                rem.get(&Dimension::PeerSlots).copied().unwrap_or(0) + sum_child_slots + forwards,
                total_slots
            );
            prop_assert_eq!(
                rem.get(&Dimension::Work).copied().unwrap_or(0) + sum_child_work + used_local_work,
                total_work
            );
        }
    }

    #[test]
    fn prop_child_allocator_consume_rejects_hops_and_over_budget(
        req_bytes in any::<[u8; 32]>(),
        total_work in 0u64..=500,
        over in 1u64..=50,
    ) {
        let grant = Grant {
            request_id: RequestId(req_bytes),
            vector: make_vec(&[
                (Dimension::Hops, 2),
                (Dimension::PeerSlots, 2),
                (Dimension::Work, total_work),
            ]),
            deadline: 500,
        };
        let mut alloc = ChildAllocator::new(grant);
        let before = alloc.remaining();

        prop_assert_eq!(
            alloc.consume(&make_vec(&[(Dimension::Hops, 1)]), 100),
            Err(AllocError::OutsideGrant(Dimension::Hops))
        );
        prop_assert_eq!(
            alloc.consume(&make_vec(&[(Dimension::Work, total_work + over)]), 100),
            Err(AllocError::Exhausted(Dimension::Work))
        );
        prop_assert_eq!(
            alloc.consume(&make_vec(&[(Dimension::Bytes, 1)]), 100),
            Err(AllocError::OutsideGrant(Dimension::Bytes))
        );
        prop_assert_eq!(alloc.remaining(), before);
    }
}
