//! Property-based tests for `federation::slices::b16_fanout_budget`
//! (Run 148 audit, Refs #10263, #9106, #4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[allow(dead_code)]
#[path = "../src/federation/slices/b20_request_identity.rs"]
mod b20_request_identity;

#[allow(dead_code)]
#[path = "../src/federation/slices/b16_fanout_budget.rs"]
mod b16_fanout_budget;

use std::collections::BTreeMap;

use b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use b20_request_identity::RequestId;
use proptest::prelude::*;

fn vec_of(pairs: &[(Dimension, u64)]) -> Vector {
    pairs.iter().copied().collect()
}

proptest! {
    #[test]
    fn scoped_ledger_enforces_node_scope_no_duplicates_and_atomic_caps(
        cap_node in 1_u64..100,
        cap_tenant in 1_u64..100,
        excess in 1_u64..50,
        id in any::<[u8; 32]>(),
    ) {
        let tenant = Scope::Tenant("t1".to_owned());
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), cap_node);
        limits.insert((tenant.clone(), Dimension::Work), cap_tenant);
        let mut ledger = ScopedLedger::new(limits, 30);

        let want = vec_of(&[(Dimension::Work, 1)]);

        // Missing Scope::Node fails without mutating ledger.
        prop_assert_eq!(
            ledger.reserve(id, want.clone(), vec![tenant.clone()], 100, 10),
            Err(BudgetError::MissingNodeScope)
        );

        // Duplicate scope fails without mutating ledger.
        prop_assert_eq!(
            ledger.reserve(id, want.clone(), vec![Scope::Node, Scope::Node], 100, 10),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );

        // Unconfigured dimension fails with NoLimit.
        prop_assert_eq!(
            ledger.reserve(
                id,
                vec_of(&[(Dimension::Bytes, 1)]),
                vec![Scope::Node],
                100,
                10
            ),
            Err(BudgetError::NoLimit(Scope::Node, Dimension::Bytes))
        );

        // Over-cap on either scope fails atomically with nothing held.
        let over = cap_node.min(cap_tenant) + excess;
        let res = ledger.reserve(
            id,
            vec_of(&[(Dimension::Work, over)]),
            vec![tenant.clone(), Scope::Node],
            100,
            10,
        );
        prop_assert!(matches!(res, Err(BudgetError::OverCap(_, Dimension::Work))));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.held(&tenant, Dimension::Work), 0);
        prop_assert_eq!(ledger.reservation_count(), 0);
    }

    #[test]
    fn scoped_ledger_retry_idempotency_use_conservation_and_close_refund(
        cap in 10_u64..200,
        want in 1_u64..10,
        use_a in 0_u64..10,
        id in any::<[u8; 32]>(),
    ) {
        let want = want.min(cap);
        let use_a = use_a.min(want);
        let tenant = Scope::Tenant("acme".to_owned());
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), cap);
        limits.insert((tenant.clone(), Dimension::Work), cap);
        let mut ledger = ScopedLedger::new(limits, 50);

        let v = vec_of(&[(Dimension::Work, want)]);
        let scopes = vec![Scope::Node, tenant.clone()];
        prop_assert_eq!(ledger.reserve(id, v.clone(), scopes.clone(), 100, 10), Ok(v.clone()));
        // Exact retry is idempotent and does not double-charge held.
        prop_assert_eq!(ledger.reserve(id, v.clone(), scopes.clone(), 100, 15), Ok(v));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want);

        // Different expiry under same id is BindingConflict.
        prop_assert_eq!(
            ledger.reserve(id, vec_of(&[(Dimension::Work, want)]), scopes, 101, 15),
            Err(BudgetError::BindingConflict)
        );

        // Unreserved dimension or over-reservation use is refused.
        prop_assert_eq!(
            ledger.record_use(&id, &vec_of(&[(Dimension::Bytes, 1)]), 20),
            Err(BudgetError::OutsideReservation(Dimension::Bytes))
        );
        prop_assert_eq!(
            ledger.record_use(&id, &vec_of(&[(Dimension::Work, want + 1)]), 20),
            Err(BudgetError::OverReservation(Dimension::Work))
        );

        // Recording use transfers held -> spent across every scope.
        prop_assert_eq!(
            ledger.record_use(&id, &vec_of(&[(Dimension::Work, use_a)]), 25),
            Ok(())
        );
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want - use_a);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), use_a);
        prop_assert_eq!(ledger.held(&tenant, Dimension::Work), want - use_a);
        prop_assert_eq!(ledger.spent(&tenant, Dimension::Work), use_a);

        // Close refunds exact unused held; spent stays charged.
        let refund = ledger.close(&id).unwrap();
        prop_assert_eq!(refund.get(&Dimension::Work).copied(), Some(want - use_a));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), use_a);
        prop_assert_eq!(ledger.available(&Scope::Node, Dimension::Work), Some(cap - use_a));
    }

    #[test]
    fn scoped_ledger_tombstone_prevents_reopen_until_grace_prune(
        expires_at in 50_u64..1_000,
        grace in 1_u64..200,
        id in any::<[u8; 32]>(),
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::PeerSlots), 10);
        let mut ledger = ScopedLedger::new(limits, grace);
        let v = vec_of(&[(Dimension::PeerSlots, 2)]);

        prop_assert!(ledger.reserve(id, v.clone(), vec![Scope::Node], expires_at, 10).is_ok());
        prop_assert!(ledger.is_open(&id));
        prop_assert!(ledger.close(&id).is_ok());
        prop_assert!(!ledger.is_open(&id));
        prop_assert_eq!(ledger.tombstone_count(), 1);

        // Second close is idempotent and returns empty Vector.
        prop_assert_eq!(ledger.close(&id), Ok(Vector::new()));
        // Closed reservation rejects retry and record_use.
        prop_assert_eq!(
            ledger.reserve(id, v.clone(), vec![Scope::Node], expires_at, 20),
            Err(BudgetError::Closed)
        );
        prop_assert_eq!(
            ledger.record_use(&id, &vec_of(&[(Dimension::PeerSlots, 1)]), 20),
            Err(BudgetError::Closed)
        );

        // Before expires_at + grace, prune retains the tombstone.
        prop_assert_eq!(ledger.prune(expires_at + grace - 1), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);

        // At expires_at + grace, prune drops the tombstone.
        prop_assert_eq!(ledger.prune(expires_at + grace), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
        prop_assert_eq!(ledger.reservation_count(), 0);
    }

    #[test]
    fn child_allocator_enforces_hop_decrement_and_peer_slot_partitioning(
        hops in 1_u64..=6,
        slots in 1_u64..=12,
        work in 10_u64..=200,
        req_bytes in any::<[u8; 32]>(),
    ) {
        let grant = Grant {
            request_id: RequestId(req_bytes),
            vector: vec_of(&[
                (Dimension::Hops, hops),
                (Dimension::PeerSlots, slots),
                (Dimension::Work, work),
            ]),
            deadline: 500,
        };
        let mut alloc = ChildAllocator::new(grant);
        prop_assert_eq!(alloc.remaining_hops(), hops);
        prop_assert!(alloc.can_forward(100));

        // Requesting >= grant hops is TooDeep.
        prop_assert_eq!(
            alloc.allocate(
                "too-deep",
                vec_of(&[(Dimension::Hops, hops), (Dimension::PeerSlots, 0)]),
                100
            ),
            Err(AllocError::TooDeep)
        );

        // Allocate valid child with hops - 1 and 0 extra peer slots (costs 1 forward slot).
        let child_vec = vec_of(&[
            (Dimension::Hops, hops - 1),
            (Dimension::PeerSlots, 0),
            (Dimension::Work, 1),
        ]);
        let child_grant = alloc.allocate("peer-1", child_vec.clone(), 100).unwrap();
        prop_assert_eq!(child_grant.request_id, RequestId(req_bytes));
        prop_assert_eq!(child_grant.deadline, 500);
        prop_assert_eq!(child_grant.vector, child_vec);

        let rem = alloc.remaining();
        prop_assert_eq!(rem.get(&Dimension::PeerSlots).copied(), Some(slots - 1));
        prop_assert_eq!(rem.get(&Dimension::Work).copied(), Some(work - 1));
        prop_assert_eq!(alloc.children().len(), 1);
    }

    #[test]
    fn child_allocator_retry_conflict_local_consume_and_expiry(
        deadline in 50_u64..1_000,
        work in 5_u64..100,
        local_use in 1_u64..5,
    ) {
        let grant = Grant {
            request_id: RequestId([9_u8; 32]),
            vector: vec_of(&[
                (Dimension::Hops, 2),
                (Dimension::PeerSlots, 2),
                (Dimension::Work, work),
            ]),
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);

        let c_vec = vec_of(&[(Dimension::Hops, 1), (Dimension::Work, 1)]);
        let g1 = alloc.allocate("p1", c_vec.clone(), 10).unwrap();
        // Exact retry returns identical grant.
        prop_assert_eq!(alloc.allocate("p1", c_vec, 10), Ok(g1));
        // Different vector for same child is ChildConflict.
        prop_assert_eq!(
            alloc.allocate("p1", vec_of(&[(Dimension::Hops, 0), (Dimension::Work, 1)]), 10),
            Err(AllocError::ChildConflict)
        );

        // Consuming Hops locally is OutsideGrant; over-budget is Exhausted.
        prop_assert_eq!(
            alloc.consume(&vec_of(&[(Dimension::Hops, 1)]), 10),
            Err(AllocError::OutsideGrant(Dimension::Hops))
        );
        prop_assert_eq!(
            alloc.consume(&vec_of(&[(Dimension::Work, work)]), 10),
            Err(AllocError::Exhausted(Dimension::Work))
        );
        prop_assert_eq!(alloc.consume(&vec_of(&[(Dimension::Work, local_use)]), 10), Ok(()));

        // At deadline, can_forward is false and both allocate/consume return Expired.
        prop_assert!(!alloc.can_forward(deadline));
        prop_assert_eq!(
            alloc.allocate("p2", vec_of(&[(Dimension::Hops, 0)]), deadline),
            Err(AllocError::Expired)
        );
        prop_assert_eq!(
            alloc.consume(&vec_of(&[(Dimension::Work, 0)]), deadline),
            Err(AllocError::Expired)
        );
    }
}
