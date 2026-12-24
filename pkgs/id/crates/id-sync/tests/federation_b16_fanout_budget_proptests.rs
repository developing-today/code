//! Property-based tests for federation slice B16 (`b16_fanout_budget`).
//!
//! Covers `ScopedLedger` reservation/idempotency/use/close/expiry/prune
//! conservation invariants and `ChildAllocator` grant splitting, strict
//! hop decrement, deadline enforcement, and child-conflict rejection.

#[path = "../src/federation/slices/b20_request_identity.rs"]
#[allow(dead_code)]
mod b20_request_identity;

#[path = "../src/federation/slices/b16_fanout_budget.rs"]
mod b16_fanout_budget;

use std::collections::BTreeMap;

use b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, ReservationId, Scope, ScopedLedger,
    Vector,
};
use proptest::prelude::*;

fn make_vec(peers: u64, work: u64, bytes: u64) -> Vector {
    let mut v = Vector::new();
    v.insert(Dimension::PeerSlots, peers);
    v.insert(Dimension::Work, work);
    v.insert(Dimension::Bytes, bytes);
    v
}

fn make_limits(tenant: &str, peers: u64, work: u64, bytes: u64) -> BTreeMap<(Scope, Dimension), u64> {
    let mut limits = BTreeMap::new();
    for scope in [Scope::Node, Scope::Tenant(tenant.to_owned())] {
        limits.insert((scope.clone(), Dimension::PeerSlots), peers);
        limits.insert((scope.clone(), Dimension::Work), work);
        limits.insert((scope, Dimension::Bytes), bytes);
    }
    limits
}

