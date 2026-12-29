#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn make_vector(slots: u64, work: u64, bytes: u64) -> Vector {
    let mut v = Vector::new();
    v.insert(Dimension::PeerSlots, slots);
    v.insert(Dimension::Work, work);
    v.insert(Dimension::Bytes, bytes);
    v
}

proptest! {
    #[test]
    fn scoped_ledger_reserve_record_use_and_close_conserve_budget_invariants(
        id in any::<[u8; 32]>(),
        node_slots in 1_u64..=500,
        tenant_slots in 1_u64..=500,
        node_work in 1_u64..=5_000,
        tenant_work in 1_u64..=5_000,
        node_bytes in 1_u64..=100_000,
        tenant_bytes in 1_u64..=100_000,
        frac_slots in 0_u64..=100,
        frac_work in 0_u64..=100,
        frac_bytes in 0_u64..=100,
        use_pct in 0_u64..=100,
        now in 0_u64..=1_000_000,
        ttl in 1_u64..=10_000,
        grace in 0_u64..=1_000,
    ) {
        let tenant = Scope::Tenant("t1".to_owned());
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::PeerSlots), node_slots);
        limits.insert((tenant.clone(), Dimension::PeerSlots), tenant_slots);
        limits.insert((Scope::Node, Dimension::Work), node_work);
        limits.insert((tenant.clone(), Dimension::Work), tenant_work);
        limits.insert((Scope::Node, Dimension::Bytes), node_bytes);
        limits.insert((tenant.clone(), Dimension::Bytes), tenant_bytes);

        let want_slots = (node_slots.min(tenant_slots) * frac_slots) / 100;
        let want_work = (node_work.min(tenant_work) * frac_work) / 100;
        let want_bytes = (node_bytes.min(tenant_bytes) * frac_bytes) / 100;
        let want = make_vector(want_slots, want_work, want_bytes);
        let scopes = vec![Scope::Node, tenant.clone()];
        let expires_at = now.saturating_add(ttl);

        let mut ledger = ScopedLedger::new(limits, grace);
        prop_assert_eq!(ledger.grace(), grace);
        let reserved = ledger.reserve(id, want.clone(), scopes.clone(), expires_at, now).unwrap();
        prop_assert_eq!(&reserved, &want);
        prop_assert!(ledger.is_open(&id));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);

        for scope in &scopes {
            for (&dim, &w) in &want {
                let lim = ledger.limit(scope, dim).unwrap();
                prop_assert_eq!(ledger.held(scope, dim), w);
                prop_assert_eq!(ledger.spent(scope, dim), 0);
                prop_assert_eq!(ledger.available(scope, dim), Some(lim - w));
            }
        }

        let used_slots = (want_slots * use_pct) / 100;
        let used_work = (want_work * use_pct) / 100;
        let used_bytes = (want_bytes * use_pct) / 100;
        let delta = make_vector(used_slots, used_work, used_bytes);
        ledger.record_use(&id, &delta, now).unwrap();

        for scope in &scopes {
            for (&dim, &w) in &want {
                let u = delta[&dim];
                let lim = ledger.limit(scope, dim).unwrap();
                prop_assert_eq!(ledger.held(scope, dim), w - u);
                prop_assert_eq!(ledger.spent(scope, dim), u);
                prop_assert!(ledger.held(scope, dim) + ledger.spent(scope, dim) <= lim);
                prop_assert_eq!(ledger.available(scope, dim), Some(lim - w));
            }
        }

        let refund = ledger.close(&id).unwrap();
        prop_assert!(!ledger.is_open(&id));
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.reservation_count(), 1);

        for (&dim, &w) in &want {
            let u = delta[&dim];
            prop_assert_eq!(refund[&dim], w - u);
            for scope in &scopes {
                let lim = ledger.limit(scope, dim).unwrap();
                prop_assert_eq!(ledger.held(scope, dim), 0);
                prop_assert_eq!(ledger.spent(scope, dim), u);
                prop_assert_eq!(ledger.available(scope, dim), Some(lim - u));
            }
        }

        // Second close is a no-op refund.
        prop_assert!(ledger.close(&id).unwrap().is_empty());
    }

    #[test]
    fn scoped_ledger_retry_idempotency_conflict_and_tombstone_pruning(
        id in any::<[u8; 32]>(),
        want_slots in 1_u64..=100,
        now in 0_u64..=1_000_000,
        ttl in 1_u64..=5_000,
        grace in 1_u64..=5_000,
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::PeerSlots), 200);
        let mut ledger = ScopedLedger::new(limits, grace);

        let mut vec = Vector::new();
        vec.insert(Dimension::PeerSlots, want_slots);
        let expires_at = now.saturating_add(ttl);

        ledger.reserve(id, vec.clone(), vec![Scope::Node], expires_at, now).unwrap();
        // Exact retry succeeds without double-charging.
        let retry = ledger.reserve(id, vec.clone(), vec![Scope::Node], expires_at, now).unwrap();
        prop_assert_eq!(retry, vec.clone());
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), want_slots);

        // Conflicting vector or expiry is refused with BindingConflict.
        let mut alt_vec = Vector::new();
        alt_vec.insert(Dimension::PeerSlots, want_slots + 1);
        prop_assert_eq!(
            ledger.reserve(id, alt_vec, vec![Scope::Node], expires_at, now),
            Err(BudgetError::BindingConflict)
        );
        prop_assert_eq!(
            ledger.reserve(id, vec.clone(), vec![Scope::Node], expires_at + 1, now),
            Err(BudgetError::BindingConflict)
        );

        // Close and verify tombstone retention until expires_at + grace.
        ledger.close(&id).unwrap();
        prop_assert_eq!(
            ledger.reserve(id, vec.clone(), vec![Scope::Node], expires_at, now),
            Err(BudgetError::Closed)
        );
        let deadline_with_grace = expires_at.saturating_add(grace);
        prop_assert_eq!(ledger.prune(deadline_with_grace - 1), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.prune(deadline_with_grace), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
        prop_assert_eq!(ledger.reservation_count(), 0);
    }

    #[test]
    fn scoped_ledger_refusals_are_atomic_and_preserve_state(
        id in any::<[u8; 32]>(),
        cap in 1_u64..=200,
        over in 1_u64..=100,
        now in 0_u64..=1_000_000,
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::PeerSlots), cap);
        let mut ledger = ScopedLedger::new(limits, 10);

        let mut vec = Vector::new();
        vec.insert(Dimension::PeerSlots, cap);

        // Duplicate scope
        prop_assert_eq!(
            ledger.reserve(id, vec.clone(), vec![Scope::Node, Scope::Node], now + 10, now),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );
        // Missing node scope
        prop_assert_eq!(
            ledger.reserve(id, vec.clone(), vec![Scope::Tenant("t".to_owned())], now + 10, now),
            Err(BudgetError::MissingNodeScope)
        );
        // Unconfigured dimension
        let mut unconfigured = Vector::new();
        unconfigured.insert(Dimension::Bytes, 1);
        prop_assert_eq!(
            ledger.reserve(id, unconfigured, vec![Scope::Node], now + 10, now),
            Err(BudgetError::NoLimit(Scope::Node, Dimension::Bytes))
        );
        // Over cap
        let mut too_much = Vector::new();
        too_much.insert(Dimension::PeerSlots, cap.saturating_add(over));
        prop_assert_eq!(
            ledger.reserve(id, too_much, vec![Scope::Node], now + 10, now),
            Err(BudgetError::OverCap(Scope::Node, Dimension::PeerSlots))
        );
        // Expired
        prop_assert_eq!(
            ledger.reserve(id, vec, vec![Scope::Node], now, now),
            Err(BudgetError::Expired)
        );

        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::PeerSlots), 0);
        prop_assert_eq!(ledger.reservation_count(), 0);
    }

    #[test]
    fn scoped_ledger_record_use_rejects_outside_and_over_reservation_atomically(
        id in any::<[u8; 32]>(),
        reserved_work in 1_u64..=500,
        extra in 1_u64..=500,
        now in 0_u64..=1_000_000,
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), reserved_work);
        let mut ledger = ScopedLedger::new(limits, 10);

        let mut vec = Vector::new();
        vec.insert(Dimension::Work, reserved_work);
        let expires_at = now + 100;
        ledger.reserve(id, vec, vec![Scope::Node], expires_at, now).unwrap();

        // Outside reservation dimension
        let mut bad_dim = Vector::new();
        bad_dim.insert(Dimension::Bytes, 1);
        prop_assert_eq!(
            ledger.record_use(&id, &bad_dim, now),
            Err(BudgetError::OutsideReservation(Dimension::Bytes))
        );

        // Over reservation amount
        let mut too_much = Vector::new();
        too_much.insert(Dimension::Work, reserved_work.saturating_add(extra));
        prop_assert_eq!(
            ledger.record_use(&id, &too_much, now),
            Err(BudgetError::OverReservation(Dimension::Work))
        );

        // Expired at exact boundary
        let mut one = Vector::new();
        one.insert(Dimension::Work, 1);
        prop_assert_eq!(
            ledger.record_use(&id, &one, expires_at),
            Err(BudgetError::Expired)
        );

        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), reserved_work);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);
    }

    #[test]
    fn child_allocator_enforces_hop_decrement_slot_partition_and_retry_idempotency(
        req_bytes in any::<[u8; 32]>(),
        grant_hops in 1_u64..=16,
        grant_slots in 1_u64..=64,
        grant_work in 0_u64..=1_000,
        child_hops_off in 1_u64..=16,
        child_slots_raw in 0_u64..=64,
        child_work_raw in 0_u64..=1_000,
        deadline in 10_u64..=1_000_000,
    ) {
        let mut gvec = Vector::new();
        gvec.insert(Dimension::Hops, grant_hops);
        gvec.insert(Dimension::PeerSlots, grant_slots);
        gvec.insert(Dimension::Work, grant_work);
        let grant = Grant {
            request_id: RequestId(req_bytes),
            vector: gvec,
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant.clone());
        let now = deadline - 1;

        prop_assert_eq!(alloc.remaining_hops(), grant_hops);
        prop_assert!(alloc.can_forward(now));
        prop_assert!(!alloc.can_forward(deadline));

        // TooDeep refusal
        let mut too_deep = Vector::new();
        too_deep.insert(Dimension::Hops, grant_hops);
        prop_assert_eq!(alloc.allocate("peer-deep", too_deep, now), Err(AllocError::TooDeep));

        // Expired refusal
        let mut ok_vec = Vector::new();
        let child_hops = grant_hops.saturating_sub(child_hops_off.min(grant_hops));
        let child_slots = child_slots_raw % grant_slots;
        let child_work = if grant_work == 0 { 0 } else { child_work_raw % (grant_work + 1) };
        ok_vec.insert(Dimension::Hops, child_hops);
        ok_vec.insert(Dimension::PeerSlots, child_slots);
        ok_vec.insert(Dimension::Work, child_work);

        prop_assert_eq!(alloc.allocate("peer-a", ok_vec.clone(), deadline), Err(AllocError::Expired));

        // Valid allocation
        let child_grant = alloc.allocate("peer-a", ok_vec.clone(), now).unwrap();
        prop_assert_eq!(child_grant.request_id, grant.request_id);
        prop_assert_eq!(child_grant.deadline, grant.deadline);
        prop_assert_eq!(&child_grant.vector, &ok_vec);

        let rem = alloc.remaining();
        prop_assert_eq!(rem[&Dimension::PeerSlots], grant_slots - child_slots - 1);
        prop_assert_eq!(rem[&Dimension::Work], grant_work - child_work);
        prop_assert_eq!(alloc.can_forward(now), rem[&Dimension::PeerSlots] > 0);

        // Retry with identical vector is idempotent
        let retry = alloc.allocate("peer-a", ok_vec.clone(), now).unwrap();
        prop_assert_eq!(retry, child_grant);
        prop_assert_eq!(alloc.children().len(), 1);

        // Retry with different vector is ChildConflict
        let mut diff_vec = ok_vec;
        diff_vec.insert(Dimension::Work, child_work.wrapping_add(1));
        prop_assert_eq!(
            alloc.allocate("peer-a", diff_vec, now),
            Err(AllocError::ChildConflict)
        );
    }

    #[test]
    fn child_allocator_consume_rejects_hops_and_never_exceeds_grant(
        req_bytes in any::<[u8; 32]>(),
        grant_work in 1_u64..=1_000,
        use_work in 0_u64..=1_000,
        deadline in 10_u64..=1_000_000,
    ) {
        let mut gvec = Vector::new();
        gvec.insert(Dimension::Hops, 2);
        gvec.insert(Dimension::PeerSlots, 2);
        gvec.insert(Dimension::Work, grant_work);
        let grant = Grant {
            request_id: RequestId(req_bytes),
            vector: gvec,
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);
        let now = deadline - 1;

        let mut hop_use = Vector::new();
        hop_use.insert(Dimension::Hops, 1);
        prop_assert_eq!(
            alloc.consume(&hop_use, now),
            Err(AllocError::OutsideGrant(Dimension::Hops))
        );

        let capped = use_work % (grant_work + 1);
        let mut ok_use = Vector::new();
        ok_use.insert(Dimension::Work, capped);
        alloc.consume(&ok_use, now).unwrap();
        prop_assert_eq!(alloc.remaining()[&Dimension::Work], grant_work - capped);

        let mut over_use = Vector::new();
        over_use.insert(Dimension::Work, (grant_work - capped) + 1);
        prop_assert_eq!(
            alloc.consume(&over_use, now),
            Err(AllocError::Exhausted(Dimension::Work))
        );
        prop_assert_eq!(alloc.remaining()[&Dimension::Work], grant_work - capped);
    }
}
