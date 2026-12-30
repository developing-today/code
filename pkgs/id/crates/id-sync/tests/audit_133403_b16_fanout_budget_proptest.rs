//! Property-based tests for `id_sync::federation::slices::b16_fanout_budget`
//! (`ScopedLedger` atomic multi-scope reservations, usage/refund conservation,
//! tombstone grace pruning, and `ChildAllocator` depth/breadth partitioning).
//!
//! Producer batch: Run 153 (`id-sync-audit-133403-b16-fanout-budget-v1`,
//! seed `279c048c06124343`).
//! Refs #10263.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, ReservationId, Scope, ScopedLedger,
    Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn make_vec(slots: u64, work: u64, bytes: u64) -> Vector {
    let mut v = Vector::new();
    v.insert(Dimension::PeerSlots, slots);
    v.insert(Dimension::Work, work);
    v.insert(Dimension::Bytes, bytes);
    v
}

fn make_limits(
    node_cap: u64,
    tenant_cap: u64,
    tenant_name: &str,
) -> BTreeMap<(Scope, Dimension), u64> {
    let mut limits = BTreeMap::new();
    for dim in [Dimension::PeerSlots, Dimension::Work, Dimension::Bytes] {
        limits.insert((Scope::Node, dim), node_cap);
        limits.insert((Scope::Tenant(tenant_name.to_owned()), dim), tenant_cap);
    }
    limits
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn scoped_ledger_enforces_scope_rules_idempotent_retry_and_binding_conflict(
        node_cap in 10u64..=500u64,
        want in 1u64..=10u64,
        expires_at in 20u64..=1_000u64,
        res_id in prop::array::uniform32(any::<u8>()),
    ) {
        let tenant = Scope::Tenant("alpha".to_owned());
        let mut ledger = ScopedLedger::new(make_limits(node_cap, node_cap, "alpha"), 25);
        let vec = make_vec(want, want, want);
        let scopes = vec![tenant.clone(), Scope::Node];

        // Missing Scope::Node is refused without mutating state.
        prop_assert_eq!(
            ledger.reserve(res_id, vec.clone(), vec![tenant.clone()], expires_at, 10),
            Err(BudgetError::MissingNodeScope),
        );
        prop_assert_eq!(ledger.reservation_count(), 0);

        // Duplicate scope is refused without mutating state.
        prop_assert_eq!(
            ledger.reserve(
                res_id,
                vec.clone(),
                vec![Scope::Node, Scope::Node],
                expires_at,
                10,
            ),
            Err(BudgetError::DuplicateScope(Scope::Node)),
        );
        prop_assert_eq!(ledger.reservation_count(), 0);

        // Unconfigured dimension (Hops) returns NoLimit.
        let mut hops_vec = Vector::new();
        hops_vec.insert(Dimension::Hops, 1);
        prop_assert_eq!(
            ledger.reserve(res_id, hops_vec, vec![Scope::Node], expires_at, 10),
            Err(BudgetError::NoLimit(Scope::Node, Dimension::Hops)),
        );

        // Valid reservation succeeds; exact retry is idempotent and does not double-charge.
        prop_assert_eq!(
            ledger.reserve(res_id, vec.clone(), scopes.clone(), expires_at, 10),
            Ok(vec.clone()),
        );
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want);
        prop_assert_eq!(
            ledger.reserve(res_id, vec.clone(), scopes.clone(), expires_at, 10),
            Ok(vec.clone()),
        );
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want);

        // Same ID with altered expiry or vector returns BindingConflict without mutation.
        prop_assert_eq!(
            ledger.reserve(res_id, vec, scopes, expires_at + 1, 10),
            Err(BudgetError::BindingConflict),
        );
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want);
    }

    #[test]
    fn scoped_ledger_record_use_and_close_conserve_held_spent_and_refund(
        cap in 50u64..=500u64,
        reserved_work in 1u64..=50u64,
        use_frac in 0u64..=50u64,
        res_id in prop::array::uniform32(any::<u8>()),
    ) {
        let tenant = Scope::Tenant("t1".to_owned());
        let mut ledger = ScopedLedger::new(make_limits(cap, cap, "t1"), 15);
        let mut vec = Vector::new();
        vec.insert(Dimension::Work, reserved_work);
        let scopes = vec![tenant.clone(), Scope::Node];

        ledger
            .reserve(res_id, vec, scopes.clone(), 100, 10)
            .unwrap();

        let used = use_frac.min(reserved_work);
        let mut delta = Vector::new();
        delta.insert(Dimension::Work, used);
        prop_assert_eq!(ledger.record_use(&res_id, &delta, 20), Ok(()));

        for scope in &scopes {
            prop_assert_eq!(ledger.spent(scope, Dimension::Work), used);
            prop_assert_eq!(ledger.held(scope, Dimension::Work), reserved_work - used);
            prop_assert_eq!(
                ledger.available(scope, Dimension::Work),
                Some(cap - reserved_work),
            );
        }

        // Unreserved dimension is rejected without changing counters.
        let mut outside = Vector::new();
        outside.insert(Dimension::Bytes, 1);
        prop_assert_eq!(
            ledger.record_use(&res_id, &outside, 20),
            Err(BudgetError::OutsideReservation(Dimension::Bytes)),
        );

        // Exceeding reserved amount is rejected without changing counters.
        let mut over = Vector::new();
        over.insert(Dimension::Work, (reserved_work - used) + 1);
        prop_assert_eq!(
            ledger.record_use(&res_id, &over, 20),
            Err(BudgetError::OverReservation(Dimension::Work)),
        );

        // Closing refunds unused held amount; spent remains charged.
        let refund = ledger.close(&res_id).unwrap();
        prop_assert_eq!(refund.get(&Dimension::Work).copied(), Some(reserved_work - used));
        for scope in &scopes {
            prop_assert_eq!(ledger.held(scope, Dimension::Work), 0);
            prop_assert_eq!(ledger.spent(scope, Dimension::Work), used);
            prop_assert_eq!(ledger.available(scope, Dimension::Work), Some(cap - used));
        }

        // Second close is idempotent and refunds nothing.
        prop_assert!(ledger.close(&res_id).unwrap().is_empty());
        prop_assert!(!ledger.is_open(&res_id));
    }

    #[test]
    fn scoped_ledger_invariants_hold_under_mixed_operations(
        node_cap in 10u64..=120u64,
        tenant_cap in 10u64..=120u64,
        grace in 0u64..=30u64,
        ops in prop::collection::vec((0u8..5u8, 0u8..6u8, 1u64..=25u64, 0u64..=100u64), 1..=36),
    ) {
        let tenant = Scope::Tenant("mix".to_owned());
        let mut ledger = ScopedLedger::new(make_limits(node_cap, tenant_cap, "mix"), grace);
        let mut prev_node_spent = 0u64;
        let mut prev_tenant_spent = 0u64;

        for (op, idx, amt, now) in ops {
            let mut id: ReservationId = [0u8; 32];
            id[0] = idx;
            let expires_at = 30 + u64::from(idx) * 10;
            let mut v = Vector::new();
            v.insert(Dimension::Work, amt);

            match op {
                0 => {
                    let _ = ledger.reserve(id, v, vec![tenant.clone(), Scope::Node], expires_at, now);
                }
                1 => {
                    let _ = ledger.record_use(&id, &v, now);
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

            let n_held = ledger.held(&Scope::Node, Dimension::Work);
            let n_spent = ledger.spent(&Scope::Node, Dimension::Work);
            let t_held = ledger.held(&tenant, Dimension::Work);
            let t_spent = ledger.spent(&tenant, Dimension::Work);

            prop_assert!(n_held + n_spent <= node_cap);
            prop_assert!(t_held + t_spent <= tenant_cap);
            prop_assert!(n_spent >= prev_node_spent);
            prop_assert!(t_spent >= prev_tenant_spent);
            prev_node_spent = n_spent;
            prev_tenant_spent = t_spent;

            prop_assert_eq!(
                ledger.available(&Scope::Node, Dimension::Work),
                Some(node_cap - (n_held + n_spent)),
            );
            prop_assert_eq!(
                ledger.open_reservation_count() + ledger.tombstone_count(),
                ledger.reservation_count(),
            );
        }
    }

    #[test]
    fn scoped_ledger_tombstones_respect_saturating_grace_window(
        expires_at in prop_oneof![20u64..=1_000u64, Just(u64::MAX)],
        grace in prop_oneof![1u64..=500u64, Just(u64::MAX)],
        res_id in prop::array::uniform32(any::<u8>()),
    ) {
        let mut ledger = ScopedLedger::new(make_limits(100, 100, "g"), grace);
        let vec = make_vec(1, 1, 1);
        ledger
            .reserve(res_id, vec.clone(), vec![Scope::Node], expires_at, 10)
            .unwrap();

        let prune_at = expires_at.saturating_add(grace);
        // Open reservations are never dropped by prune.
        prop_assert_eq!(ledger.prune(prune_at), 0);
        prop_assert_eq!(ledger.open_reservation_count(), 1);

        ledger.close(&res_id).unwrap();
        prop_assert_eq!(ledger.tombstone_count(), 1);

        // Before prune_at, tombstone stays and blocks reopening.
        if prune_at > 0 {
            prop_assert_eq!(ledger.prune(prune_at - 1), 0);
            prop_assert_eq!(
                ledger.reserve(res_id, vec, vec![Scope::Node], expires_at, 10),
                Err(BudgetError::Closed),
            );
        }

        // At prune_at, tombstone is pruned.
        prop_assert_eq!(ledger.prune(prune_at), 1);
        prop_assert_eq!(ledger.reservation_count(), 0);
    }

    #[test]
    fn child_allocator_enforces_depth_strict_decrease_and_breadth_partition(
        parent_hops in 1u64..=8u64,
        total_slots in 1u64..=12u64,
        total_work in 10u64..=200u64,
        deadline in 50u64..=1_000u64,
        child_requests in prop::collection::vec((0u64..=10u64, 0u64..=4u64, 0u64..=40u64), 1..=8),
    ) {
        let mut grant_vec = Vector::new();
        grant_vec.insert(Dimension::Hops, parent_hops);
        grant_vec.insert(Dimension::PeerSlots, total_slots);
        grant_vec.insert(Dimension::Work, total_work);

        let grant = Grant {
            request_id: RequestId([0x42; 32]),
            vector: grant_vec,
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);
        prop_assert_eq!(alloc.remaining_hops(), parent_hops);

        let mut allocated_slots_sum = 0u64;
        let mut allocated_work_sum = 0u64;
        let mut child_count = 0u64;

        for (i, (req_hops, req_slots, req_work)) in child_requests.into_iter().enumerate() {
            let child_name = format!("peer-{i}");
            let mut cv = Vector::new();
            cv.insert(Dimension::Hops, req_hops);
            cv.insert(Dimension::PeerSlots, req_slots);
            cv.insert(Dimension::Work, req_work);

            let res = alloc.allocate(&child_name, cv.clone(), 10);
            if req_hops >= parent_hops {
                prop_assert_eq!(res, Err(AllocError::TooDeep));
            } else if let Ok(child_grant) = res {
                prop_assert_eq!(child_grant.request_id, RequestId([0x42; 32]));
                prop_assert_eq!(child_grant.deadline, deadline);
                prop_assert!(child_grant.vector[&Dimension::Hops] < parent_hops);
                allocated_slots_sum += req_slots;
                allocated_work_sum += req_work;
                child_count += 1;

                // Idempotent retry for same child returns identical grant.
                prop_assert_eq!(alloc.allocate(&child_name, cv.clone(), 10), Ok(child_grant));

                // Different vector for same child is a conflict.
                let mut diff = cv;
                diff.insert(Dimension::Work, req_work.saturating_add(1));
                prop_assert_eq!(
                    alloc.allocate(&child_name, diff, 10),
                    Err(AllocError::ChildConflict),
                );
            }

            // Conservation invariant across PeerSlots and Work.
            let rem = alloc.remaining();
            prop_assert_eq!(
                allocated_slots_sum + child_count + rem[&Dimension::PeerSlots],
                total_slots,
            );
            prop_assert_eq!(allocated_work_sum + rem[&Dimension::Work], total_work);
            prop_assert_eq!(
                alloc.can_forward(10),
                rem[&Dimension::PeerSlots] > 0 && parent_hops > 0,
            );
            prop_assert!(!alloc.can_forward(deadline));
        }
    }

    #[test]
    fn child_allocator_consume_and_zero_hop_rejection(
        total_work in 1u64..=100u64,
        consume_work in 0u64..=120u64,
        deadline in 20u64..=500u64,
    ) {
        let mut grant_vec = Vector::new();
        grant_vec.insert(Dimension::Hops, 0);
        grant_vec.insert(Dimension::PeerSlots, 4);
        grant_vec.insert(Dimension::Work, total_work);

        let mut alloc = ChildAllocator::new(Grant {
            request_id: RequestId([0x99; 32]),
            vector: grant_vec,
            deadline,
        });

        // Zero hops cannot forward even with available PeerSlots.
        prop_assert!(!alloc.can_forward(10));
        let mut cv = Vector::new();
        cv.insert(Dimension::Hops, 0);
        prop_assert_eq!(alloc.allocate("p0", cv, 10), Err(AllocError::NoHopsLeft));

        // Consuming Hops is always OutsideGrant.
        let mut bad_hops = Vector::new();
        bad_hops.insert(Dimension::Hops, 1);
        prop_assert_eq!(
            alloc.consume(&bad_hops, 10),
            Err(AllocError::OutsideGrant(Dimension::Hops)),
        );

        // Consuming at deadline is Expired.
        let mut delta = Vector::new();
        delta.insert(Dimension::Work, consume_work);
        prop_assert_eq!(alloc.consume(&delta, deadline), Err(AllocError::Expired));

        // Consuming before deadline succeeds iff consume_work <= total_work.
        if consume_work <= total_work {
            prop_assert_eq!(alloc.consume(&delta, 10), Ok(()));
            prop_assert_eq!(alloc.remaining()[&Dimension::Work], total_work - consume_work);
        } else {
            prop_assert_eq!(
                alloc.consume(&delta, 10),
                Err(AllocError::Exhausted(Dimension::Work)),
            );
            prop_assert_eq!(alloc.remaining()[&Dimension::Work], total_work);
        }
    }
}
