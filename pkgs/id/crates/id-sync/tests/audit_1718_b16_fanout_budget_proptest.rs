//! Property-based tests for `id_sync::federation::slices::b16_fanout_budget`.
//!
//! Covers `ScopedLedger` atomic multi-scope reservation, idempotent retry,
//! `record_use` held-to-spent conservation, `close` refund semantics,
//! `close_expired` and `prune` tombstone lifecycle (including `u64::MAX`
//! grace safety), and `ChildAllocator` hop-depth and resource-partition
//! invariants.

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, ReservationId, Scope, ScopedLedger,
    Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn make_vec(entries: &[(Dimension, u64)]) -> Vector {
    let mut v = Vector::new();
    for &(dim, amt) in entries {
        v.insert(dim, amt);
    }
    v
}

proptest! {
    #[test]
    fn scoped_ledger_reserve_record_use_close_and_prune_conservation(
        res_id in arb_bytes32(),
        req_id in arb_bytes32(),
        work_cap in 10u64..10_000u64,
        bytes_cap in 10u64..10_000u64,
        work_frac in 0u64..=100u64,
        bytes_frac in 0u64..=100u64,
        use_frac in 0u64..=100u64,
        now in 0u64..1_000_000u64,
        ttl in 1u64..10_000u64,
        grace in 0u64..10_000u64,
    ) {
        let query_scope = Scope::Query(RequestId(req_id));
        let req_scope = Scope::Requester("alice".to_owned());
        let scopes = vec![query_scope.clone(), req_scope.clone(), Scope::Node];

        let mut limits = BTreeMap::new();
        for scope in &scopes {
            limits.insert((scope.clone(), Dimension::Work), work_cap);
            limits.insert((scope.clone(), Dimension::Bytes), bytes_cap);
        }

        let mut ledger = ScopedLedger::new(limits, grace);
        prop_assert_eq!(ledger.grace(), grace);
        prop_assert_eq!(ledger.reservation_count(), 0);
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 0);

        let work_want = work_cap * work_frac / 100;
        let bytes_want = bytes_cap * bytes_frac / 100;
        let vec_want = make_vec(&[(Dimension::Work, work_want), (Dimension::Bytes, bytes_want)]);
        let expires_at = now.saturating_add(ttl);

        // Initial reservation succeeds atomically across all scopes.
        prop_assert_eq!(
            ledger.reserve(res_id, vec_want.clone(), scopes.clone(), expires_at, now),
            Ok(vec_want.clone())
        );
        prop_assert!(ledger.is_open(&res_id));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
        prop_assert_eq!(ledger.reservation_count(), 1);

        for scope in &scopes {
            prop_assert_eq!(ledger.held(scope, Dimension::Work), work_want);
            prop_assert_eq!(ledger.spent(scope, Dimension::Work), 0);
            prop_assert_eq!(ledger.available(scope, Dimension::Work), Some(work_cap - work_want));
            prop_assert_eq!(ledger.held(scope, Dimension::Bytes), bytes_want);
            prop_assert_eq!(ledger.available(scope, Dimension::Bytes), Some(bytes_cap - bytes_want));
        }

        // Idempotent retry with identical binding does not mint extra held budget.
        prop_assert_eq!(
            ledger.reserve(res_id, vec_want.clone(), scopes.clone(), expires_at, now),
            Ok(vec_want)
        );
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), work_want);

        // Conflicting binding for same id is rejected.
        prop_assert_eq!(
            ledger.reserve(
                res_id,
                make_vec(&[(Dimension::Work, work_want)]),
                scopes.clone(),
                expires_at.saturating_add(1),
                now,
            ),
            Err(BudgetError::BindingConflict)
        );

        // Recording use moves exact amounts from held to spent.
        let work_use = work_want * use_frac / 100;
        let bytes_use = bytes_want * use_frac / 100;
        let delta = make_vec(&[(Dimension::Work, work_use), (Dimension::Bytes, bytes_use)]);
        prop_assert_eq!(ledger.record_use(&res_id, &delta, now), Ok(()));

        for scope in &scopes {
            prop_assert_eq!(ledger.held(scope, Dimension::Work), work_want - work_use);
            prop_assert_eq!(ledger.spent(scope, Dimension::Work), work_use);
            prop_assert_eq!(ledger.held(scope, Dimension::Bytes), bytes_want - bytes_use);
            prop_assert_eq!(ledger.spent(scope, Dimension::Bytes), bytes_use);
            prop_assert!(
                ledger.held(scope, Dimension::Work) + ledger.spent(scope, Dimension::Work) <= work_cap
            );
        }

        // Unreserved dimension and over-reservation fail without mutating state.
        let outside = make_vec(&[(Dimension::PeerSlots, 1)]);
        prop_assert_eq!(
            ledger.record_use(&res_id, &outside, now),
            Err(BudgetError::OutsideReservation(Dimension::PeerSlots))
        );
        let over = make_vec(&[(Dimension::Work, (work_want - work_use).saturating_add(1))]);
        prop_assert_eq!(
            ledger.record_use(&res_id, &over, now),
            Err(BudgetError::OverReservation(Dimension::Work))
        );

        // Closing refunds only unused held amounts; spent stays charged.
        let expected_refund = make_vec(&[
            (Dimension::Work, work_want - work_use),
            (Dimension::Bytes, bytes_want - bytes_use),
        ]);
        prop_assert_eq!(ledger.close(&res_id), Ok(expected_refund));
        prop_assert!(!ledger.is_open(&res_id));
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);

        // Second close refunds nothing; reopening or recording use fails with Closed.
        prop_assert_eq!(ledger.close(&res_id), Ok(Vector::new()));
        prop_assert_eq!(ledger.record_use(&res_id, &delta, now), Err(BudgetError::Closed));
        for scope in &scopes {
            prop_assert_eq!(ledger.held(scope, Dimension::Work), 0);
            prop_assert_eq!(ledger.spent(scope, Dimension::Work), work_use);
            prop_assert_eq!(ledger.available(scope, Dimension::Work), Some(work_cap - work_use));
        }

        // Prune retains tombstone before expiry + grace and drops it at expiry + grace.
        let prune_at = expires_at.saturating_add(grace);
        if prune_at > 0 {
            prop_assert_eq!(ledger.prune(prune_at - 1), 0);
            prop_assert_eq!(ledger.tombstone_count(), 1);
        }
        prop_assert_eq!(ledger.prune(prune_at), 1);
        prop_assert_eq!(ledger.reservation_count(), 0);
    }

    #[test]
    fn scoped_ledger_rejects_invalid_scopes_missing_limits_overcap_and_expiry(
        res_id in arb_bytes32(),
        cap in 1u64..1_000u64,
        now in 1u64..1_000_000u64,
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), cap);
        let mut ledger = ScopedLedger::new(limits, 60);

        let v_one = make_vec(&[(Dimension::Work, 1)]);

        // Duplicate scope rejected.
        prop_assert_eq!(
            ledger.reserve(res_id, v_one.clone(), vec![Scope::Node, Scope::Node], now + 10, now),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );

        // Missing Scope::Node rejected.
        prop_assert_eq!(
            ledger.reserve(
                res_id,
                v_one.clone(),
                vec![Scope::Tenant("t1".to_owned())],
                now + 10,
                now,
            ),
            Err(BudgetError::MissingNodeScope)
        );

        // Unconfigured dimension rejected with NoLimit.
        prop_assert_eq!(
            ledger.reserve(
                res_id,
                make_vec(&[(Dimension::Bytes, 1)]),
                vec![Scope::Node],
                now + 10,
                now,
            ),
            Err(BudgetError::NoLimit(Scope::Node, Dimension::Bytes))
        );

        // Already-expired reservation rejected.
        prop_assert_eq!(
            ledger.reserve(res_id, v_one, vec![Scope::Node], now, now),
            Err(BudgetError::Expired)
        );

        // Over-cap reservation rejected.
        prop_assert_eq!(
            ledger.reserve(
                res_id,
                make_vec(&[(Dimension::Work, cap + 1)]),
                vec![Scope::Node],
                now + 10,
                now,
            ),
            Err(BudgetError::OverCap(Scope::Node, Dimension::Work))
        );

        // Ledger remains untouched after all refusals.
        prop_assert_eq!(ledger.reservation_count(), 0);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.close(&res_id), Err(BudgetError::Unknown));
    }

    #[test]
    fn child_allocator_enforces_hop_decrement_partition_and_retry_invariants(
        req_id in arb_bytes32(),
        grant_hops in 1u64..16u64,
        grant_slots in 2u64..32u64,
        grant_work in 10u64..1_000u64,
        local_work_frac in 0u64..=50u64,
        child_work_frac in 0u64..=50u64,
        deadline in 10u64..1_000_000u64,
    ) {
        let now = deadline - 1;
        let grant = Grant {
            request_id: RequestId(req_id),
            vector: make_vec(&[
                (Dimension::Hops, grant_hops),
                (Dimension::PeerSlots, grant_slots),
                (Dimension::Work, grant_work),
            ]),
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant.clone());
        prop_assert_eq!(alloc.grant(), &grant);
        prop_assert_eq!(alloc.remaining_hops(), grant_hops);
        prop_assert!(alloc.can_forward(now));
        prop_assert!(!alloc.can_forward(deadline));

        // Local consume rejects Hops and expired timestamps.
        prop_assert_eq!(
            alloc.consume(&make_vec(&[(Dimension::Hops, 1)]), now),
            Err(AllocError::OutsideGrant(Dimension::Hops))
        );
        prop_assert_eq!(
            alloc.consume(&make_vec(&[(Dimension::Work, 1)]), deadline),
            Err(AllocError::Expired)
        );

        // Valid local consume reduces remaining work.
        let local_work = grant_work * local_work_frac / 100;
        prop_assert_eq!(
            alloc.consume(&make_vec(&[(Dimension::Work, local_work)]), now),
            Ok(())
        );
        prop_assert_eq!(
            alloc.remaining().get(&Dimension::Work).copied(),
            Some(grant_work - local_work)
        );

        // Child asking for >= grant_hops fails with TooDeep.
        let too_deep = make_vec(&[(Dimension::Hops, grant_hops), (Dimension::PeerSlots, 0)]);
        prop_assert_eq!(
            alloc.allocate("peer-deep", too_deep, now),
            Err(AllocError::TooDeep)
        );

        // Valid child allocation consumes 1 implicit forward slot + child_slots.
        let child_work = (grant_work - local_work) * child_work_frac / 100;
        let child_slots = (grant_slots - 1) / 2;
        let child_vec = make_vec(&[
            (Dimension::Hops, grant_hops - 1),
            (Dimension::PeerSlots, child_slots),
            (Dimension::Work, child_work),
        ]);
        let child_grant = match alloc.allocate("peer-a", child_vec.clone(), now) {
            Ok(g) => g,
            Err(err) => {
                prop_assert!(false, "expected child allocation to succeed, got {err:?}");
                return Ok(());
            }
        };
        prop_assert_eq!(child_grant.request_id, RequestId(req_id));
        prop_assert_eq!(child_grant.deadline, deadline);
        prop_assert_eq!(&child_grant.vector, &child_vec);
        prop_assert_eq!(alloc.children().len(), 1);

        // Remaining peer slots = grant_slots - (child_slots + 1).
        prop_assert_eq!(
            alloc.remaining().get(&Dimension::PeerSlots).copied(),
            Some(grant_slots - child_slots - 1)
        );
        prop_assert_eq!(
            alloc.remaining().get(&Dimension::Work).copied(),
            Some(grant_work - local_work - child_work)
        );

        // Idempotent retry for same child returns identical grant without double-charging.
        prop_assert_eq!(alloc.allocate("peer-a", child_vec, now), Ok(child_grant));
        prop_assert_eq!(
            alloc.remaining().get(&Dimension::PeerSlots).copied(),
            Some(grant_slots - child_slots - 1)
        );

        // Conflicting vector for same child fails with ChildConflict.
        let conflict_vec = make_vec(&[(Dimension::Hops, 0), (Dimension::Work, child_work + 1)]);
        prop_assert_eq!(
            alloc.allocate("peer-a", conflict_vec, now),
            Err(AllocError::ChildConflict)
        );
    }
}

