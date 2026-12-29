//! Property-based audit tests for `id_sync::federation::slices::b16_fanout_budget`
//! (Refs #10263, #4406, #25105).
//!
//! Producer-authored static audit suite covering:
//! - `ScopedLedger` cap conservation (`held + spent <= limit`), monotonic `spent`,
//!   exact close refund accounting, and idempotent double-close.
//! - Atomic refusal of missing `Scope::Node` and duplicate scopes.
//! - Idempotent retry vs. `BindingConflict` on reservation ID reuse.
//! - Expiry auto-reclaim on over-cap reserve and tombstone grace-window pruning.
//! - `record_use` rejection of unreserved dimensions and overflow/over-reservation deltas.
//! - `ChildAllocator` strict hop decrement, breadth peer-slot partitioning (`+1` per forward),
//!   deadline immutability, idempotent child retries, and `consume`/`can_forward` bounds.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, ReservationId, Scope, ScopedLedger,
    Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn make_vec(hops: u64, slots: u64, work: u64, bytes: u64) -> Vector {
    let mut v = Vector::new();
    v.insert(Dimension::Hops, hops);
    v.insert(Dimension::PeerSlots, slots);
    v.insert(Dimension::Work, work);
    v.insert(Dimension::Bytes, bytes);
    v
}

fn make_limits(scopes: &[Scope], cap: u64) -> BTreeMap<(Scope, Dimension), u64> {
    let mut limits = BTreeMap::new();
    for s in scopes {
        for dim in [
            Dimension::Hops,
            Dimension::PeerSlots,
            Dimension::Work,
            Dimension::Bytes,
        ] {
            limits.insert((s.clone(), dim), cap);
        }
    }
    limits
}

