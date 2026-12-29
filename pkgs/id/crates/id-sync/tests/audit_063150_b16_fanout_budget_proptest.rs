//! Property-based tests for `federation::slices::b16_fanout_budget` scoped reservation ledger,
//! atomic accounting invariants, tombstone lifecycle, and child grant allocator conservation.
//!
//! Run 170 audit batch (`id-sync-audit-063150-b16-fanout-budget-v1`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn work_vec(amount: u64) -> Vector {
    let mut v = Vector::new();
    v.insert(Dimension::Work, amount);
    v
}

proptest! {
    #[test]
    fn prop_scoped_ledger_atomic_reserve_record_close_conservation(
        cap in 1u64..10_000,
        want in 0u64..12_000,
        use_amt in 0u64..12_000,
        id in any::<[u8; 32]>(),
        req_id in any::<[u8; 32]>(),
        now in 0u64..1_000,
        ttl in 1u64..1_000,
        grace in 1u64..500,
    ) {
        let query_scope = Scope::Query(RequestId(req_id));
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), cap);
        limits.insert((query_scope.clone(), Dimension::Work), cap);
        let mut ledger = ScopedLedger::new(limits, grace);
        let scopes = vec![Scope::Node, query_scope.clone()];
        let expires_at = now + ttl;
        let vec = work_vec(want);

        if want <= cap {
            let reserved = ledger
                .reserve(id, vec.clone(), scopes.clone(), expires_at, now)
                .unwrap();
            prop_assert_eq!(reserved, vec.clone());
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want);
            prop_assert_eq!(ledger.held(&query_scope, Dimension::Work), want);
            prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);
            prop_assert_eq!(
                ledger.available(&Scope::Node, Dimension::Work),
                Some(cap - want)
            );
            prop_assert_eq!(ledger.open_reservation_count(), 1);
            prop_assert!(ledger.is_open(&id));

            // Idempotent retry returns the same vector without double-reserving
            let retry = ledger
                .reserve(id, vec.clone(), scopes, expires_at, now)
                .unwrap();
            prop_assert_eq!(retry, vec);
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want);

            let delta = work_vec(use_amt);
            let actual_used = if use_amt <= want {
                prop_assert_eq!(ledger.record_use(&id, &delta, now), Ok(()));
                prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want - use_amt);
                prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), use_amt);
                prop_assert_eq!(ledger.spent(&query_scope, Dimension::Work), use_amt);
                use_amt
            } else {
                prop_assert_eq!(
                    ledger.record_use(&id, &delta, now),
                    Err(BudgetError::OverReservation(Dimension::Work))
                );
                prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want);
                prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);
                0
            };

            let refund = ledger.close(&id).unwrap();
            prop_assert_eq!(
                refund.get(&Dimension::Work).copied().unwrap_or(0),
                want - actual_used
            );
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
            prop_assert_eq!(ledger.held(&query_scope, Dimension::Work), 0);
            prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), actual_used);
            prop_assert_eq!(ledger.open_reservation_count(), 0);
            prop_assert_eq!(ledger.tombstone_count(), 1);
            prop_assert!(!ledger.is_open(&id));

            // Closing an already-closed reservation refunds nothing
            let second_refund = ledger.close(&id).unwrap();
            prop_assert!(second_refund.is_empty());
        } else {
            prop_assert!(matches!(
                ledger.reserve(id, vec, scopes, expires_at, now),
                Err(BudgetError::OverCap(_, Dimension::Work))
            ));
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
            prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);
            prop_assert_eq!(ledger.reservation_count(), 0);
        }
    }

    #[test]
    fn prop_scoped_ledger_rejects_duplicate_and_missing_node_scopes(
        id in any::<[u8; 32]>(),
        tenant in "[a-z]{1,8}",
        want in 1u64..100,
        now in 0u64..100,
        ttl in 1u64..100,
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), 1_000);
        limits.insert((Scope::Tenant(tenant.clone()), Dimension::Work), 1_000);
        let mut ledger = ScopedLedger::new(limits, 10);

        let missing_node = ledger.reserve(
            id,
            work_vec(want),
            vec![Scope::Tenant(tenant.clone())],
            now + ttl,
            now,
        );
        prop_assert_eq!(missing_node, Err(BudgetError::MissingNodeScope));
        prop_assert_eq!(ledger.reservation_count(), 0);

        let dup = ledger.reserve(
            id,
            work_vec(want),
            vec![
                Scope::Node,
                Scope::Tenant(tenant.clone()),
                Scope::Tenant(tenant.clone()),
            ],
            now + ttl,
            now,
        );
        prop_assert_eq!(dup, Err(BudgetError::DuplicateScope(Scope::Tenant(tenant))));
        prop_assert_eq!(ledger.reservation_count(), 0);
    }

    #[test]
    fn prop_scoped_ledger_tombstone_expiry_and_prune_boundaries(
        id in any::<[u8; 32]>(),
        cap in 1u64..1_000,
        want in 1u64..1_000,
        expires_at in 10u64..10_000,
        grace in 1u64..5_000,
    ) {
        prop_assume!(want <= cap);
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), cap);
        let mut ledger = ScopedLedger::new(limits, grace);
        prop_assert_eq!(ledger.grace(), grace);

        ledger
            .reserve(id, work_vec(want), vec![Scope::Node], expires_at, expires_at - 1)
            .unwrap();

        // Not yet expired
        prop_assert!(ledger.close_expired(expires_at - 1).is_empty());
        // Open reservations are never pruned even past expires_at + grace
        prop_assert_eq!(ledger.prune(expires_at.saturating_add(grace)), 0);
        prop_assert!(ledger.is_open(&id));

        // At expires_at, close_expired closes and refunds held amount
        let closed = ledger.close_expired(expires_at);
        prop_assert_eq!(closed, vec![id]);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);

        // Tombstone blocks reopening with same binding and flags conflict on different binding
        prop_assert_eq!(
            ledger.reserve(id, work_vec(want), vec![Scope::Node], expires_at, expires_at - 1),
            Err(BudgetError::Closed)
        );
        prop_assert_eq!(
            ledger.reserve(id, work_vec(want), vec![Scope::Node], expires_at + 1, expires_at - 1),
            Err(BudgetError::BindingConflict)
        );

        // Prune boundary: retained at expires_at + grace - 1, dropped at expires_at + grace
        prop_assert_eq!(ledger.prune(expires_at + grace - 1), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.prune(expires_at + grace), 1);
        prop_assert_eq!(ledger.reservation_count(), 0);
    }

    #[test]
    fn prop_child_allocator_hop_monotonicity_and_slot_conservation(
        req_id in any::<[u8; 32]>(),
        grant_hops in 0u64..8,
        grant_slots in 0u64..20,
        grant_work in 0u64..1_000,
        deadline in 10u64..1_000,
        child_hops in 0u64..8,
        child_slots in 0u64..10,
        child_work in 0u64..500,
    ) {
        let mut gvec = Vector::new();
        gvec.insert(Dimension::Hops, grant_hops);
        gvec.insert(Dimension::PeerSlots, grant_slots);
        gvec.insert(Dimension::Work, grant_work);
        let grant = Grant {
            request_id: RequestId(req_id),
            vector: gvec,
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);

        prop_assert_eq!(alloc.remaining_hops(), grant_hops);
        prop_assert!(!alloc.can_forward(deadline));
        prop_assert_eq!(
            alloc.can_forward(deadline - 1),
            grant_hops > 0 && grant_slots > 0
        );

        let mut cvec = Vector::new();
        cvec.insert(Dimension::Hops, child_hops);
        cvec.insert(Dimension::PeerSlots, child_slots);
        cvec.insert(Dimension::Work, child_work);

        let res = alloc.allocate("peer-a", cvec.clone(), deadline - 1);
        if grant_hops == 0 {
            prop_assert_eq!(res, Err(AllocError::NoHopsLeft));
            prop_assert!(alloc.children().is_empty());
        } else if child_hops >= grant_hops {
            prop_assert_eq!(res, Err(AllocError::TooDeep));
            prop_assert!(alloc.children().is_empty());
        } else if child_slots + 1 > grant_slots {
            prop_assert_eq!(res, Err(AllocError::Exhausted(Dimension::PeerSlots)));
            prop_assert!(alloc.children().is_empty());
        } else if child_work > grant_work {
            prop_assert_eq!(res, Err(AllocError::Exhausted(Dimension::Work)));
            prop_assert!(alloc.children().is_empty());
        } else {
            let child_grant = res.unwrap();
            prop_assert_eq!(child_grant.request_id, RequestId(req_id));
            prop_assert_eq!(child_grant.deadline, deadline);
            prop_assert_eq!(child_grant.vector, cvec.clone());

            let rem = alloc.remaining();
            prop_assert_eq!(
                rem.get(&Dimension::PeerSlots).copied().unwrap_or(0),
                grant_slots - (child_slots + 1)
            );
            prop_assert_eq!(
                rem.get(&Dimension::Work).copied().unwrap_or(0),
                grant_work - child_work
            );
            // Retry with exact same allocation is idempotent
            prop_assert_eq!(alloc.allocate("peer-a", cvec, deadline - 1), Ok(child_grant));
        }
    }

    #[test]
    fn prop_child_allocator_consume_and_conflict_invariants(
        req_id in any::<[u8; 32]>(),
        grant_slots in 2u64..20,
        grant_work in 10u64..1_000,
        local_work in 0u64..1_200,
        deadline in 10u64..1_000,
    ) {
        let mut gvec = Vector::new();
        gvec.insert(Dimension::Hops, 3);
        gvec.insert(Dimension::PeerSlots, grant_slots);
        gvec.insert(Dimension::Work, grant_work);
        let mut alloc = ChildAllocator::new(Grant {
            request_id: RequestId(req_id),
            vector: gvec,
            deadline,
        });

        // Consuming Hops is always OutsideGrant
        let mut hop_delta = Vector::new();
        hop_delta.insert(Dimension::Hops, 1);
        prop_assert_eq!(
            alloc.consume(&hop_delta, deadline - 1),
            Err(AllocError::OutsideGrant(Dimension::Hops))
        );

        // Consuming at or after deadline is Expired
        prop_assert_eq!(
            alloc.consume(&work_vec(1), deadline),
            Err(AllocError::Expired)
        );

        // Local consumption respects remaining Work
        let before = alloc.remaining();
        let consume_res = alloc.consume(&work_vec(local_work), deadline - 1);
        if local_work <= grant_work {
            prop_assert_eq!(consume_res, Ok(()));
            prop_assert_eq!(
                alloc.remaining().get(&Dimension::Work).copied().unwrap_or(0),
                grant_work - local_work
            );
        } else {
            prop_assert_eq!(consume_res, Err(AllocError::Exhausted(Dimension::Work)));
            prop_assert_eq!(alloc.remaining(), before);
        }

        // Allocating a child then re-allocating with a different vector is ChildConflict
        let mut c1 = Vector::new();
        c1.insert(Dimension::Hops, 1);
        c1.insert(Dimension::PeerSlots, 0);
        c1.insert(Dimension::Work, 0);
        alloc.allocate("peer-x", c1, deadline - 1).unwrap();

        let rem_after = alloc.remaining();
        let mut c2 = Vector::new();
        c2.insert(Dimension::Hops, 2);
        c2.insert(Dimension::PeerSlots, 0);
        c2.insert(Dimension::Work, 0);
        prop_assert_eq!(
            alloc.allocate("peer-x", c2, deadline - 1),
            Err(AllocError::ChildConflict)
        );
        prop_assert_eq!(alloc.remaining(), rem_after);
    }
}