#[test]
fn scoped_ledger_close_expired_reclaims_headroom_and_handles_u64_max_grace() {
    let mut limits = BTreeMap::new();
    limits.insert((Scope::Node, Dimension::Work), 100);
    let mut ledger = ScopedLedger::new(limits, u64::MAX);

    let id1: ReservationId = [1u8; 32];
    let id2: ReservationId = [2u8; 32];
    let full = make_vec(&[(Dimension::Work, 100)]);

    assert_eq!(
        ledger.reserve(id1, full.clone(), vec![Scope::Node], 50, 10),
        Ok(full.clone())
    );
    // At t=50, id1 is expired so reserving id2 reclaims id1 automatically.
    assert_eq!(
        ledger.reserve(id2, full.clone(), vec![Scope::Node], 100, 50),
        Ok(full)
    );
    assert!(!ledger.is_open(&id1));
    assert!(ledger.is_open(&id2));
    // u64::MAX grace does not panic on prune.
    assert_eq!(ledger.prune(u64::MAX - 1), 0);
}

#[test]
fn child_allocator_with_zero_hops_refuses_forward() {
    let grant = Grant {
        request_id: RequestId([9u8; 32]),
        vector: make_vec(&[(Dimension::Hops, 0), (Dimension::PeerSlots, 4)]),
        deadline: 100,
    };
    let mut alloc = ChildAllocator::new(grant);
    assert!(!alloc.can_forward(50));
    assert_eq!(
        alloc.allocate("peer-x", make_vec(&[(Dimension::PeerSlots, 0)]), 50),
        Err(AllocError::NoHopsLeft)
    );
}

