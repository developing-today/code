//! Property-based tests for `id_sync::federation::slices::b16_fanout_budget` (#10263).
//!
//! Covers `ScopedLedger` atomic multi-scope conservation (`held + spent <= limit`),
//! idempotent retry and binding-conflict detection, use recording, close refunds,
//! tombstone grace pruning, scope validation, and `ChildAllocator` depth/breadth
//! partitioning and expiry invariants.

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, ReservationId, Scope, ScopedLedger,
    Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn vec_work_bytes(work: u64, bytes: u64) -> Vector {
    let mut v = Vector::new();
    v.insert(Dimension::Work, work);
    v.insert(Dimension::Bytes, bytes);
    v
}

proptest! {
    #[test]
    fn scoped_ledger_conservation_idempotent_retry_and_binding_conflict(
        res_id in any::<ReservationId>(),
        node_work_cap in 10u64..=1_000,
        node_bytes_cap in 10u64..=1_000,
        tenant_work_cap in 10u64..=1_000,
        tenant_bytes_cap in 10u64..=1_000,
        want_work_frac in 0u64..=100,
        want_bytes_frac in 0u64..=100,
        now in 0u64..=10_000,
        ttl in 1u64..=5_000,
    ) {
        let tenant = Scope::Tenant("t1".to_owned());
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), node_work_cap);
        limits.insert((Scope::Node, Dimension::Bytes), node_bytes_cap);
        limits.insert((tenant.clone(), Dimension::Work), tenant_work_cap);
        limits.insert((tenant.clone(), Dimension::Bytes), tenant_bytes_cap);

        let min_work = node_work_cap.min(tenant_work_cap);
        let min_bytes = node_bytes_cap.min(tenant_bytes_cap);
        let want_work = (min_work * want_work_frac) / 100;
        let want_bytes = (min_bytes * want_bytes_frac) / 100;
        let vector = vec_work_bytes(want_work, want_bytes);
        let scopes = vec![Scope::Node, tenant.clone()];
        let expires_at = now + ttl;

        let mut ledger = ScopedLedger::new(limits, 30);
        let reserved = ledger.reserve(res_id, vector.clone(), scopes.clone(), expires_at, now);
        prop_assert_eq!(reserved, Ok(vector.clone()));
        prop_assert!(ledger.is_open(&res_id));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want_work);
        prop_assert_eq!(ledger.held(&tenant, Dimension::Bytes), want_bytes);
        prop_assert_eq!(
            ledger.available(&Scope::Node, Dimension::Work),
            Some(node_work_cap - want_work)
        );
        prop_assert_eq!(
            ledger.available(&tenant, Dimension::Bytes),
            Some(tenant_bytes_cap - want_bytes)
        );

        // Identical retry is idempotent and does not double-count held amounts.
        let retry = ledger.reserve(res_id, vector.clone(), scopes.clone(), expires_at, now);
        prop_assert_eq!(retry, Ok(vector));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want_work);
        prop_assert_eq!(ledger.open_reservation_count(), 1);

        // Different expiry with same id is a BindingConflict and mutates nothing.
        let conflict = ledger.reserve(
            res_id,
            vec_work_bytes(want_work, want_bytes),
            scopes,
            expires_at + 1,
            now,
        );
        prop_assert_eq!(conflict, Err(BudgetError::BindingConflict));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want_work);
    }

    #[test]
    fn scoped_ledger_use_close_refund_and_tombstone_pruning(
        res_id in any::<ReservationId>(),
        reserved_work in 1u64..=500,
        used_frac in 0u64..=100,
        now in 0u64..=10_000,
        ttl in 1u64..=1_000,
        grace in 0u64..=500,
    ) {
        let used_work = (reserved_work * used_frac) / 100;
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), reserved_work + 100);

        let mut ledger = ScopedLedger::new(limits, grace);
        prop_assert_eq!(ledger.grace(), grace);
        let mut req_vec = Vector::new();
        req_vec.insert(Dimension::Work, reserved_work);
        let expires_at = now + ttl;
        prop_assert!(ledger
            .reserve(res_id, req_vec.clone(), vec![Scope::Node], expires_at, now)
            .is_ok());

        // Recording unreserved dimension fails without mutation.
        let mut bad_dim = Vector::new();
        bad_dim.insert(Dimension::Bytes, 1);
        prop_assert_eq!(
            ledger.record_use(&res_id, &bad_dim, now),
            Err(BudgetError::OutsideReservation(Dimension::Bytes))
        );

        // Recording over-reservation fails without mutation.
        let mut over = Vector::new();
        over.insert(Dimension::Work, reserved_work + 1);
        prop_assert_eq!(
            ledger.record_use(&res_id, &over, now),
            Err(BudgetError::OverReservation(Dimension::Work))
        );

        // Recording valid use shifts held -> spent.
        let mut delta = Vector::new();
        delta.insert(Dimension::Work, used_work);
        prop_assert_eq!(ledger.record_use(&res_id, &delta, now), Ok(()));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), reserved_work - used_work);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), used_work);

        // Closing refunds unused held amounts, keeps spent, and leaves a tombstone.
        let refund = ledger.close(&res_id);
        let mut expected_refund = Vector::new();
        expected_refund.insert(Dimension::Work, reserved_work - used_work);
        prop_assert_eq!(refund, Ok(expected_refund));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), used_work);
        prop_assert!(!ledger.is_open(&res_id));
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);

        // Closing again refunds nothing; re-reserving closed id fails with Closed.
        prop_assert_eq!(ledger.close(&res_id), Ok(Vector::new()));
        prop_assert_eq!(
            ledger.reserve(res_id, req_vec, vec![Scope::Node], expires_at, now),
            Err(BudgetError::Closed)
        );

        // Prune retains tombstone before expires_at + grace and drops at expires_at + grace.
        let drop_at = expires_at.saturating_add(grace);
        if drop_at > 0 {
            prop_assert_eq!(ledger.prune(drop_at - 1), 0);
            prop_assert_eq!(ledger.tombstone_count(), 1);
        }
        prop_assert_eq!(ledger.prune(drop_at), 1);
        prop_assert_eq!(ledger.reservation_count(), 0);
    }

    #[test]
    fn scoped_ledger_scope_validation_and_overcap_refusal_are_atomic(
        res_id in any::<ReservationId>(),
        cap in 0u64..=500,
        excess in 1u64..=100,
        now in 0u64..=1_000,
    ) {
        let tenant = Scope::Tenant("t1".to_owned());
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), cap);
        limits.insert((tenant.clone(), Dimension::Work), cap + excess);
        let mut ledger = ScopedLedger::new(limits, 10);

        let mut v = Vector::new();
        v.insert(Dimension::Work, cap);

        // Missing Scope::Node fails.
        prop_assert_eq!(
            ledger.reserve(res_id, v.clone(), vec![tenant.clone()], now + 10, now),
            Err(BudgetError::MissingNodeScope)
        );

        // Duplicate scope fails.
        prop_assert_eq!(
            ledger.reserve(
                res_id,
                v.clone(),
                vec![Scope::Node, Scope::Node],
                now + 10,
                now
            ),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );

        // Unconfigured dimension fails with NoLimit.
        let mut unconf = Vector::new();
        unconf.insert(Dimension::Bytes, 1);
        prop_assert_eq!(
            ledger.reserve(res_id, unconf, vec![Scope::Node], now + 10, now),
            Err(BudgetError::NoLimit(Scope::Node, Dimension::Bytes))
        );

        // Over-cap fails atomically without mutating any scope.
        let mut too_much = Vector::new();
        too_much.insert(Dimension::Work, cap + excess);
        prop_assert_eq!(
            ledger.reserve(res_id, too_much, vec![tenant.clone(), Scope::Node], now + 10, now),
            Err(BudgetError::OverCap(Scope::Node, Dimension::Work))
        );
        prop_assert_eq!(ledger.held(&tenant, Dimension::Work), 0);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.reservation_count(), 0);
    }

    #[test]
    fn child_allocator_depth_breadth_and_conservation_invariants(
        req_bytes in any::<[u8; 32]>(),
        parent_hops in 1u64..=8,
        parent_slots in 2u64..=20,
        parent_work in 10u64..=1_000,
        child_a_slots in 0u64..=5,
        child_a_work in 0u64..=500,
        local_work in 0u64..=500,
        deadline in 10u64..=10_000,
    ) {
        let mut gvec = Vector::new();
        gvec.insert(Dimension::Hops, parent_hops);
        gvec.insert(Dimension::PeerSlots, parent_slots);
        gvec.insert(Dimension::Work, parent_work);
        let grant = Grant {
            request_id: RequestId(req_bytes),
            vector: gvec,
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant.clone());
        let now = deadline - 1;
        prop_assert_eq!(alloc.remaining_hops(), parent_hops);
        prop_assert!(alloc.can_forward(now));

        // Asking for >= parent_hops is TooDeep.
        let mut too_deep = Vector::new();
        too_deep.insert(Dimension::Hops, parent_hops);
        prop_assert_eq!(
            alloc.allocate("peer-deep", too_deep, now),
            Err(AllocError::TooDeep)
        );

        // Allocate valid child A if within slot + work budget.
        let mut c_vec = Vector::new();
        c_vec.insert(Dimension::Hops, parent_hops - 1);
        c_vec.insert(Dimension::PeerSlots, child_a_slots);
        c_vec.insert(Dimension::Work, child_a_work);

        let fits = child_a_slots + 1 <= parent_slots && child_a_work <= parent_work;
        let res = alloc.allocate("peer-a", c_vec.clone(), now);
        if fits {
            prop_assert_eq!(
                res,
                Ok(Grant {
                    request_id: RequestId(req_bytes),
                    vector: c_vec.clone(),
                    deadline,
                })
            );
            // Retry for same child with identical vector is idempotent.
            prop_assert!(alloc.allocate("peer-a", c_vec.clone(), now).is_ok());
            // Retry with different vector is ChildConflict.
            let mut diff = c_vec;
            diff.insert(Dimension::Work, child_a_work.saturating_add(1));
            prop_assert_eq!(alloc.allocate("peer-a", diff, now), Err(AllocError::ChildConflict));

            // Conservation check on remaining().
            let rem = alloc.remaining();
            prop_assert_eq!(
                rem.get(&Dimension::PeerSlots).copied().unwrap_or(0),
                parent_slots - child_a_slots - 1
            );
            prop_assert_eq!(
                rem.get(&Dimension::Work).copied().unwrap_or(0),
                parent_work - child_a_work
            );

            // Local consumption obeys remaining work.
            let mut local_delta = Vector::new();
            local_delta.insert(Dimension::Work, local_work);
            let local_res = alloc.consume(&local_delta, now);
            if local_work <= parent_work - child_a_work {
                prop_assert_eq!(local_res, Ok(()));
                prop_assert_eq!(
                    alloc.remaining().get(&Dimension::Work).copied().unwrap_or(0),
                    parent_work - child_a_work - local_work
                );
            } else {
                prop_assert_eq!(local_res, Err(AllocError::Exhausted(Dimension::Work)));
            }
        } else {
            prop_assert!(matches!(res, Err(AllocError::Exhausted(_))));
            prop_assert!(alloc.children().is_empty());
        }
    }

    #[test]
    fn child_allocator_expiry_zero_hops_and_hops_consume_rejected(
        req_bytes in any::<[u8; 32]>(),
        deadline in 0u64..=10_000,
        past_delta in 0u64..=1_000,
    ) {
        let mut gvec = Vector::new();
        gvec.insert(Dimension::Hops, 0);
        gvec.insert(Dimension::PeerSlots, 4);
        gvec.insert(Dimension::Work, 100);
        let grant = Grant {
            request_id: RequestId(req_bytes),
            vector: gvec,
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);

        // Zero hops cannot forward even before deadline.
        if deadline > 0 {
            let before = deadline - 1;
            prop_assert!(!alloc.can_forward(before));
            prop_assert_eq!(
                alloc.allocate("child", Vector::new(), before),
                Err(AllocError::NoHopsLeft)
            );
            let mut hops_delta = Vector::new();
            hops_delta.insert(Dimension::Hops, 1);
            prop_assert_eq!(
                alloc.consume(&hops_delta, before),
                Err(AllocError::OutsideGrant(Dimension::Hops))
            );
        }

        // At or after deadline, both allocate and consume fail with Expired.
        let at_or_past = deadline.saturating_add(past_delta);
        prop_assert!(!alloc.can_forward(at_or_past));
        prop_assert_eq!(
            alloc.allocate("child", Vector::new(), at_or_past),
            Err(AllocError::Expired)
        );
        prop_assert_eq!(
            alloc.consume(&Vector::new(), at_or_past),
            Err(AllocError::Expired)
        );
    }
}
