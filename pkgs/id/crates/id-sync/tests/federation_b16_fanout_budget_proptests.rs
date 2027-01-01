#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_sync::federation::slices::b16_fanout_budget`.
//!
//! Verifies `ScopedLedger` reservation/use/close/expiry/prune conservation
//! invariants and `ChildAllocator` hop-decrement, breadth-slot, and grant
//! partitioning invariants.

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, ReservationId, Scope, ScopedLedger,
    Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn vec_for(hops: u64, slots: u64, work: u64, bytes: u64) -> Vector {
    BTreeMap::from([
        (Dimension::Hops, hops),
        (Dimension::PeerSlots, slots),
        (Dimension::Work, work),
        (Dimension::Bytes, bytes),
    ])
}

proptest! {
    #[test]
    fn scoped_ledger_reserve_use_close_and_conservation_invariants(
        id in any::<ReservationId>(),
        cap_work in 10_u64..=1_000,
        cap_bytes in 10_u64..=10_000,
        want_work in 1_u64..=10,
        want_bytes in 1_u64..=10,
        use_work_frac in 0_u64..=10,
        use_bytes_frac in 0_u64..=10,
        now in 100_u64..=10_000,
        ttl in 10_u64..=500,
        grace in 5_u64..=100,
    ) {
        let tenant = Scope::Tenant("t1".to_owned());
        let limits = BTreeMap::from([
            ((Scope::Node, Dimension::Work), cap_work),
            ((Scope::Node, Dimension::Bytes), cap_bytes),
            ((tenant.clone(), Dimension::Work), cap_work),
            ((tenant.clone(), Dimension::Bytes), cap_bytes),
        ]);
        let mut ledger = ScopedLedger::new(limits, grace);
        let expires_at = now + ttl;
        let vector = BTreeMap::from([
            (Dimension::Work, want_work),
            (Dimension::Bytes, want_bytes),
        ]);
        let scopes = vec![Scope::Node, tenant.clone()];

        // Initial reservation succeeds and holds requested amounts.
        let reserved = ledger
            .reserve(id, vector.clone(), scopes.clone(), expires_at, now)
            .unwrap();
        prop_assert_eq!(&reserved, &vector);
        prop_assert!(ledger.is_open(&id));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want_work);
        prop_assert_eq!(ledger.held(&tenant, Dimension::Bytes), want_bytes);

        // Idempotent retry returns the same vector without double-holding.
        let retry = ledger
            .reserve(id, vector.clone(), scopes.clone(), expires_at, now)
            .unwrap();
        prop_assert_eq!(&retry, &vector);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want_work);

        // Conflicting binding for the same id is refused.
        let mut alt = vector;
        alt.insert(Dimension::Work, want_work + 1);
        prop_assert_eq!(
            ledger.reserve(id, alt, scopes, expires_at, now),
            Err(BudgetError::BindingConflict)
        );

        // Recording use outside reserved dimensions or over reservation fails cleanly.
        let outside = BTreeMap::from([(Dimension::PeerSlots, 1)]);
        prop_assert_eq!(
            ledger.record_use(&id, &outside, now),
            Err(BudgetError::OutsideReservation(Dimension::PeerSlots))
        );
        let over = BTreeMap::from([(Dimension::Work, want_work + 1)]);
        prop_assert_eq!(
            ledger.record_use(&id, &over, now),
            Err(BudgetError::OverReservation(Dimension::Work))
        );

        // Valid partial use moves exact amounts from held -> spent across all scopes.
        let used_work = use_work_frac.min(want_work);
        let used_bytes = use_bytes_frac.min(want_bytes);
        let delta = BTreeMap::from([
            (Dimension::Work, used_work),
            (Dimension::Bytes, used_bytes),
        ]);
        ledger.record_use(&id, &delta, now).unwrap();
        for scope in [&Scope::Node, &tenant] {
            prop_assert_eq!(ledger.spent(scope, Dimension::Work), used_work);
            prop_assert_eq!(ledger.held(scope, Dimension::Work), want_work - used_work);
            prop_assert_eq!(ledger.spent(scope, Dimension::Bytes), used_bytes);
            prop_assert_eq!(ledger.held(scope, Dimension::Bytes), want_bytes - used_bytes);
        }

        // Closing refunds exact unused held amounts; spent stays charged.
        let refund = ledger.close(&id).unwrap();
        prop_assert_eq!(refund.get(&Dimension::Work).copied(), Some(want_work - used_work));
        prop_assert_eq!(refund.get(&Dimension::Bytes).copied(), Some(want_bytes - used_bytes));
        prop_assert!(!ledger.is_open(&id));
        for scope in [&Scope::Node, &tenant] {
            prop_assert_eq!(ledger.held(scope, Dimension::Work), 0);
            prop_assert_eq!(ledger.held(scope, Dimension::Bytes), 0);
            prop_assert_eq!(ledger.spent(scope, Dimension::Work), used_work);
            prop_assert_eq!(ledger.spent(scope, Dimension::Bytes), used_bytes);
        }

        // Second close refunds nothing; reuse after close returns Closed.
        prop_assert!(ledger.close(&id).unwrap().is_empty());
        prop_assert_eq!(ledger.record_use(&id, &delta, now), Err(BudgetError::Closed));

        // Tombstone is kept before expires_at + grace and pruned at expires_at + grace.
        prop_assert_eq!(ledger.prune(expires_at + grace - 1), 0);
        prop_assert_eq!(ledger.prune(expires_at + grace), 1);
        prop_assert_eq!(ledger.close(&id), Err(BudgetError::Unknown));
    }

    #[test]
    fn scoped_ledger_validation_errors_leave_state_unchanged(
        id in any::<ReservationId>(),
        cap in 1_u64..=100,
        over_extra in 1_u64..=50,
        now in 100_u64..=1_000,
    ) {
        let tenant = Scope::Tenant("t2".to_owned());
        let limits = BTreeMap::from([((Scope::Node, Dimension::Work), cap)]);
        let mut ledger = ScopedLedger::new(limits, 10);
        let ok_vec = BTreeMap::from([(Dimension::Work, cap)]);

        // Missing Scope::Node.
        prop_assert_eq!(
            ledger.reserve(id, ok_vec.clone(), vec![tenant.clone()], now + 10, now),
            Err(BudgetError::MissingNodeScope)
        );
        // Duplicate scope.
        prop_assert_eq!(
            ledger.reserve(id, ok_vec.clone(), vec![Scope::Node, Scope::Node], now + 10, now),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );
        // Expired.
        prop_assert_eq!(
            ledger.reserve(id, ok_vec.clone(), vec![Scope::Node], now, now),
            Err(BudgetError::Expired)
        );
        // Unconfigured scope/dimension.
        prop_assert_eq!(
            ledger.reserve(id, ok_vec, vec![Scope::Node, tenant.clone()], now + 10, now),
            Err(BudgetError::NoLimit(tenant, Dimension::Work))
        );
        // OverCap.
        let over_vec = BTreeMap::from([(Dimension::Work, cap + over_extra)]);
        prop_assert_eq!(
            ledger.reserve(id, over_vec, vec![Scope::Node], now + 10, now),
            Err(BudgetError::OverCap(Scope::Node, Dimension::Work))
        );

        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);
    }

    #[test]
    fn child_allocator_hop_decrement_and_budget_conservation(
        req_id in any::<[u8; 32]>(),
        grant_hops in 1_u64..=5,
        grant_slots in 4_u64..=20,
        grant_work in 20_u64..=200,
        grant_bytes in 20_u64..=200,
        child_work in 1_u64..=10,
        child_bytes in 1_u64..=10,
        local_work in 1_u64..=5,
        deadline in 500_u64..=5_000,
    ) {
        let now = deadline - 10;
        let grant = Grant {
            request_id: RequestId(req_id),
            vector: vec_for(grant_hops, grant_slots, grant_work, grant_bytes),
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);

        // Requesting >= grant_hops is TooDeep.
        prop_assert_eq!(
            alloc.allocate("too-deep", vec_for(grant_hops, 0, 1, 1), now),
            Err(AllocError::TooDeep)
        );
        // Allocating at or after deadline is Expired.
        prop_assert_eq!(
            alloc.allocate("late", vec_for(grant_hops - 1, 0, 1, 1), deadline),
            Err(AllocError::Expired)
        );

        // Valid allocation to child-1 (costs child_slots + 1 peer slot for the forward itself).
        let child_vec = vec_for(grant_hops - 1, 1, child_work, child_bytes);
        let child_grant = alloc.allocate("child-1", child_vec.clone(), now).unwrap();
        prop_assert_eq!(child_grant.request_id, RequestId(req_id));
        prop_assert_eq!(child_grant.deadline, deadline);
        prop_assert_eq!(&child_grant.vector, &child_vec);

        // Idempotent retry for same child succeeds without extra charge.
        let retry = alloc.allocate("child-1", child_vec.clone(), now).unwrap();
        prop_assert_eq!(retry, child_grant);

        // Different vector for same child fails with ChildConflict.
        let conflict_vec = vec_for(grant_hops - 1, 0, child_work, child_bytes);
        prop_assert_eq!(
            alloc.allocate("child-1", conflict_vec, now),
            Err(AllocError::ChildConflict)
        );

        // Consuming Hops locally is refused; consuming Work locally succeeds.
        prop_assert_eq!(
            alloc.consume(&BTreeMap::from([(Dimension::Hops, 1)]), now),
            Err(AllocError::OutsideGrant(Dimension::Hops))
        );
        alloc
            .consume(&BTreeMap::from([(Dimension::Work, local_work)]), now)
            .unwrap();

        // Exact conservation across all non-hop dimensions.
        let rem = alloc.remaining();
        prop_assert_eq!(rem.get(&Dimension::Hops), None);
        prop_assert_eq!(rem.get(&Dimension::PeerSlots).copied(), Some(grant_slots - 2));
        prop_assert_eq!(
            rem.get(&Dimension::Work).copied(),
            Some(grant_work - child_work - local_work)
        );
        prop_assert_eq!(
            rem.get(&Dimension::Bytes).copied(),
            Some(grant_bytes - child_bytes)
        );
        prop_assert_eq!(alloc.children().len(), 1);
    }
}

