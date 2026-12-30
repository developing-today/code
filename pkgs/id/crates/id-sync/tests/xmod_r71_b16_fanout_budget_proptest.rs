//! Property-based audit suite for `id_sync::federation::slices::b16_fanout_budget` (Run 71, Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, ReservationId, Scope, ScopedLedger,
    Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn dim_strategy() -> impl Strategy<Value = Dimension> {
    prop_oneof![
        Just(Dimension::Hops),
        Just(Dimension::PeerSlots),
        Just(Dimension::Work),
        Just(Dimension::Bytes),
    ]
}

proptest! {
    /// Reserving, recording partial use, retrying idempotently, and closing a reservation
    /// preserves `held + spent <= limit`, exact `available` headroom, and monotonic `spent`
    /// across both `Scope::Node` and a tenant scope.
    #[test]
    fn ledger_reserve_use_close_preserves_conservation_and_monotonic_spent(
        node_cap in 1_u64..=10_000_u64,
        tenant_cap in 1_u64..=10_000_u64,
        want_ratio in 0_u64..=100_u64,
        use_ratio in 0_u64..=100_u64,
        now in 0_u64..=100_000_u64,
        ttl in 1_u64..=10_000_u64,
        grace in 0_u64..=5_000_u64,
        dim in dim_strategy(),
        id_byte in any::<u8>(),
    ) {
        let effective_cap = node_cap.min(tenant_cap);
        let want = (effective_cap.saturating_mul(want_ratio)) / 100;
        let use_amt = (want.saturating_mul(use_ratio)) / 100;
        let expires_at = now.saturating_add(ttl);
        let tenant = Scope::Tenant("tenant-a".to_owned());

        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, dim), node_cap);
        limits.insert((tenant.clone(), dim), tenant_cap);

        let mut ledger = ScopedLedger::new(limits, grace);
        prop_assert_eq!(ledger.grace(), grace);
        prop_assert_eq!(ledger.limit(&Scope::Node, dim), Some(node_cap));
        prop_assert_eq!(ledger.available(&Scope::Node, dim), Some(node_cap));

        let mut vec = Vector::new();
        vec.insert(dim, want);
        let scopes = vec![Scope::Node, tenant.clone()];
        let id: ReservationId = [id_byte; 32];

        // Initial reservation succeeds and accounts held across every scope.
        let reserved = ledger.reserve(id, vec.clone(), scopes.clone(), expires_at, now);
        prop_assert_eq!(reserved, Ok(vec.clone()));
        prop_assert!(ledger.is_open(&id));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
        prop_assert_eq!(ledger.held(&Scope::Node, dim), want);
        prop_assert_eq!(ledger.held(&tenant, dim), want);
        prop_assert_eq!(ledger.spent(&Scope::Node, dim), 0);
        prop_assert_eq!(ledger.available(&Scope::Node, dim), Some(node_cap - want));
        prop_assert_eq!(ledger.available(&tenant, dim), Some(tenant_cap - want));

        // Idempotent retry with identical binding never double-charges.
        let retry = ledger.reserve(id, vec.clone(), scopes.clone(), expires_at, now);
        prop_assert_eq!(retry, Ok(vec.clone()));
        prop_assert_eq!(ledger.held(&Scope::Node, dim), want);

        // Conflicting binding for the same id is refused without mutation.
        let mut alt_vec = Vector::new();
        alt_vec.insert(dim, want.saturating_add(1));
        prop_assert_eq!(
            ledger.reserve(id, alt_vec, scopes, expires_at, now),
            Err(BudgetError::BindingConflict)
        );

        // Recording use moves amount from held to spent atomically in every scope.
        let mut delta = Vector::new();
        delta.insert(dim, use_amt);
        prop_assert_eq!(ledger.record_use(&id, &delta, now), Ok(()));
        prop_assert_eq!(ledger.held(&Scope::Node, dim), want - use_amt);
        prop_assert_eq!(ledger.spent(&Scope::Node, dim), use_amt);
        prop_assert_eq!(ledger.held(&tenant, dim), want - use_amt);
        prop_assert_eq!(ledger.spent(&tenant, dim), use_amt);
        prop_assert_eq!(
            ledger.held(&Scope::Node, dim) + ledger.spent(&Scope::Node, dim),
            want
        );

        // Closing refunds only unused held amount; spent remains charged.
        let refund = ledger.close(&id);
        let mut expected_refund = Vector::new();
        expected_refund.insert(dim, want - use_amt);
        prop_assert_eq!(refund, Ok(expected_refund));
        prop_assert!(!ledger.is_open(&id));
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.held(&Scope::Node, dim), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, dim), use_amt);
        prop_assert_eq!(ledger.available(&Scope::Node, dim), Some(node_cap - use_amt));

        // Second close is idempotent and refunds nothing.
        prop_assert_eq!(ledger.close(&id), Ok(Vector::new()));
        // Using or re-opening a closed reservation is refused.
        prop_assert_eq!(ledger.record_use(&id, &delta, now), Err(BudgetError::Closed));
        prop_assert_eq!(
            ledger.reserve(id, vec, vec![Scope::Node, tenant], expires_at, now),
            Err(BudgetError::Closed)
        );
    }

    /// Refusal paths (`MissingNodeScope`, `DuplicateScope`, `NoLimit`, `OverCap`, `Expired`,
    /// `OutsideReservation`, `OverReservation`, `Unknown`) leave ledger counters unchanged.
    #[test]
    fn ledger_refusal_paths_leave_state_unchanged(
        cap in 1_u64..=1_000_u64,
        over_by in 1_u64..=1_000_u64,
        now in 10_u64..=10_000_u64,
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), cap);
        let mut ledger = ScopedLedger::new(limits, 50);

        let mut vec = Vector::new();
        vec.insert(Dimension::Work, cap);

        // MissingNodeScope
        let tenant = Scope::Tenant("t1".to_owned());
        prop_assert_eq!(
            ledger.reserve([1u8; 32], vec.clone(), vec![tenant], now + 10, now),
            Err(BudgetError::MissingNodeScope)
        );
        // DuplicateScope
        prop_assert_eq!(
            ledger.reserve([2u8; 32], vec.clone(), vec![Scope::Node, Scope::Node], now + 10, now),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );
        // Expired (now >= expires_at)
        prop_assert_eq!(
            ledger.reserve([3u8; 32], vec.clone(), vec![Scope::Node], now, now),
            Err(BudgetError::Expired)
        );
        // NoLimit
        let mut bytes_vec = Vector::new();
        bytes_vec.insert(Dimension::Bytes, 1);
        prop_assert_eq!(
            ledger.reserve([4u8; 32], bytes_vec.clone(), vec![Scope::Node], now + 10, now),
            Err(BudgetError::NoLimit(Scope::Node, Dimension::Bytes))
        );
        // OverCap (including u64::MAX overflow guard)
        let mut over_vec = Vector::new();
        over_vec.insert(Dimension::Work, cap.saturating_add(over_by));
        prop_assert_eq!(
            ledger.reserve([5u8; 32], over_vec, vec![Scope::Node], now + 10, now),
            Err(BudgetError::OverCap(Scope::Node, Dimension::Work))
        );
        let mut max_vec = Vector::new();
        max_vec.insert(Dimension::Work, u64::MAX);
        prop_assert_eq!(
            ledger.reserve([6u8; 32], max_vec, vec![Scope::Node], now + 10, now),
            Err(BudgetError::OverCap(Scope::Node, Dimension::Work))
        );

        // None of the refusals mutated state.
        prop_assert_eq!(ledger.reservation_count(), 0);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);

        // Unknown reservation id
        prop_assert_eq!(ledger.close(&[9u8; 32]), Err(BudgetError::Unknown));
        prop_assert_eq!(ledger.record_use(&[9u8; 32], &vec, now), Err(BudgetError::Unknown));

        // Open a valid reservation and test OutsideReservation / OverReservation / Expired.
        let id = [7u8; 32];
        prop_assert!(ledger.reserve(id, vec, vec![Scope::Node], now + 10, now).is_ok());
        prop_assert_eq!(
            ledger.record_use(&id, &bytes_vec, now),
            Err(BudgetError::OutsideReservation(Dimension::Bytes))
        );
        let mut too_much = Vector::new();
        too_much.insert(Dimension::Work, cap.saturating_add(1));
        prop_assert_eq!(
            ledger.record_use(&id, &too_much, now),
            Err(BudgetError::OverReservation(Dimension::Work))
        );
        let mut one_work = Vector::new();
        one_work.insert(Dimension::Work, 1);
        prop_assert_eq!(
            ledger.record_use(&id, &one_work, now + 10),
            Err(BudgetError::Expired)
        );
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), cap);
    }

    /// `close_expired` closes only due open reservations, and `prune` drops only closed
    /// tombstones at or past `expires_at.saturating_add(grace)` without ever dropping open ones.
    #[test]
    fn ledger_expiry_and_tombstone_grace_boundary(
        now in 0_u64..=1_000_000_u64,
        ttl in 1_u64..=10_000_u64,
        grace in 0_u64..=10_000_u64,
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::PeerSlots), 100);
        let mut ledger = ScopedLedger::new(limits, grace);

        let mut vec = Vector::new();
        vec.insert(Dimension::PeerSlots, 10);
        let exp1 = now.saturating_add(ttl);
        let exp2 = exp1.saturating_add(10);

        prop_assert!(ledger.reserve([1u8; 32], vec.clone(), vec![Scope::Node], exp1, now).is_ok());
        prop_assert!(ledger.reserve([2u8; 32], vec, vec![Scope::Node], exp2, now).is_ok());

        // Pruning open reservations drops nothing even far in the future.
        prop_assert_eq!(ledger.prune(u64::MAX), 0);
        prop_assert_eq!(ledger.open_reservation_count(), 2);

        // Close only the first expired reservation at exp1.
        let closed = ledger.close_expired(exp1);
        prop_assert_eq!(closed, vec![[1u8; 32]]);
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.tombstone_count(), 1);

        let prune_at = exp1.saturating_add(grace);
        if prune_at > 0 {
            prop_assert_eq!(ledger.prune(prune_at - 1), 0);
            prop_assert_eq!(ledger.tombstone_count(), 1);
        }
        prop_assert_eq!(ledger.prune(prune_at), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
        prop_assert_eq!(ledger.open_reservation_count(), 1);
    }

    /// `ChildAllocator` enforces strict hop decrement, 1-peer-slot-per-forward accounting,
    /// idempotent child retries, deadline immutability, and `consume` rejection of `Hops`.
    #[test]
    fn child_allocator_depth_and_slot_partition_invariants(
        grant_hops in 1_u64..=16_u64,
        grant_slots in 2_u64..=50_u64,
        grant_work in 10_u64..=1_000_u64,
        child_slots in 0_u64..=10_u64,
        child_work in 0_u64..=500_u64,
        local_work in 0_u64..=500_u64,
        deadline in 10_u64..=100_000_u64,
        req_byte in any::<u8>(),
    ) {
        let mut grant_vec = Vector::new();
        grant_vec.insert(Dimension::Hops, grant_hops);
        grant_vec.insert(Dimension::PeerSlots, grant_slots);
        grant_vec.insert(Dimension::Work, grant_work);

        let grant = Grant {
            request_id: RequestId([req_byte; 32]),
            vector: grant_vec,
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);
        let now = deadline - 1;

        prop_assert_eq!(alloc.remaining_hops(), grant_hops);
        prop_assert!(alloc.can_forward(now));
        prop_assert!(!alloc.can_forward(deadline));

        // Asking for >= grant_hops is refused as TooDeep.
        let mut too_deep = Vector::new();
        too_deep.insert(Dimension::Hops, grant_hops);
        prop_assert_eq!(alloc.allocate("peer-deep", too_deep, now), Err(AllocError::TooDeep));

        // Asking at or after deadline is Expired.
        let mut ok_child = Vector::new();
        ok_child.insert(Dimension::Hops, grant_hops - 1);
        let bounded_slots = child_slots.min(grant_slots - 1);
        let bounded_work = child_work.min(grant_work);
        ok_child.insert(Dimension::PeerSlots, bounded_slots);
        ok_child.insert(Dimension::Work, bounded_work);

        prop_assert_eq!(
            alloc.allocate("peer-exp", ok_child.clone(), deadline),
            Err(AllocError::Expired)
        );

        // Valid allocation succeeds, carries exact deadline and request_id, and deducts +1 PeerSlot.
        let child_grant = alloc.allocate("peer-a", ok_child.clone(), now);
        prop_assert_eq!(
            child_grant,
            Ok(Grant {
                request_id: RequestId([req_byte; 32]),
                vector: ok_child.clone(),
                deadline,
            })
        );
        prop_assert_eq!(alloc.children().len(), 1);
        let rem = alloc.remaining();
        prop_assert_eq!(rem.get(&Dimension::Hops), None);
        prop_assert_eq!(
            rem.get(&Dimension::PeerSlots).copied(),
            Some(grant_slots - bounded_slots - 1)
        );
        prop_assert_eq!(
            rem.get(&Dimension::Work).copied(),
            Some(grant_work - bounded_work)
        );

        // Retrying the same child with the same vector is idempotent.
        prop_assert!(alloc.allocate("peer-a", ok_child, now).is_ok());
        // Retrying the same child with a different vector is ChildConflict.
        let mut conflict_vec = Vector::new();
        conflict_vec.insert(Dimension::Hops, grant_hops - 1);
        conflict_vec.insert(Dimension::Work, bounded_work.saturating_add(1));
        prop_assert_eq!(
            alloc.allocate("peer-a", conflict_vec, now),
            Err(AllocError::ChildConflict)
        );

        // consume rejects Hops as OutsideGrant.
        let mut hop_delta = Vector::new();
        hop_delta.insert(Dimension::Hops, 1);
        prop_assert_eq!(
            alloc.consume(&hop_delta, now),
            Err(AllocError::OutsideGrant(Dimension::Hops))
        );

        // consume succeeds up to remaining work and fails beyond it.
        let rem_work = grant_work - bounded_work;
        let consume_amt = local_work.min(rem_work);
        let mut work_delta = Vector::new();
        work_delta.insert(Dimension::Work, consume_amt);
        prop_assert_eq!(alloc.consume(&work_delta, now), Ok(()));
        prop_assert_eq!(
            alloc.remaining().get(&Dimension::Work).copied(),
            Some(rem_work - consume_amt)
        );

        let mut over_delta = Vector::new();
        over_delta.insert(Dimension::Work, (rem_work - consume_amt).saturating_add(1));
        prop_assert_eq!(
            alloc.consume(&over_delta, now),
            Err(AllocError::Exhausted(Dimension::Work))
        );

        // Grant with 0 hops cannot forward.
        let mut zero_hop_vec = Vector::new();
        zero_hop_vec.insert(Dimension::Hops, 0);
        zero_hop_vec.insert(Dimension::PeerSlots, 5);
        let mut zero_alloc = ChildAllocator::new(Grant {
            request_id: RequestId([0u8; 32]),
            vector: zero_hop_vec,
            deadline,
        });
        prop_assert!(!zero_alloc.can_forward(now));
        prop_assert_eq!(
            zero_alloc.allocate("peer-z", Vector::new(), now),
            Err(AllocError::NoHopsLeft)
        );
    }
}
