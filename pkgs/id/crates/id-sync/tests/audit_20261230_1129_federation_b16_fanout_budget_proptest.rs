//! Property-based tests for `id_sync::federation::slices::b16_fanout_budget`.
//!
//! Covers `ScopedLedger` atomic multi-scope reservation, conservation across
//! `record_use`/`close`/`close_expired`/`prune`, error boundaries, and
//! `ChildAllocator` hop decrement, peer-slot forwarding overhead, and budget
//! conservation.

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, ReservationId, Scope, ScopedLedger,
    Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn res_id(tag: u8) -> ReservationId {
    [tag; 32]
}

fn vec_three(slots: u64, work: u64, bytes: u64) -> Vector {
    let mut v = Vector::new();
    v.insert(Dimension::PeerSlots, slots);
    v.insert(Dimension::Work, work);
    v.insert(Dimension::Bytes, bytes);
    v
}

proptest! {
    #[test]
    fn scoped_ledger_reserve_record_use_and_close_preserve_conservation(
        tenant in "[a-z0-9]{1,8}",
        cap_slots in 10u64..=1_000u64,
        cap_work in 10u64..=1_000u64,
        cap_bytes in 10u64..=10_000u64,
        res_slots in 1u64..=10u64,
        res_work in 1u64..=10u64,
        res_bytes in 1u64..=10u64,
        use_slots_frac in 0u64..=10u64,
        use_work_frac in 0u64..=10u64,
        use_bytes_frac in 0u64..=10u64,
        now in 0u64..=100_000u64,
        ttl in 1u64..=10_000u64,
        grace in 1u64..=5_000u64,
    ) {
        let tenant_scope = Scope::Tenant(tenant);
        let mut limits = BTreeMap::new();
        for scope in [&tenant_scope, &Scope::Node] {
            limits.insert((scope.clone(), Dimension::PeerSlots), cap_slots);
            limits.insert((scope.clone(), Dimension::Work), cap_work);
            limits.insert((scope.clone(), Dimension::Bytes), cap_bytes);
        }

        let mut ledger = ScopedLedger::new(limits, grace);
        prop_assert_eq!(ledger.grace(), grace);

        let id = res_id(1);
        let want = vec_three(res_slots, res_work, res_bytes);
        let scopes = vec![tenant_scope.clone(), Scope::Node];
        let expires_at = now + ttl;

        // Initial reservation succeeds and holds exact amounts in every scope.
        prop_assert_eq!(
            ledger.reserve(id, want.clone(), scopes.clone(), expires_at, now),
            Ok(want.clone())
        );
        prop_assert!(ledger.is_open(&id));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
        prop_assert_eq!(ledger.reservation_count(), 1);

        // Idempotent retry returns the same vector without double-holding.
        prop_assert_eq!(
            ledger.reserve(id, want.clone(), scopes.clone(), expires_at, now),
            Ok(want.clone())
        );
        for scope in [&tenant_scope, &Scope::Node] {
            prop_assert_eq!(ledger.held(scope, Dimension::PeerSlots), res_slots);
            prop_assert_eq!(ledger.held(scope, Dimension::Work), res_work);
            prop_assert_eq!(ledger.held(scope, Dimension::Bytes), res_bytes);
        }

        // Conflicting binding under the same reservation id is rejected.
        let conflict_vec = vec_three(res_slots + 1, res_work, res_bytes);
        prop_assert_eq!(
            ledger.reserve(id, conflict_vec, scopes, expires_at, now),
            Err(BudgetError::BindingConflict)
        );

        // Over-reservation and outside-reservation use are refused atomically.
        let mut over = Vector::new();
        over.insert(Dimension::Work, res_work + 1);
        prop_assert_eq!(
            ledger.record_use(&id, &over, now),
            Err(BudgetError::OverReservation(Dimension::Work))
        );
        let mut outside = Vector::new();
        outside.insert(Dimension::Hops, 1);
        prop_assert_eq!(
            ledger.record_use(&id, &outside, now),
            Err(BudgetError::OutsideReservation(Dimension::Hops))
        );

        // Valid partial/full use shifts exact amounts from held to spent.
        let used_slots = use_slots_frac.min(res_slots);
        let used_work = use_work_frac.min(res_work);
        let used_bytes = use_bytes_frac.min(res_bytes);
        let delta = vec_three(used_slots, used_work, used_bytes);
        prop_assert_eq!(ledger.record_use(&id, &delta, now), Ok(()));

        for scope in [&tenant_scope, &Scope::Node] {
            prop_assert_eq!(ledger.held(scope, Dimension::PeerSlots), res_slots - used_slots);
            prop_assert_eq!(ledger.spent(scope, Dimension::PeerSlots), used_slots);
            prop_assert_eq!(ledger.held(scope, Dimension::Work), res_work - used_work);
            prop_assert_eq!(ledger.spent(scope, Dimension::Work), used_work);
            prop_assert_eq!(ledger.held(scope, Dimension::Bytes), res_bytes - used_bytes);
            prop_assert_eq!(ledger.spent(scope, Dimension::Bytes), used_bytes);
        }

        // Closing refunds unused held amounts; second close refunds nothing.
        let expected_refund = vec_three(
            res_slots - used_slots,
            res_work - used_work,
            res_bytes - used_bytes,
        );
        prop_assert_eq!(ledger.close(&id), Ok(expected_refund));
        prop_assert!(!ledger.is_open(&id));
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.close(&id), Ok(Vector::new()));

        for scope in [&tenant_scope, &Scope::Node] {
            prop_assert_eq!(ledger.held(scope, Dimension::PeerSlots), 0);
            prop_assert_eq!(ledger.available(scope, Dimension::PeerSlots), Some(cap_slots - used_slots));
            prop_assert_eq!(ledger.available(scope, Dimension::Work), Some(cap_work - used_work));
            prop_assert_eq!(ledger.available(scope, Dimension::Bytes), Some(cap_bytes - used_bytes));
        }
    }

    #[test]
    fn scoped_ledger_rejects_invalid_scopes_expiry_and_prunes_tombstones(
        cap in 5u64..=500u64,
        over_delta in 1u64..=100u64,
        now in 0u64..=100_000u64,
        ttl in 1u64..=10_000u64,
        grace in 1u64..=10_000u64,
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), cap);
        let mut ledger = ScopedLedger::new(limits, grace);

        let mut one_work = Vector::new();
        one_work.insert(Dimension::Work, 1);

        // MissingNodeScope
        prop_assert_eq!(
            ledger.reserve(
                res_id(10),
                one_work.clone(),
                vec![Scope::Requester("alice".to_string())],
                now + ttl,
                now,
            ),
            Err(BudgetError::MissingNodeScope)
        );

        // DuplicateScope
        prop_assert_eq!(
            ledger.reserve(
                res_id(11),
                one_work.clone(),
                vec![Scope::Node, Scope::Node],
                now + ttl,
                now,
            ),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );

        // NoLimit
        let mut no_limit_vec = Vector::new();
        no_limit_vec.insert(Dimension::Bytes, 1);
        prop_assert_eq!(
            ledger.reserve(res_id(12), no_limit_vec, vec![Scope::Node], now + ttl, now),
            Err(BudgetError::NoLimit(Scope::Node, Dimension::Bytes))
        );

        // OverCap
        let mut over_vec = Vector::new();
        over_vec.insert(Dimension::Work, cap + over_delta);
        prop_assert_eq!(
            ledger.reserve(res_id(13), over_vec, vec![Scope::Node], now + ttl, now),
            Err(BudgetError::OverCap(Scope::Node, Dimension::Work))
        );

        // Expired at creation
        prop_assert_eq!(
            ledger.reserve(res_id(14), one_work.clone(), vec![Scope::Node], now, now),
            Err(BudgetError::Expired)
        );

        // Open reservation -> close_expired -> tombstone -> prune after grace.
        let id = res_id(15);
        let expires_at = now + ttl;
        prop_assert_eq!(
            ledger.reserve(id, one_work, vec![Scope::Node], expires_at, now),
            Ok(BTreeMap::from([(Dimension::Work, 1)]))
        );
        prop_assert_eq!(ledger.prune(expires_at + grace), 0);
        prop_assert_eq!(ledger.close_expired(expires_at), vec![id]);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.prune(expires_at + grace - 1), 0);
        prop_assert_eq!(ledger.prune(expires_at + grace), 1);
        prop_assert_eq!(ledger.reservation_count(), 0);
    }

    #[test]
    fn child_allocator_enforces_hops_peer_slot_overhead_and_conservation(
        hops in 1u64..=8u64,
        total_slots in 4u64..=100u64,
        total_work in 10u64..=1_000u64,
        child_slots in 0u64..=3u64,
        child_work in 0u64..=5u64,
        local_work in 0u64..=5u64,
        now in 0u64..=100_000u64,
        ttl in 1u64..=10_000u64,
    ) {
        let deadline = now + ttl;
        let mut grant_vec = Vector::new();
        grant_vec.insert(Dimension::Hops, hops);
        grant_vec.insert(Dimension::PeerSlots, total_slots);
        grant_vec.insert(Dimension::Work, total_work);

        let grant = Grant {
            request_id: RequestId([9u8; 32]),
            vector: grant_vec,
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);

        // Expired allocation is refused.
        let mut valid_child = Vector::new();
        valid_child.insert(Dimension::Hops, hops - 1);
        valid_child.insert(Dimension::PeerSlots, child_slots);
        valid_child.insert(Dimension::Work, child_work);
        prop_assert_eq!(
            alloc.allocate("peer-a", valid_child.clone(), deadline),
            Err(AllocError::Expired)
        );

        // Requesting >= parent hops is refused with TooDeep.
        let mut too_deep = valid_child.clone();
        too_deep.insert(Dimension::Hops, hops);
        prop_assert_eq!(
            alloc.allocate("peer-a", too_deep, now),
            Err(AllocError::TooDeep)
        );

        // Valid child allocation succeeds and charges child_slots + 1 PeerSlots.
        let child_grant = match alloc.allocate("peer-a", valid_child.clone(), now) {
            Ok(g) => g,
            Err(err) => return Err(TestCaseError::fail(format!("valid allocate failed: {err:?}"))),
        };
        prop_assert_eq!(child_grant.deadline, deadline);
        prop_assert_eq!(child_grant.vector, valid_child.clone());

        // Idempotent repeat succeeds; conflicting repeat returns ChildConflict.
        prop_assert_eq!(alloc.allocate("peer-a", valid_child, now), Ok(child_grant));
        let mut conflicting = Vector::new();
        conflicting.insert(Dimension::Hops, hops - 1);
        conflicting.insert(Dimension::PeerSlots, child_slots);
        conflicting.insert(Dimension::Work, child_work + 1);
        prop_assert_eq!(
            alloc.allocate("peer-a", conflicting, now),
            Err(AllocError::ChildConflict)
        );

        // Local consume deducts from remaining and rejects over-budget requests.
        let local_delta = BTreeMap::from([(Dimension::Work, local_work)]);
        prop_assert_eq!(alloc.consume(&local_delta, now), Ok(()));

        let rem = alloc.remaining();
        prop_assert_eq!(rem.get(&Dimension::Hops), None);
        prop_assert_eq!(
            rem.get(&Dimension::PeerSlots).copied(),
            Some(total_slots - child_slots - 1)
        );
        prop_assert_eq!(
            rem.get(&Dimension::Work).copied(),
            Some(total_work - child_work - local_work)
        );

        let too_much = BTreeMap::from([(Dimension::Work, total_work - child_work - local_work + 1)]);
        prop_assert_eq!(
            alloc.consume(&too_much, now),
            Err(AllocError::Exhausted(Dimension::Work))
        );
    }
}