fn limits_for(
    scopes: &[Scope],
    work_cap: u64,
    bytes_cap: u64,
) -> BTreeMap<(Scope, Dimension), u64> {
    let mut m = BTreeMap::new();
    for scope in scopes {
        m.insert((scope.clone(), Dimension::Work), work_cap);
        m.insert((scope.clone(), Dimension::Bytes), bytes_cap);
    }
    m
}

fn vec_wb(work: u64, bytes: u64) -> Vector {
    let mut v = BTreeMap::new();
    v.insert(Dimension::Work, work);
    v.insert(Dimension::Bytes, bytes);
    v
}

fn make_limits(
    tenant: &str,
    peers: u64,
    work: u64,
    bytes: u64,
) -> BTreeMap<(Scope, Dimension), u64> {
    let mut limits = BTreeMap::new();
    for scope in [Scope::Node, Scope::Tenant(tenant.to_owned())] {
        limits.insert((scope.clone(), Dimension::PeerSlots), peers);
        limits.insert((scope.clone(), Dimension::Work), work);
        limits.insert((scope, Dimension::Bytes), bytes);
    }
    limits
}

fn make_vec(peers: u64, work: u64, bytes: u64) -> Vector {
    let mut v = Vector::new();
    v.insert(Dimension::PeerSlots, peers);
    v.insert(Dimension::Work, work);
    v.insert(Dimension::Bytes, bytes);
    v
}