proptest! {
    #[test]
    fn prop_ledger_cap_conservation_and_refund_exactness(
        cap in 10u64..=10_000,
        want_work in 1u64..=10_000,
        want_bytes in 1u64..=10_000,
        use_frac_work in 0u64..=100,
        use_frac_bytes in 0u64..=100,
        id_byte in any::<u8>(),
        req_byte in any::<u8>(),
    ) {
        let want_work = want_work.min(cap);
        let want_bytes = want_bytes.min(cap);
        let used_work = want_work.saturating_mul(use_frac_work) / 100;
        let used_bytes = want_bytes.saturating_mul(use_frac_bytes) / 100;

        let q_scope = Scope::Query(RequestId([req_byte; 32]));
        let scopes = vec![q_scope.clone(), Scope::Node];
        let mut ledger = ScopedLedger::new(make_limits(&scopes, cap), 60);
        let id: ReservationId = [id_byte; 32];

        let mut vec = Vector::new();
        vec.insert(Dimension::Work, want_work);
        vec.insert(Dimension::Bytes, want_bytes);

        let granted = ledger.reserve(id, vec.clone(), scopes.clone(), 100, 10).unwrap();
        prop_assert_eq!(granted, vec);
        prop_assert!(ledger.is_open(&id));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);

        for s in &scopes {
            prop_assert_eq!(ledger.held(s, Dimension::Work), want_work);
            prop_assert_eq!(ledger.spent(s, Dimension::Work), 0);
            prop_assert_eq!(ledger.available(s, Dimension::Work), Some(cap - want_work));
        }

        let mut delta = Vector::new();
        delta.insert(Dimension::Work, used_work);
        delta.insert(Dimension::Bytes, used_bytes);
        ledger.record_use(&id, &delta, 20).unwrap();

        for s in &scopes {
            prop_assert_eq!(ledger.held(s, Dimension::Work), want_work - used_work);
            prop_assert_eq!(ledger.spent(s, Dimension::Work), used_work);
            prop_assert!(ledger.held(s, Dimension::Work) + ledger.spent(s, Dimension::Work) <= cap);
            prop_assert_eq!(ledger.held(s, Dimension::Bytes), want_bytes - used_bytes);
            prop_assert_eq!(ledger.spent(s, Dimension::Bytes), used_bytes);
            prop_assert_eq!(ledger.available(s, Dimension::Bytes), Some(cap - want_bytes));
        }

        let refund = ledger.close(&id).unwrap();
        prop_assert_eq!(refund.get(&Dimension::Work).copied(), Some(want_work - used_work));
        prop_assert_eq!(refund.get(&Dimension::Bytes).copied(), Some(want_bytes - used_bytes));
        prop_assert!(!ledger.is_open(&id));
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.reservation_count(), 1);

        for s in &scopes {
            prop_assert_eq!(ledger.held(s, Dimension::Work), 0);
            prop_assert_eq!(ledger.spent(s, Dimension::Work), used_work);
            prop_assert_eq!(ledger.available(s, Dimension::Work), Some(cap - used_work));
        }

        // Idempotent second close refunds nothing and preserves spent.
        let second_refund = ledger.close(&id).unwrap();
        prop_assert!(second_refund.is_empty());
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), used_work);
    }

    #[test]
    fn prop_ledger_idempotent_retry_and_binding_conflict(
        want in 1u64..=500,
        alt_delta in 1u64..=500,
        expires_at in 50u64..=1000,
        id_byte in any::<u8>(),
    ) {
        let cap = 2000;
        let scopes = vec![Scope::Tenant("t1".to_owned()), Scope::Node];
        let mut ledger = ScopedLedger::new(make_limits(&scopes, cap), 30);
        let id: ReservationId = [id_byte; 32];

        let mut vec = Vector::new();
        vec.insert(Dimension::Work, want);

        ledger.reserve(id, vec.clone(), scopes.clone(), expires_at, 10).unwrap();

        // Identical retry succeeds without double-charging held.
        let retry = ledger.reserve(id, vec.clone(), scopes.clone(), expires_at, 15).unwrap();
        prop_assert_eq!(retry, vec);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want);

        // Mutated vector -> BindingConflict.
        let mut bad_vec = Vector::new();
        bad_vec.insert(Dimension::Work, want + alt_delta);
        prop_assert_eq!(
            ledger.reserve(id, bad_vec, scopes.clone(), expires_at, 15),
            Err(BudgetError::BindingConflict)
        );

        // Mutated expiry -> BindingConflict.
        let mut same_vec = Vector::new();
        same_vec.insert(Dimension::Work, want);
        prop_assert_eq!(
            ledger.reserve(id, same_vec.clone(), scopes.clone(), expires_at + 1, 15),
            Err(BudgetError::BindingConflict)
        );

        // Held remains unchanged after conflicts.
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want);
    }

    #[test]
    fn prop_ledger_missing_node_and_duplicate_scope_refused_atomically(
        want in 1u64..=100,
        id_byte in any::<u8>(),
    ) {
        let tenant = Scope::Tenant("alpha".to_owned());
        let mut ledger = ScopedLedger::new(make_limits(&[tenant.clone(), Scope::Node], 1000), 10);
        let id: ReservationId = [id_byte; 32];
        let mut vec = Vector::new();
        vec.insert(Dimension::Bytes, want);

        prop_assert_eq!(
            ledger.reserve(id, vec.clone(), vec![tenant.clone()], 100, 1),
            Err(BudgetError::MissingNodeScope)
        );
        prop_assert_eq!(ledger.reservation_count(), 0);
        prop_assert_eq!(ledger.held(&tenant, Dimension::Bytes), 0);

        prop_assert_eq!(
            ledger.reserve(id, vec, vec![tenant.clone(), Scope::Node, tenant.clone()], 100, 1),
            Err(BudgetError::DuplicateScope(tenant))
        );
        prop_assert_eq!(ledger.reservation_count(), 0);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Bytes), 0);
    }

    #[test]
    fn prop_ledger_expiry_auto_reclaim_and_tombstone_grace_prune(
        cap in 10u64..=1000,
        expires_at in 20u64..=500,
        grace in 1u64..=200,
    ) {
        let scopes = vec![Scope::Node];
        let mut ledger = ScopedLedger::new(make_limits(&scopes, cap), grace);
        prop_assert_eq!(ledger.grace(), grace);

        let id1: ReservationId = [1u8; 32];
        let id2: ReservationId = [2u8; 32];
        let mut full = Vector::new();
        full.insert(Dimension::Work, cap);

        ledger.reserve(id1, full.clone(), scopes.clone(), expires_at, 1).unwrap();

        // Before expiry, id2 fails with OverCap.
        prop_assert_eq!(
            ledger.reserve(id2, full.clone(), scopes.clone(), expires_at + 100, expires_at - 1),
            Err(BudgetError::OverCap(Scope::Node, Dimension::Work))
        );

        // At expiry, reserve(id2) auto-closes expired id1 and succeeds.
        ledger
            .reserve(id2, full, scopes, expires_at + 100, expires_at)
            .unwrap();
        prop_assert!(!ledger.is_open(&id1));
        prop_assert!(ledger.is_open(&id2));
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.open_reservation_count(), 1);

        // Within grace window, prune drops nothing.
        prop_assert_eq!(ledger.prune(expires_at + grace - 1), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);

        // At expires_at + grace, prune drops only the closed tombstone, never open id2.
        prop_assert_eq!(ledger.prune(expires_at + grace), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
        prop_assert!(ledger.is_open(&id2));
    }

    #[test]
    fn prop_ledger_over_reservation_and_outside_dimension_rejected(
        reserved in 1u64..=500,
        extra in 1u64..=500,
    ) {
        let scopes = vec![Scope::Node];
        let mut ledger = ScopedLedger::new(make_limits(&scopes, 2000), 10);
        let id: ReservationId = [7u8; 32];
        let mut vec = Vector::new();
        vec.insert(Dimension::Work, reserved);

        ledger.reserve(id, vec, scopes, 100, 1).unwrap();

        let mut outside = Vector::new();
        outside.insert(Dimension::Bytes, 1);
        prop_assert_eq!(
            ledger.record_use(&id, &outside, 5),
            Err(BudgetError::OutsideReservation(Dimension::Bytes))
        );

        let mut over = Vector::new();
        over.insert(Dimension::Work, reserved + extra);
        prop_assert_eq!(
            ledger.record_use(&id, &over, 5),
            Err(BudgetError::OverReservation(Dimension::Work))
        );

        let mut overflow = Vector::new();
        overflow.insert(Dimension::Work, u64::MAX);
        prop_assert_eq!(
            ledger.record_use(&id, &overflow, 5),
            Err(BudgetError::OverReservation(Dimension::Work))
        );

        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), reserved);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);
    }

    #[test]
    fn prop_child_allocator_hop_strictly_decreasing_and_breadth_partition(
        parent_hops in 1u64..=10,
        parent_slots in 2u64..=200,
        parent_work in 10u64..=5000,
        parent_bytes in 10u64..=5000,
        child_slots in 0u64..=100,
        child_work in 0u64..=2500,
        child_bytes in 0u64..=2500,
        deadline in 50u64..=1000,
        req_byte in any::<u8>(),
    ) {
        let child_slots = child_slots.min(parent_slots - 1);
        let child_work = child_work.min(parent_work);
        let child_bytes = child_bytes.min(parent_bytes);

        let grant = Grant {
            request_id: RequestId([req_byte; 32]),
            vector: make_vec(parent_hops, parent_slots, parent_work, parent_bytes),
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant.clone());
        prop_assert_eq!(alloc.grant(), &grant);
        prop_assert_eq!(alloc.remaining_hops(), parent_hops);
        prop_assert!(alloc.can_forward(deadline - 1));

        // Child requesting >= parent_hops is refused with TooDeep.
        let too_deep = make_vec(parent_hops, 0, 0, 0);
        prop_assert_eq!(
            alloc.allocate("peer-a", too_deep, deadline - 1),
            Err(AllocError::TooDeep)
        );
        prop_assert!(alloc.children().is_empty());

        // Valid allocation deducts child_slots + 1 for the forward itself.
        let child_vec = make_vec(parent_hops - 1, child_slots, child_work, child_bytes);
        let child_grant = alloc
            .allocate("peer-a", child_vec.clone(), deadline - 1)
            .unwrap();
        prop_assert_eq!(child_grant.request_id, grant.request_id);
        prop_assert_eq!(child_grant.deadline, deadline);
        prop_assert_eq!(&child_grant.vector, &child_vec);

        let rem = alloc.remaining();
        prop_assert!(!rem.contains_key(&Dimension::Hops));
        prop_assert_eq!(
            rem.get(&Dimension::PeerSlots).copied(),
            Some(parent_slots - child_slots - 1)
        );
        prop_assert_eq!(rem.get(&Dimension::Work).copied(), Some(parent_work - child_work));
        prop_assert_eq!(rem.get(&Dimension::Bytes).copied(), Some(parent_bytes - child_bytes));

        // Exact retry is idempotent.
        let retry = alloc
            .allocate("peer-a", child_vec, deadline - 1)
            .unwrap();
        prop_assert_eq!(&retry, &child_grant);
        prop_assert_eq!(alloc.children().len(), 1);

        // Conflicting retry fails with ChildConflict.
        let conflict_vec = make_vec(parent_hops - 1, child_slots, child_work.saturating_add(1), child_bytes);
        if conflict_vec != child_grant.vector {
            prop_assert_eq!(
                alloc.allocate("peer-a", conflict_vec, deadline - 1),
                Err(AllocError::ChildConflict)
            );
        }
    }

    #[test]
    fn prop_child_allocator_consume_rejects_hops_and_respects_deadline(
        parent_hops in 0u64..=5,
        parent_slots in 0u64..=10,
        parent_work in 1u64..=500,
        local_work in 1u64..=500,
        deadline in 10u64..=500,
    ) {
        let local_work = local_work.min(parent_work);
        let grant = Grant {
            request_id: RequestId([9u8; 32]),
            vector: make_vec(parent_hops, parent_slots, parent_work, 100),
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);

        // can_forward matches (now < deadline && hops > 0 && remaining PeerSlots > 0).
        prop_assert_eq!(
            alloc.can_forward(deadline - 1),
            parent_hops > 0 && parent_slots > 0
        );
        prop_assert!(!alloc.can_forward(deadline));

        // Consuming Hops is always OutsideGrant.
        let mut hops_delta = Vector::new();
        hops_delta.insert(Dimension::Hops, 1);
        prop_assert_eq!(
            alloc.consume(&hops_delta, deadline - 1),
            Err(AllocError::OutsideGrant(Dimension::Hops))
        );

        // Consuming at or after deadline is Expired.
        let mut work_delta = Vector::new();
        work_delta.insert(Dimension::Work, local_work);
        prop_assert_eq!(alloc.consume(&work_delta, deadline), Err(AllocError::Expired));

        // Valid local consume reduces remaining work exactly.
        alloc.consume(&work_delta, deadline - 1).unwrap();
        prop_assert_eq!(
            alloc.remaining().get(&Dimension::Work).copied(),
            Some(parent_work - local_work)
        );
    }
}