proptest! {
    #[test]
    fn scoped_ledger_reserve_use_close_conserves_budget(
        id in any::<ReservationId>(),
        cap_peers in 1u64..=200u64,
        cap_work in 1u64..=200u64,
        cap_bytes in 1u64..=2_000u64,
        want_peers_frac in 0u64..=100u64,
        want_work_frac in 0u64..=100u64,
        want_bytes_frac in 0u64..=100u64,
        use_peers_frac in 0u64..=100u64,
        use_work_frac in 0u64..=100u64,
        use_bytes_frac in 0u64..=100u64,
        now in 0u64..10_000u64,
        ttl in 1u64..5_000u64,
    ) {
        let want_peers = (cap_peers.saturating_mul(want_peers_frac)) / 100;
        let want_work = (cap_work.saturating_mul(want_work_frac)) / 100;
        let want_bytes = (cap_bytes.saturating_mul(want_bytes_frac)) / 100;

        let use_peers = (want_peers.saturating_mul(use_peers_frac)) / 100;
        let use_work = (want_work.saturating_mul(use_work_frac)) / 100;
        let use_bytes = (want_bytes.saturating_mul(use_bytes_frac)) / 100;

        let tenant = Scope::Tenant(String::from("t1"));
        let scopes = vec![Scope::Node, tenant.clone()];
        let mut ledger = ScopedLedger::new(make_limits("t1", cap_peers, cap_work, cap_bytes), 60);
        let reserved = make_vec(want_peers, want_work, want_bytes);
        let expires_at = now.saturating_add(ttl);

        // Initial reserve succeeds and holds exact amounts.
        prop_assert_eq!(
            ledger.reserve(id, reserved.clone(), scopes.clone(), expires_at, now),
            Ok(reserved.clone())
        );
        prop_assert!(ledger.is_open(&id));
        for scope in [&Scope::Node, &tenant] {
            prop_assert_eq!(ledger.held(scope, Dimension::PeerSlots), want_peers);
            prop_assert_eq!(ledger.held(scope, Dimension::Work), want_work);
            prop_assert_eq!(ledger.held(scope, Dimension::Bytes), want_bytes);
            prop_assert_eq!(ledger.spent(scope, Dimension::PeerSlots), 0);
        }

        // Identical retry is idempotent (no double-hold).
        prop_assert_eq!(
            ledger.reserve(id, reserved.clone(), scopes.clone(), expires_at, now),
            Ok(reserved)
        );
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), want_peers);

        // Conflicting binding is refused without changing held/spent.
        let conflict = make_vec(want_peers.saturating_add(1), want_work, want_bytes);
        prop_assert_eq!(
            ledger.reserve(id, conflict, scopes, expires_at, now),
            Err(BudgetError::BindingConflict)
        );

        // Recording use moves exact amounts from held to spent.
        let delta = make_vec(use_peers, use_work, use_bytes);
        prop_assert_eq!(ledger.record_use(&id, &delta, now), Ok(()));
        for scope in [&Scope::Node, &tenant] {
            prop_assert_eq!(
                ledger.held(scope, Dimension::PeerSlots),
                want_peers.saturating_sub(use_peers)
            );
            prop_assert_eq!(ledger.spent(scope, Dimension::PeerSlots), use_peers);
            prop_assert_eq!(
                ledger.held(scope, Dimension::Work),
                want_work.saturating_sub(use_work)
            );
            prop_assert_eq!(ledger.spent(scope, Dimension::Work), use_work);
            prop_assert_eq!(
                ledger.held(scope, Dimension::Bytes),
                want_bytes.saturating_sub(use_bytes)
            );
            prop_assert_eq!(ledger.spent(scope, Dimension::Bytes), use_bytes);
        }

        // Closing refunds unused held amounts and leaves spent intact.
        let expected_refund = make_vec(
            want_peers.saturating_sub(use_peers),
            want_work.saturating_sub(use_work),
            want_bytes.saturating_sub(use_bytes),
        );
        prop_assert_eq!(ledger.close(&id), Ok(expected_refund));
        prop_assert!(!ledger.is_open(&id));
        prop_assert_eq!(ledger.close(&id), Ok(Vector::new()));

        for scope in [&Scope::Node, &tenant] {
            prop_assert_eq!(ledger.held(scope, Dimension::PeerSlots), 0);
            prop_assert_eq!(ledger.held(scope, Dimension::Work), 0);
            prop_assert_eq!(ledger.held(scope, Dimension::Bytes), 0);
            prop_assert_eq!(ledger.spent(scope, Dimension::PeerSlots), use_peers);
            prop_assert_eq!(ledger.spent(scope, Dimension::Work), use_work);
            prop_assert_eq!(ledger.spent(scope, Dimension::Bytes), use_bytes);
        }
    }

    #[test]
    fn scoped_ledger_refusals_leave_state_unchanged(
        id in any::<ReservationId>(),
        cap in 1u64..=100u64,
        now in 10u64..1_000u64,
    ) {
        let tenant = Scope::Tenant(String::from("t1"));
        let mut ledger = ScopedLedger::new(make_limits("t1", cap, cap, cap), 30);
        let ok_vec = make_vec(1, 1, 1);

        // Missing Node scope.
        prop_assert_eq!(
            ledger.reserve(id, ok_vec.clone(), vec![tenant.clone()], now.saturating_add(10), now),
            Err(BudgetError::MissingNodeScope)
        );
        // Duplicate scope.
        prop_assert_eq!(
            ledger.reserve(
                id,
                ok_vec.clone(),
                vec![Scope::Node, Scope::Node],
                now.saturating_add(10),
                now
            ),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );
        // Expired at creation (`now >= expires_at`).
        prop_assert_eq!(
            ledger.reserve(id, ok_vec.clone(), vec![Scope::Node], now, now),
            Err(BudgetError::Expired)
        );
        // Over cap.
        let over = make_vec(cap.saturating_add(1), 0, 0);
        prop_assert_eq!(
            ledger.reserve(id, over, vec![Scope::Node, tenant], now.saturating_add(10), now),
            Err(BudgetError::OverCap(Scope::Node, Dimension::PeerSlots))
        );

        prop_assert!(!ledger.is_open(&id));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::PeerSlots), 0);
    }

    #[test]
    fn scoped_ledger_close_expired_and_prune_respect_grace(
        id in any::<ReservationId>(),
        expires_at in 100u64..10_000u64,
        grace in 1u64..1_000u64,
    ) {
        let mut ledger = ScopedLedger::new(make_limits("t1", 50, 50, 50), grace);
        let vec = make_vec(10, 5, 20);
        prop_assert!(
            ledger
                .reserve(id, vec, vec![Scope::Node], expires_at, expires_at.saturating_sub(1))
                .is_ok()
        );

        // Open reservations are never pruned.
        prop_assert_eq!(ledger.prune(expires_at.saturating_add(grace).saturating_add(100)), 0);

        // Expiry closes the reservation and refunds held amounts.
        let closed = ledger.close_expired(expires_at);
        prop_assert_eq!(closed, vec![id]);
        prop_assert!(!ledger.is_open(&id));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 0);

        // Before `expires_at + grace`, tombstone stays.
        let before_prune = expires_at.saturating_add(grace).saturating_sub(1);
        prop_assert_eq!(ledger.prune(before_prune), 0);
        // At `expires_at + grace`, tombstone is dropped.
        prop_assert_eq!(ledger.prune(expires_at.saturating_add(grace)), 1);
    }

    #[test]
    fn child_allocator_enforces_hops_deadline_and_conservation(
        hops in 0u64..=6u64,
        peers in 2u64..=100u64,
        work in 2u64..=100u64,
        deadline in 100u64..10_000u64,
        req_id in any::<[u8; 32]>(),
    ) {
        let mut grant_vec = Vector::new();
        grant_vec.insert(Dimension::Hops, hops);
        grant_vec.insert(Dimension::PeerSlots, peers);
        grant_vec.insert(Dimension::Work, work);

        let mut alloc = ChildAllocator::new(Grant {
            request_id: b20_request_identity::RequestId(req_id),
            vector: grant_vec,
            deadline,
        });

        let now = deadline.saturating_sub(1);

        // Past deadline always fails with Expired.
        let mut tiny = Vector::new();
        tiny.insert(Dimension::PeerSlots, 1);
        prop_assert_eq!(alloc.consume(&tiny, deadline), Err(AllocError::Expired));

        // Outside grant dimension fails with OutsideGrant.
        let mut outside = Vector::new();
        outside.insert(Dimension::Bytes, 1);
        prop_assert_eq!(
            alloc.consume(&outside, now),
            Err(AllocError::OutsideGrant(Dimension::Bytes))
        );

        let mut child_vec = Vector::new();
        child_vec.insert(Dimension::Hops, hops.saturating_sub(1));
        child_vec.insert(Dimension::PeerSlots, peers / 2);
        child_vec.insert(Dimension::Work, work / 2);

        if hops == 0 {
            prop_assert_eq!(
                alloc.allocate("child-a", child_vec, now),
                Err(AllocError::NoHopsLeft)
            );
        } else {
            // Requesting >= parent hops fails with TooDeep.
            let mut too_deep = child_vec.clone();
            too_deep.insert(Dimension::Hops, hops);
            prop_assert_eq!(
                alloc.allocate("child-a", too_deep, now),
                Err(AllocError::TooDeep)
            );

            // Valid child allocation succeeds and preserves deadline + request_id.
            let granted = alloc.allocate("child-a", child_vec.clone(), now);
            prop_assert!(granted.is_ok());
            if let Ok(g) = granted {
                prop_assert_eq!(g.request_id, b20_request_identity::RequestId(req_id));
                prop_assert_eq!(g.deadline, deadline);
                prop_assert_eq!(g.vector, child_vec.clone());
            }

            // Identical retry is idempotent; different vector conflicts.
            prop_assert!(alloc.allocate("child-a", child_vec.clone(), now).is_ok());
            let mut conflict = child_vec;
            conflict.insert(Dimension::PeerSlots, (peers / 2).saturating_add(1));
            prop_assert_eq!(
                alloc.allocate("child-a", conflict, now),
                Err(AllocError::ChildConflict)
            );

            // Remaining reflects exact subtraction on non-hop dimensions.
            let rem = alloc.remaining();
            prop_assert_eq!(rem.get(&Dimension::Hops).copied(), Some(hops));
            prop_assert_eq!(
                rem.get(&Dimension::PeerSlots).copied(),
                Some(peers.saturating_sub(peers / 2))
            );
            prop_assert_eq!(
                rem.get(&Dimension::Work).copied(),
                Some(work.saturating_sub(work / 2))
            );
        }
    }
}
