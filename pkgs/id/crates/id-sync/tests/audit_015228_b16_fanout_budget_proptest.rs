//! Property-based tests for `id_sync::federation::slices::b16_fanout_budget`.
//!
//! Run 213 (`id-sync-audit-015228-b16-fanout-budget-v1`)
//! Refs #10263 #9110

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

proptest! {
    #[test]
    fn ledger_rejects_duplicate_and_missing_node_scopes_without_mutation(
        id in any::<[u8; 32]>(),
        cap in 1u64..=1_000u64,
        want in 1u64..=500u64,
        tenant in "[a-z]{1,8}",
    ) {
        let tenant_scope = Scope::Tenant(tenant);
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), cap);
        limits.insert((tenant_scope.clone(), Dimension::Work), cap);
        let mut ledger = ScopedLedger::new(limits, 10);

        let mut vec = Vector::new();
        vec.insert(Dimension::Work, want.min(cap));

        // Missing Scope::Node must be refused.
        let missing = ledger.reserve(id, vec.clone(), vec![tenant_scope.clone()], 100, 10);
        prop_assert_eq!(missing, Err(BudgetError::MissingNodeScope));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.reservation_count(), 0);

        // Duplicate Scope::Node must be refused.
        let dup = ledger.reserve(id, vec, vec![Scope::Node, Scope::Node], 100, 10);
        prop_assert_eq!(dup, Err(BudgetError::DuplicateScope(Scope::Node)));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.reservation_count(), 0);
    }

    #[test]
    fn ledger_reserve_use_close_conserves_budget_and_enforces_idempotency(
        id in any::<[u8; 32]>(),
        cap in 1u64..=10_000u64,
        want_frac in 0u64..=10_000u64,
        use_frac in 0u64..=10_000u64,
        extra in 1u64..=100u64,
        grace in 0u64..=500u64,
    ) {
        let want = want_frac % (cap + 1);
        let use_amt = if want == 0 { 0 } else { use_frac % (want + 1) };

        let tenant = Scope::Tenant("t1".to_owned());
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), cap);
        limits.insert((tenant.clone(), Dimension::Work), cap);
        let mut ledger = ScopedLedger::new(limits, grace);
        prop_assert_eq!(ledger.grace(), grace);

        let mut vec = Vector::new();
        vec.insert(Dimension::Work, want);
        let scopes = vec![Scope::Node, tenant.clone()];

        let reserved = ledger.reserve(id, vec.clone(), scopes.clone(), 100, 10);
        prop_assert_eq!(reserved, Ok(vec.clone()));
        prop_assert!(ledger.is_open(&id));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.available(&Scope::Node, Dimension::Work), Some(cap - want));

        // Exact retry is idempotent and does not double-hold.
        let retry = ledger.reserve(id, vec.clone(), scopes.clone(), 100, 10);
        prop_assert_eq!(retry, Ok(vec));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want);

        // Conflicting expiry is rejected.
        let conflict = ledger.reserve(id, BTreeMap::from([(Dimension::Work, want)]), scopes, 101, 10);
        prop_assert_eq!(conflict, Err(BudgetError::BindingConflict));

        // Recording unreserved dimension fails without changing state.
        let outside = ledger.record_use(&id, &BTreeMap::from([(Dimension::Bytes, 1)]), 20);
        prop_assert_eq!(outside, Err(BudgetError::OutsideReservation(Dimension::Bytes)));

        // Recording valid use moves amount from held to spent across every scope.
        let used_res = ledger.record_use(&id, &BTreeMap::from([(Dimension::Work, use_amt)]), 20);
        prop_assert_eq!(used_res, Ok(()));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want - use_amt);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), use_amt);
        prop_assert_eq!(ledger.held(&tenant, Dimension::Work), want - use_amt);
        prop_assert_eq!(ledger.spent(&tenant, Dimension::Work), use_amt);

        // Exceeding remaining reservation is rejected.
        let over = ledger.record_use(
            &id,
            &BTreeMap::from([(Dimension::Work, (want - use_amt).saturating_add(extra))]),
            25,
        );
        prop_assert_eq!(over, Err(BudgetError::OverReservation(Dimension::Work)));

        // Closing refunds unused held amount; spent remains charged.
        let refund = ledger.close(&id);
        prop_assert_eq!(refund, Ok(BTreeMap::from([(Dimension::Work, want - use_amt)])));
        prop_assert!(!ledger.is_open(&id));
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), use_amt);
        prop_assert_eq!(ledger.available(&Scope::Node, Dimension::Work), Some(cap - use_amt));

        // Closing a second time refunds nothing.
        prop_assert_eq!(ledger.close(&id), Ok(Vector::new()));
    }

    #[test]
    fn ledger_close_expired_and_prune_respect_expiry_and_grace(
        id in any::<[u8; 32]>(),
        expires_at in 10u64..=10_000u64,
        grace in 0u64..=5_000u64,
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Bytes), 100);
        let mut ledger = ScopedLedger::new(limits, grace);

        let vec = BTreeMap::from([(Dimension::Bytes, 50)]);
        prop_assert!(ledger.reserve(id, vec, vec![Scope::Node], expires_at, 0).is_ok());

        // Open reservations are never pruned even far past expiry + grace.
        prop_assert_eq!(ledger.prune(expires_at.saturating_add(grace).saturating_add(1)), 0);
        prop_assert!(ledger.is_open(&id));

        // Before expiry, close_expired closes nothing.
        prop_assert!(ledger.close_expired(expires_at - 1).is_empty());
        prop_assert!(ledger.is_open(&id));

        // At expiry, close_expired closes the reservation and refunds held bytes.
        prop_assert_eq!(ledger.close_expired(expires_at), vec![id]);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Bytes), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);

        // Before expires_at + grace, tombstone is retained.
        if grace > 0 {
            prop_assert_eq!(ledger.prune(expires_at.saturating_add(grace - 1)), 0);
            prop_assert_eq!(ledger.tombstone_count(), 1);
        }

        // At expires_at + grace, tombstone is pruned.
        prop_assert_eq!(ledger.prune(expires_at.saturating_add(grace)), 1);
        prop_assert_eq!(ledger.reservation_count(), 0);
    }

    #[test]
    fn child_allocator_enforces_hops_deadline_and_partition_bounds(
        req_bytes in any::<[u8; 32]>(),
        grant_hops in 1u64..=8u64,
        grant_slots in 1u64..=20u64,
        grant_work in 0u64..=1_000u64,
        deadline in 10u64..=1_000u64,
        child_slots_raw in 0u64..=20u64,
        child_work_raw in 0u64..=1_000u64,
        local_work_raw in 0u64..=1_000u64,
    ) {
        let mut grant_vec = Vector::new();
        grant_vec.insert(Dimension::Hops, grant_hops);
        grant_vec.insert(Dimension::PeerSlots, grant_slots);
        grant_vec.insert(Dimension::Work, grant_work);
        let grant = Grant {
            request_id: RequestId(req_bytes),
            vector: grant_vec,
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);
        prop_assert_eq!(alloc.remaining_hops(), grant_hops);
        prop_assert!(alloc.can_forward(deadline - 1));
        prop_assert!(!alloc.can_forward(deadline));

        // Expired allocation is refused.
        prop_assert_eq!(
            alloc.allocate("late", BTreeMap::from([(Dimension::Hops, 0)]), deadline),
            Err(AllocError::Expired)
        );

        // Hops >= grant_hops is TooDeep.
        prop_assert_eq!(
            alloc.allocate("deep", BTreeMap::from([(Dimension::Hops, grant_hops)]), 0),
            Err(AllocError::TooDeep)
        );

        // Local consume cannot charge Dimension::Hops.
        prop_assert_eq!(
            alloc.consume(&BTreeMap::from([(Dimension::Hops, 1)]), 0),
            Err(AllocError::OutsideGrant(Dimension::Hops))
        );

        // Valid child allocation consumes 1 + child_slots PeerSlots and child_work Work.
        let child_slots = child_slots_raw % grant_slots;
        let child_work = if grant_work == 0 { 0 } else { child_work_raw % (grant_work + 1) };
        let child_vec = BTreeMap::from([
            (Dimension::Hops, grant_hops - 1),
            (Dimension::PeerSlots, child_slots),
            (Dimension::Work, child_work),
        ]);
        let child_grant = alloc.allocate("peer-a", child_vec.clone(), 0);
        prop_assert_eq!(
            child_grant,
            Ok(Grant {
                request_id: RequestId(req_bytes),
                vector: child_vec.clone(),
                deadline,
            })
        );

        // Idempotent retry returns the exact same grant.
        prop_assert!(alloc.allocate("peer-a", child_vec.clone(), 0).is_ok());

        // Different vector for same child conflicts.
        let mut diff_vec = child_vec;
        diff_vec.insert(Dimension::Work, child_work.saturating_add(1));
        prop_assert_eq!(
            alloc.allocate("peer-a", diff_vec, 0),
            Err(AllocError::ChildConflict)
        );

        let rem_work_before = grant_work - child_work;
        let local_work = if rem_work_before == 0 {
            0
        } else {
            local_work_raw % (rem_work_before + 1)
        };
        prop_assert_eq!(
            alloc.consume(&BTreeMap::from([(Dimension::Work, local_work)]), 0),
            Ok(())
        );

        let rem = alloc.remaining();
        prop_assert_eq!(rem.get(&Dimension::Hops), None);
        prop_assert_eq!(
            rem.get(&Dimension::PeerSlots).copied(),
            Some(grant_slots - child_slots - 1)
        );
        prop_assert_eq!(
            rem.get(&Dimension::Work).copied(),
            Some(grant_work - child_work - local_work)
        );
    }

    #[test]
    fn child_allocator_with_zero_hops_cannot_forward(
        req_bytes in any::<[u8; 32]>(),
        grant_slots in 1u64..=10u64,
        deadline in 1u64..=100u64,
    ) {
        let grant = Grant {
            request_id: RequestId(req_bytes),
            vector: BTreeMap::from([
                (Dimension::Hops, 0),
                (Dimension::PeerSlots, grant_slots),
            ]),
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);
        prop_assert_eq!(alloc.remaining_hops(), 0);
        prop_assert!(!alloc.can_forward(0));
        prop_assert_eq!(
            alloc.allocate("peer-a", Vector::new(), 0),
            Err(AllocError::NoHopsLeft)
        );
    }
}
