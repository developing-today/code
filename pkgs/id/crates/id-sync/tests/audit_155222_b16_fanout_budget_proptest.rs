//! Property-based integration tests for [`id_sync::federation::slices::b16_fanout_budget`]
//! (slice B16, #10263).
//!
//! Run 179 audit (`seed 3ad9b128de5e13a8`, `base_sha 0f6b7e6ea0036d27567a4cdf666f178ac83bc8b3`).
//! Verifies `ScopedLedger` atomic multi-scope reservations, `held + spent <= limit`
//! conservation, idempotent retry vs binding conflict, close refund & tombstone pruning,
//! automatic expiry reclamation under cap pressure, and `ChildAllocator` depth/breadth
//! partitioning invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn make_vec(slots: u64, work: u64, bytes: u64) -> Vector {
    let mut v = Vector::new();
    v.insert(Dimension::PeerSlots, slots);
    v.insert(Dimension::Work, work);
    v.insert(Dimension::Bytes, bytes);
    v
}

fn make_ledger(
    tenant: &str,
    cap_slots: u64,
    cap_work: u64,
    cap_bytes: u64,
    grace: u64,
) -> ScopedLedger {
    let mut limits = BTreeMap::new();
    for scope in [Scope::Node, Scope::Tenant(tenant.to_owned())] {
        limits.insert((scope.clone(), Dimension::PeerSlots), cap_slots);
        limits.insert((scope.clone(), Dimension::Work), cap_work);
        limits.insert((scope, Dimension::Bytes), cap_bytes);
    }
    ScopedLedger::new(limits, grace)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn prop_scoped_ledger_reserve_use_close_and_prune_conservation(
        cap_slots in 1_u64..=1_000,
        cap_work in 1_u64..=10_000,
        cap_bytes in 1_u64..=10_000,
        res_slots_pct in 0_u64..=100,
        res_work_pct in 0_u64..=100,
        res_bytes_pct in 0_u64..=100,
        use_slots_pct in 0_u64..=100,
        use_work_pct in 0_u64..=100,
        use_bytes_pct in 0_u64..=100,
        now in 0_u64..=5_000,
        ttl in 1_u64..=5_000,
        grace in 0_u64..=2_000,
        id_byte in any::<u8>(),
    ) {
        let tenant = "tenant-a";
        let mut ledger = make_ledger(tenant, cap_slots, cap_work, cap_bytes, grace);
        prop_assert_eq!(ledger.grace(), grace);

        let r_slots = (cap_slots * res_slots_pct) / 100;
        let r_work = (cap_work * res_work_pct) / 100;
        let r_bytes = (cap_bytes * res_bytes_pct) / 100;
        let u_slots = (r_slots * use_slots_pct) / 100;
        let u_work = (r_work * use_work_pct) / 100;
        let u_bytes = (r_bytes * use_bytes_pct) / 100;

        let expires_at = now + ttl;
        let id = [id_byte; 32];
        let scopes = vec![Scope::Node, Scope::Tenant(tenant.to_owned())];
        let reserved = make_vec(r_slots, r_work, r_bytes);

        let got = ledger
            .reserve(id, reserved.clone(), scopes.clone(), expires_at, now)
            .unwrap();
        prop_assert_eq!(got, reserved.clone());
        prop_assert!(ledger.is_open(&id));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);

        // Idempotent retry with identical binding never double-charges.
        let retry = ledger
            .reserve(id, reserved.clone(), scopes.clone(), expires_at, now)
            .unwrap();
        prop_assert_eq!(retry, reserved.clone());

        // Conflicting expiry on same id fails with BindingConflict.
        prop_assert_eq!(
            ledger.reserve(id, reserved.clone(), scopes.clone(), expires_at + 1, now),
            Err(BudgetError::BindingConflict)
        );

        let delta = make_vec(u_slots, u_work, u_bytes);
        ledger.record_use(&id, &delta, now).unwrap();

        for scope in &scopes {
            prop_assert_eq!(ledger.held(scope, Dimension::PeerSlots), r_slots - u_slots);
            prop_assert_eq!(ledger.spent(scope, Dimension::PeerSlots), u_slots);
            prop_assert_eq!(
                ledger.available(scope, Dimension::PeerSlots),
                Some(cap_slots - r_slots)
            );
            prop_assert_eq!(ledger.held(scope, Dimension::Work), r_work - u_work);
            prop_assert_eq!(ledger.spent(scope, Dimension::Work), u_work);
            prop_assert_eq!(ledger.held(scope, Dimension::Bytes), r_bytes - u_bytes);
            prop_assert_eq!(ledger.spent(scope, Dimension::Bytes), u_bytes);
        }

        let refund = ledger.close(&id).unwrap();
        prop_assert_eq!(refund.get(&Dimension::PeerSlots).copied(), Some(r_slots - u_slots));
        prop_assert_eq!(refund.get(&Dimension::Work).copied(), Some(r_work - u_work));
        prop_assert_eq!(refund.get(&Dimension::Bytes).copied(), Some(r_bytes - u_bytes));
        prop_assert!(!ledger.is_open(&id));
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.reservation_count(), 1);

        // Closing again refunds nothing; held is zero and spent stays charged.
        prop_assert!(ledger.close(&id).unwrap().is_empty());
        for scope in &scopes {
            prop_assert_eq!(ledger.held(scope, Dimension::PeerSlots), 0);
            prop_assert_eq!(ledger.spent(scope, Dimension::PeerSlots), u_slots);
            prop_assert_eq!(
                ledger.available(scope, Dimension::PeerSlots),
                Some(cap_slots - u_slots)
            );
        }

        // Tombstone survives strictly before expires_at + grace, dropped at boundary.
        let prune_at = expires_at.saturating_add(grace);
        if prune_at > 0 {
            prop_assert_eq!(ledger.prune(prune_at - 1), 0);
            prop_assert_eq!(ledger.tombstone_count(), 1);
        }
        prop_assert_eq!(ledger.prune(prune_at), 1);
        prop_assert_eq!(ledger.reservation_count(), 0);
    }

    #[test]
    fn prop_scoped_ledger_rejects_invalid_scopes_and_expired_requests(
        now in 0_u64..=10_000,
        slack in 0_u64..=1_000,
    ) {
        let mut ledger = make_ledger("tenant-b", 100, 100, 100, 10);
        let v = make_vec(1, 1, 1);

        prop_assert_eq!(
            ledger.reserve([1; 32], v.clone(), vec![Scope::Node, Scope::Node], now + 10, now),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );
        prop_assert_eq!(
            ledger.reserve([2; 32], v.clone(), vec![Scope::Tenant("tenant-b".to_owned())], now + 10, now),
            Err(BudgetError::MissingNodeScope)
        );
        let expired_at = now.saturating_sub(slack);
        prop_assert_eq!(
            ledger.reserve([3; 32], v, vec![Scope::Node], expired_at, now),
            Err(BudgetError::Expired)
        );
        prop_assert_eq!(ledger.reservation_count(), 0);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 0);
    }

    #[test]
    fn prop_scoped_ledger_atomic_over_cap_and_auto_reclaim_expired(
        cap in 2_u64..=500,
        first_amt in 1_u64..=500,
        second_amt in 1_u64..=500,
    ) {
        let first_amt = first_amt.min(cap);
        let second_amt = second_amt.min(cap);
        prop_assume!(first_amt + second_amt > cap);

        let mut ledger = make_ledger("tenant-c", cap, cap, cap, 50);
        let scopes = vec![Scope::Node];

        ledger
            .reserve([10; 32], make_vec(first_amt, 1, 1), scopes.clone(), 100, 10)
            .unwrap();

        // While first reservation is live, second is refused atomically.
        prop_assert_eq!(
            ledger.reserve([11; 32], make_vec(second_amt, 1, 1), scopes.clone(), 200, 50),
            Err(BudgetError::OverCap(Scope::Node, Dimension::PeerSlots))
        );
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), first_amt);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 1);

        // Once first reservation expires at t=100, second auto-reclaims and succeeds.
        ledger
            .reserve([11; 32], make_vec(second_amt, 1, 1), scopes, 200, 100)
            .unwrap();
        prop_assert!(!ledger.is_open(&[10; 32]));
        prop_assert!(ledger.is_open(&[11; 32]));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), second_amt);
    }

    #[test]
    fn prop_scoped_ledger_record_use_outside_and_over_reservation(
        reserved_work in 0_u64..=500,
        extra in 1_u64..=100,
    ) {
        let mut ledger = make_ledger("tenant-d", 100, 1_000, 1_000, 10);
        let mut v = Vector::new();
        v.insert(Dimension::Work, reserved_work);
        let id = [22; 32];
        ledger.reserve(id, v, vec![Scope::Node], 100, 10).unwrap();

        let mut outside = Vector::new();
        outside.insert(Dimension::Bytes, 1);
        prop_assert_eq!(
            ledger.record_use(&id, &outside, 20),
            Err(BudgetError::OutsideReservation(Dimension::Bytes))
        );

        let mut over = Vector::new();
        over.insert(Dimension::Work, reserved_work + extra);
        prop_assert_eq!(
            ledger.record_use(&id, &over, 20),
            Err(BudgetError::OverReservation(Dimension::Work))
        );
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), reserved_work);
    }

    #[test]
    fn prop_child_allocator_depth_and_breadth_partition(
        parent_hops in 1_u64..=8,
        total_slots in 2_u64..=20,
        total_work in 10_u64..=2_000,
        child_a_slots in 0_u64..=5,
        child_a_work in 0_u64..=500,
        local_work in 0_u64..=500,
        deadline in 50_u64..=10_000,
    ) {
        let mut root_vec = Vector::new();
        root_vec.insert(Dimension::Hops, parent_hops);
        root_vec.insert(Dimension::PeerSlots, total_slots);
        root_vec.insert(Dimension::Work, total_work);
        let req_id = RequestId([9; 32]);
        let grant = Grant {
            request_id: req_id,
            vector: root_vec,
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);
        prop_assert_eq!(alloc.remaining_hops(), parent_hops);
        prop_assert!(alloc.can_forward(deadline - 1));
        prop_assert!(!alloc.can_forward(deadline));

        // Asking for >= parent_hops is refused as TooDeep.
        let mut too_deep = Vector::new();
        too_deep.insert(Dimension::Hops, parent_hops);
        prop_assert_eq!(
            alloc.allocate("peer-deep", too_deep, 0),
            Err(AllocError::TooDeep)
        );

        let mut child_vec = Vector::new();
        child_vec.insert(Dimension::Hops, parent_hops - 1);
        child_vec.insert(Dimension::PeerSlots, child_a_slots.min(total_slots - 1));
        child_vec.insert(Dimension::Work, child_a_work.min(total_work));

        let child_grant = alloc.allocate("peer-a", child_vec.clone(), 0).unwrap();
        prop_assert_eq!(child_grant.request_id, req_id);
        prop_assert_eq!(child_grant.deadline, deadline);
        prop_assert_eq!(child_grant.vector, child_vec.clone());

        // Idempotent retry returns exact grant; different vector returns ChildConflict.
        prop_assert_eq!(alloc.allocate("peer-a", child_vec.clone(), 0), Ok(child_grant));
        let mut conflict_vec = child_vec.clone();
        conflict_vec.insert(Dimension::Hops, 0);
        if conflict_vec != child_vec {
            prop_assert_eq!(
                alloc.allocate("peer-a", conflict_vec, 0),
                Err(AllocError::ChildConflict)
            );
        }

        let rem_work_before = alloc.remaining().get(&Dimension::Work).copied().unwrap_or(0);
        let local_charge = local_work.min(rem_work_before);
        let mut local_delta = Vector::new();
        local_delta.insert(Dimension::Work, local_charge);
        alloc.consume(&local_delta, 0).unwrap();

        let rem = alloc.remaining();
        let used_slots = child_vec.get(&Dimension::PeerSlots).copied().unwrap_or(0)
            + (alloc.children().len() as u64);
        prop_assert_eq!(rem.get(&Dimension::PeerSlots).copied(), Some(total_slots - used_slots));
        let used_work = child_vec.get(&Dimension::Work).copied().unwrap_or(0) + local_charge;
        prop_assert_eq!(rem.get(&Dimension::Work).copied(), Some(total_work - used_work));
        prop_assert_eq!(alloc.can_forward(0), (total_slots - used_slots) > 0);
    }

    #[test]
    fn prop_child_allocator_expiry_zero_hops_and_consume_guards(
        deadline in 0_u64..=1_000,
        past_offset in 0_u64..=1_000,
    ) {
        let mut v = Vector::new();
        v.insert(Dimension::Hops, 0);
        v.insert(Dimension::PeerSlots, 4);
        v.insert(Dimension::Work, 100);
        let mut alloc = ChildAllocator::new(Grant {
            request_id: RequestId([3; 32]),
            vector: v,
            deadline,
        });

        // Expired at deadline + past_offset.
        let expired_now = deadline.saturating_add(past_offset);
        prop_assert!(!alloc.can_forward(expired_now));
        prop_assert_eq!(
            alloc.allocate("peer-x", Vector::new(), expired_now),
            Err(AllocError::Expired)
        );
        prop_assert_eq!(
            alloc.consume(&Vector::new(), expired_now),
            Err(AllocError::Expired)
        );

        // Before deadline, 0 hops prevents forwarding and consume rejects Hops dimension.
        if deadline > 0 {
            prop_assert!(!alloc.can_forward(deadline - 1));
            prop_assert_eq!(
                alloc.allocate("peer-x", Vector::new(), deadline - 1),
                Err(AllocError::NoHopsLeft)
            );
            let mut bad_consume = Vector::new();
            bad_consume.insert(Dimension::Hops, 1);
            prop_assert_eq!(
                alloc.consume(&bad_consume, deadline - 1),
                Err(AllocError::OutsideGrant(Dimension::Hops))
            );
        }
    }
}
