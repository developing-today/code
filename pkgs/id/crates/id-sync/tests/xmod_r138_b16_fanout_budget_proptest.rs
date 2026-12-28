//! Property-based audit suite for `id-sync` slice B16 (`b16_fanout_budget`).
//!
//! Verifies `ScopedLedger` multi-scope `held + spent <= limit` conservation,
//! idempotent retry and conflict rejection, close refunds and tombstone grace
//! pruning, scope/cap guardrails, and `ChildAllocator` depth-carry and
//! breadth/slot partitioning invariants (Refs #10263, #4406).

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_scoped_ledger_conservation_idempotent_retry_and_tombstone_prune(
        node_cap in 20u64..500,
        tenant_frac in 10u64..=100,
        reserve_frac in 1u64..=100,
        use_frac in 0u64..=100,
        expires_at in 100u64..5_000,
        grace in 1u64..500,
        res_id in any::<[u8; 32]>(),
    ) {
        let tenant_cap = ((node_cap * tenant_frac) / 100).max(1);
        let reserve_amt = ((tenant_cap * reserve_frac) / 100).max(1);
        let use_amt = (reserve_amt * use_frac) / 100;

        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), node_cap);
        limits.insert((Scope::Tenant("t1".to_owned()), Dimension::Work), tenant_cap);
        let mut ledger = ScopedLedger::new(limits, grace);

        let mut want = Vector::new();
        want.insert(Dimension::Work, reserve_amt);
        let scopes = vec![Scope::Node, Scope::Tenant("t1".to_owned())];

        let reserved = ledger.reserve(res_id, want.clone(), scopes.clone(), expires_at, 50);
        prop_assert_eq!(reserved, Ok(want.clone()));
        prop_assert!(ledger.is_open(&res_id));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), reserve_amt);
        prop_assert_eq!(
            ledger.available(&Scope::Node, Dimension::Work),
            Some(node_cap - reserve_amt)
        );
        prop_assert_eq!(
            ledger.available(&Scope::Tenant("t1".to_owned()), Dimension::Work),
            Some(tenant_cap - reserve_amt)
        );

        // Identical retry is idempotent and never double-reserves.
        prop_assert_eq!(
            ledger.reserve(res_id, want.clone(), scopes.clone(), expires_at, 55),
            Ok(want.clone())
        );
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), reserve_amt);

        // Conflicting binding for the same reservation id is rejected without mutation.
        prop_assert_eq!(
            ledger.reserve(res_id, want, scopes, expires_at + 1, 55),
            Err(BudgetError::BindingConflict)
        );

        // Recording use moves amount from held to spent across all bound scopes.
        let mut delta = Vector::new();
        delta.insert(Dimension::Work, use_amt);
        prop_assert_eq!(ledger.record_use(&res_id, &delta, 60), Ok(()));
        prop_assert_eq!(
            ledger.held(&Scope::Node, Dimension::Work),
            reserve_amt - use_amt
        );
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), use_amt);
        prop_assert_eq!(
            ledger.spent(&Scope::Tenant("t1".to_owned()), Dimension::Work),
            use_amt
        );

        // Exceeding reserved amount fails atomically.
        let mut over = Vector::new();
        over.insert(Dimension::Work, (reserve_amt - use_amt) + 1);
        prop_assert_eq!(
            ledger.record_use(&res_id, &over, 61),
            Err(BudgetError::OverReservation(Dimension::Work))
        );

        // Closing refunds only unused held amount and leaves a tombstone until expiry + grace.
        let refund = ledger.close(&res_id);
        let mut expected_refund = Vector::new();
        expected_refund.insert(Dimension::Work, reserve_amt - use_amt);
        prop_assert_eq!(refund, Ok(expected_refund));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), use_amt);
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);

        // Second close is a no-op returning empty refund.
        prop_assert_eq!(ledger.close(&res_id), Ok(Vector::new()));

        // Tombstone survives before expiry + grace and is pruned at expiry + grace.
        let prune_at = expires_at.saturating_add(grace);
        prop_assert_eq!(ledger.prune(prune_at - 1), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.prune(prune_at), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
    }

    #[test]
    fn prop_scoped_ledger_scope_and_cap_guardrails(
        cap in 1u64..500,
        excess in 1u64..500,
        res_id in any::<[u8; 32]>(),
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::PeerSlots), cap);
        let mut ledger = ScopedLedger::new(limits, 30);

        let mut want = Vector::new();
        want.insert(Dimension::PeerSlots, 1);

        prop_assert_eq!(
            ledger.reserve(res_id, want.clone(), vec![Scope::Tenant("t".to_owned())], 100, 10),
            Err(BudgetError::MissingNodeScope)
        );
        prop_assert_eq!(
            ledger.reserve(res_id, want, vec![Scope::Node, Scope::Node], 100, 10),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );

        let mut unconfigured = Vector::new();
        unconfigured.insert(Dimension::Bytes, 1);
        prop_assert_eq!(
            ledger.reserve(res_id, unconfigured, vec![Scope::Node], 100, 10),
            Err(BudgetError::NoLimit(Scope::Node, Dimension::Bytes))
        );

        let mut over_cap = Vector::new();
        over_cap.insert(Dimension::PeerSlots, cap + excess);
        prop_assert_eq!(
            ledger.reserve(res_id, over_cap, vec![Scope::Node], 100, 10),
            Err(BudgetError::OverCap(Scope::Node, Dimension::PeerSlots))
        );
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 0);
        prop_assert_eq!(ledger.open_reservation_count(), 0);
    }

    #[test]
    fn prop_child_allocator_depth_and_slot_partitioning(
        hops in 1u64..=8,
        total_slots in 2u64..20,
        total_work in 10u64..500,
        slot_frac in 0u64..=100,
        work_frac in 0u64..=100,
        deadline in 100u64..5_000,
    ) {
        let max_child_slots = total_slots - 1;
        let child_slots = (max_child_slots * slot_frac) / 100;
        let child_work = (total_work * work_frac) / 100;

        let mut grant_vec = Vector::new();
        grant_vec.insert(Dimension::Hops, hops);
        grant_vec.insert(Dimension::PeerSlots, total_slots);
        grant_vec.insert(Dimension::Work, total_work);
        let grant = Grant {
            request_id: RequestId([0x42u8; 32]),
            vector: grant_vec,
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant.clone());

        let mut child_vec = Vector::new();
        child_vec.insert(Dimension::Hops, hops - 1);
        child_vec.insert(Dimension::PeerSlots, child_slots);
        child_vec.insert(Dimension::Work, child_work);

        let res = alloc.allocate("child-a", child_vec.clone(), 50);
        let Ok(child_grant) = res else {
            return Err(TestCaseError::fail("expected valid child allocation to succeed"));
        };
        prop_assert_eq!(child_grant.request_id, grant.request_id);
        prop_assert_eq!(child_grant.deadline, deadline);
        prop_assert_eq!(child_grant.vector, child_vec.clone());

        let rem = alloc.remaining();
        prop_assert_eq!(
            rem.get(&Dimension::PeerSlots).copied(),
            Some(total_slots - (child_slots + 1))
        );
        prop_assert_eq!(
            rem.get(&Dimension::Work).copied(),
            Some(total_work - child_work)
        );
        prop_assert_eq!(
            alloc.can_forward(50),
            rem.get(&Dimension::PeerSlots).copied().unwrap_or(0) > 0
        );

        // Idempotent retry returns the exact same grant; conflicting vector fails.
        prop_assert_eq!(alloc.allocate("child-a", child_vec.clone(), 55), Ok(child_grant));
        let mut conflict_vec = child_vec;
        conflict_vec.insert(Dimension::Work, child_work.saturating_add(1));
        prop_assert_eq!(
            alloc.allocate("child-a", conflict_vec, 55),
            Err(AllocError::ChildConflict)
        );

        // Asking for >= parent's hops must be refused as TooDeep.
        let mut deep_vec = Vector::new();
        deep_vec.insert(Dimension::Hops, hops);
        deep_vec.insert(Dimension::PeerSlots, 0);
        prop_assert_eq!(
            alloc.allocate("child-b", deep_vec, 55),
            Err(AllocError::TooDeep)
        );

        // Local consume cannot charge Hops and respects deadline.
        let mut hops_delta = Vector::new();
        hops_delta.insert(Dimension::Hops, 1);
        prop_assert_eq!(
            alloc.consume(&hops_delta, 55),
            Err(AllocError::OutsideGrant(Dimension::Hops))
        );
        prop_assert_eq!(
            alloc.consume(&Vector::new(), deadline),
            Err(AllocError::Expired)
        );
    }
}
