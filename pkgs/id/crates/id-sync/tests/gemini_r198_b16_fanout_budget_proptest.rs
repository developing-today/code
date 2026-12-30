//! Property-based tests for `id_sync::federation::slices::b16_fanout_budget`
//! ScopedLedger atomic reservation invariants and ChildAllocator fan-out bounds
//! (Run 198, Refs #10263, Refs #9110).

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn full_limits(cap: u64, tenant: &str) -> BTreeMap<(Scope, Dimension), u64> {
    let mut limits = BTreeMap::new();
    for scope in [Scope::Node, Scope::Tenant(tenant.to_owned())] {
        for dim in [
            Dimension::Hops,
            Dimension::PeerSlots,
            Dimension::Work,
            Dimension::Bytes,
        ] {
            limits.insert((scope.clone(), dim), cap);
        }
    }
    limits
}

proptest! {
    #[test]
    fn scoped_ledger_conservation_idempotency_and_refund_invariants(
        cap in 10u64..10_000u64,
        reserve_work in 1u64..=10_000u64,
        reserve_bytes in 1u64..=10_000u64,
        use_work_frac in 0u64..=100u64,
        use_bytes_frac in 0u64..=100u64,
        id in any::<[u8; 32]>(),
        grace in 1u64..1000u64,
        now in 0u64..100_000u64,
        ttl in 1u64..10_000u64,
    ) {
        let tenant = "tenant-a";
        let rw = reserve_work.min(cap);
        let rb = reserve_bytes.min(cap);
        let uw = rw * use_work_frac / 100;
        let ub = rb * use_bytes_frac / 100;
        let expires_at = now + ttl;

        let mut ledger = ScopedLedger::new(full_limits(cap, tenant), grace);
        prop_assert_eq!(ledger.grace(), grace);
        prop_assert_eq!(ledger.reservation_count(), 0);

        let mut vec = Vector::new();
        vec.insert(Dimension::Work, rw);
        vec.insert(Dimension::Bytes, rb);
        let scopes = vec![Scope::Node, Scope::Tenant(tenant.to_owned())];

        // Missing Node scope must be refused without mutating state.
        prop_assert_eq!(
            ledger.reserve(id, vec.clone(), vec![Scope::Tenant(tenant.to_owned())], expires_at, now),
            Err(BudgetError::MissingNodeScope)
        );
        // Duplicate scope must be refused without mutating state.
        prop_assert_eq!(
            ledger.reserve(id, vec.clone(), vec![Scope::Node, Scope::Node], expires_at, now),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );
        prop_assert_eq!(ledger.reservation_count(), 0);

        // Valid atomic reservation succeeds.
        let granted = ledger
            .reserve(id, vec.clone(), scopes.clone(), expires_at, now)
            .map_err(|e| TestCaseError::fail(format!("reserve failed: {e:?}")))?;
        prop_assert_eq!(granted, vec.clone());
        prop_assert!(ledger.is_open(&id));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);

        // Exact retry with same binding is idempotent and never double-charges.
        let retry = ledger
            .reserve(id, vec.clone(), scopes.clone(), expires_at, now)
            .map_err(|e| TestCaseError::fail(format!("idempotent retry failed: {e:?}")))?;
        prop_assert_eq!(retry, vec.clone());
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), rw);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Bytes), rb);

        // Different expiry on same id triggers BindingConflict.
        prop_assert_eq!(
            ledger.reserve(id, vec.clone(), scopes.clone(), expires_at + 1, now),
            Err(BudgetError::BindingConflict)
        );

        // Record use within reserved bounds moves held -> spent across every scope.
        let mut delta = Vector::new();
        delta.insert(Dimension::Work, uw);
        delta.insert(Dimension::Bytes, ub);
        ledger
            .record_use(&id, &delta, now)
            .map_err(|e| TestCaseError::fail(format!("record_use failed: {e:?}")))?;

        // Recording use outside reserved dimensions is refused.
        let mut outside = Vector::new();
        outside.insert(Dimension::PeerSlots, 1);
        prop_assert_eq!(
            ledger.record_use(&id, &outside, now),
            Err(BudgetError::OutsideReservation(Dimension::PeerSlots))
        );

        for scope in &scopes {
            prop_assert_eq!(ledger.held(scope, Dimension::Work), rw - uw);
            prop_assert_eq!(ledger.spent(scope, Dimension::Work), uw);
            prop_assert_eq!(ledger.held(scope, Dimension::Bytes), rb - ub);
            prop_assert_eq!(ledger.spent(scope, Dimension::Bytes), ub);
            prop_assert_eq!(ledger.available(scope, Dimension::Work), Some(cap - rw));
            prop_assert_eq!(ledger.available(scope, Dimension::Bytes), Some(cap - rb));
        }

        // Closing refunds unused held amounts while spent remains permanently charged.
        let refund = ledger
            .close(&id)
            .map_err(|e| TestCaseError::fail(format!("close failed: {e:?}")))?;
        prop_assert_eq!(refund.get(&Dimension::Work).copied().unwrap_or(0), rw - uw);
        prop_assert_eq!(refund.get(&Dimension::Bytes).copied().unwrap_or(0), rb - ub);
        prop_assert!(!ledger.is_open(&id));
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);

        // Second close is a no-op returning empty refund.
        let second_close = ledger
            .close(&id)
            .map_err(|e| TestCaseError::fail(format!("second close failed: {e:?}")))?;
        prop_assert!(second_close.is_empty());

        for scope in &scopes {
            prop_assert_eq!(ledger.held(scope, Dimension::Work), 0);
            prop_assert_eq!(ledger.spent(scope, Dimension::Work), uw);
            prop_assert_eq!(ledger.available(scope, Dimension::Work), Some(cap - uw));
            prop_assert_eq!(ledger.held(scope, Dimension::Bytes), 0);
            prop_assert_eq!(ledger.spent(scope, Dimension::Bytes), ub);
            prop_assert_eq!(ledger.available(scope, Dimension::Bytes), Some(cap - ub));
        }

        // Tombstone blocks reopening before prune, and prune drops it at expires_at + grace.
        prop_assert_eq!(
            ledger.reserve(id, vec, scopes, expires_at, now),
            Err(BudgetError::Closed)
        );
        prop_assert_eq!(ledger.prune(expires_at + grace - 1), 0);
        prop_assert_eq!(ledger.prune(expires_at + grace), 1);
        prop_assert_eq!(ledger.reservation_count(), 0);
    }

    #[test]
    fn child_allocator_enforces_hop_decrement_slot_partition_and_deadline(
        req_bytes in any::<[u8; 32]>(),
        hops in 1u64..8u64,
        peer_slots in 1u64..16u64,
        work in 0u64..1000u64,
        deadline in 10u64..10_000u64,
        now in 0u64..10u64,
        child_work in 0u64..1000u64,
    ) {
        let mut grant_vec = Vector::new();
        grant_vec.insert(Dimension::Hops, hops);
        grant_vec.insert(Dimension::PeerSlots, peer_slots);
        grant_vec.insert(Dimension::Work, work);

        let grant = Grant {
            request_id: RequestId(req_bytes),
            vector: grant_vec,
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);
        prop_assert_eq!(alloc.remaining_hops(), hops);
        prop_assert!(alloc.can_forward(now));
        prop_assert!(!alloc.can_forward(deadline));

        // Child asking for >= parent hops must be rejected with TooDeep.
        let mut too_deep = Vector::new();
        too_deep.insert(Dimension::Hops, hops);
        prop_assert_eq!(alloc.allocate("peer-deep", too_deep, now), Err(AllocError::TooDeep));

        // Valid child allocation costs child_slots + 1 peer slots and preserves deadline.
        let cw = child_work.min(work);
        let mut child_vec = Vector::new();
        child_vec.insert(Dimension::Hops, hops - 1);
        child_vec.insert(Dimension::PeerSlots, peer_slots - 1);
        child_vec.insert(Dimension::Work, cw);

        let child_grant = alloc
            .allocate("peer-1", child_vec.clone(), now)
            .map_err(|e| TestCaseError::fail(format!("allocate failed: {e:?}")))?;
        prop_assert_eq!(child_grant.deadline, deadline);
        prop_assert_eq!(child_grant.request_id, RequestId(req_bytes));
        prop_assert_eq!(child_grant.vector, child_vec.clone());

        // Retry with identical allocation is idempotent.
        let retry_grant = alloc
            .allocate("peer-1", child_vec, now)
            .map_err(|e| TestCaseError::fail(format!("retry allocate failed: {e:?}")))?;
        prop_assert_eq!(retry_grant, child_grant);

        // Retry with different allocation triggers ChildConflict.
        let mut conflict_vec = Vector::new();
        conflict_vec.insert(Dimension::Hops, hops - 1);
        conflict_vec.insert(Dimension::PeerSlots, 0);
        conflict_vec.insert(Dimension::Work, cw);
        if peer_slots > 1 {
            prop_assert_eq!(
                alloc.allocate("peer-1", conflict_vec, now),
                Err(AllocError::ChildConflict)
            );
        }

        // Remaining slots are now 0, so a second forward must fail with Exhausted(PeerSlots).
        prop_assert_eq!(alloc.remaining().get(&Dimension::PeerSlots).copied(), Some(0));
        prop_assert_eq!(alloc.remaining().get(&Dimension::Work).copied(), Some(work - cw));
        prop_assert!(!alloc.can_forward(now));

        let mut second = Vector::new();
        second.insert(Dimension::Hops, hops - 1);
        prop_assert_eq!(
            alloc.allocate("peer-2", second, now),
            Err(AllocError::Exhausted(Dimension::PeerSlots))
        );

        // Local consume cannot consume Hops and cannot exceed remaining Work.
        let mut bad_hops = Vector::new();
        bad_hops.insert(Dimension::Hops, 1);
        prop_assert_eq!(
            alloc.consume(&bad_hops, now),
            Err(AllocError::OutsideGrant(Dimension::Hops))
        );
        let mut rem_work = Vector::new();
        rem_work.insert(Dimension::Work, work - cw);
        alloc
            .consume(&rem_work, now)
            .map_err(|e| TestCaseError::fail(format!("consume remaining work failed: {e:?}")))?;
        prop_assert_eq!(alloc.remaining().get(&Dimension::Work).copied(), Some(0));
    }
}