// ---- fix-forward r11 content-compare union (published/id-sync-audit-1718-b16-fanout-budget-v1) ----
// Assertions unique to this generation, composed onto the generation
// already on main; main's items above are untouched. Provenance:
// run-2026-12-22-aggregate/compare_cc_r11.json + analyze_cc_r11.json.

#[test]
fn scoped_ledger_close_expired_reclaims_headroom_and_handles_u64_max_grace_cc11() {
    let mut limits = BTreeMap::new();
    limits.insert((Scope::Node, Dimension::Work), 100);
    let mut ledger = ScopedLedger::new(limits, u64::MAX);

    let id1: ReservationId = [1u8; 32];
    let id2: ReservationId = [2u8; 32];
    let full = make_vec(&[(Dimension::Work, 100)]);

    assert_eq!(
        ledger.reserve(id1, full.clone(), vec![Scope::Node], 50, 10),
        Ok(full.clone())
    );
    // At t=50, id1 is expired so reserving id2 reclaims id1 automatically.
    assert_eq!(
        ledger.reserve(id2, full.clone(), vec![Scope::Node], 100, 50),
        Ok(full)
    );
    assert!(!ledger.is_open(&id1));
    assert!(ledger.is_open(&id2));
    // u64::MAX grace does not panic on prune.
    assert_eq!(ledger.prune(u64::MAX - 1), 0);
}
