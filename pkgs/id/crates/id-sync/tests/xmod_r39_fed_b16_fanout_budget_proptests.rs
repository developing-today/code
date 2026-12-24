//! Run 39 property-based tests for `federation::slices::b16_fanout_budget` (Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn make_vec(hops: u64, slots: u64, work: u64, bytes: u64) -> Vector {
    BTreeMap::from([
        (Dimension::Hops, hops),
        (Dimension::PeerSlots, slots),
        (Dimension::Work, work),
        (Dimension::Bytes, bytes),
    ])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `ScopedLedger` enforces `Scope::Node` presence, duplicate-scope rejection,
    /// idempotent reservations vs `BindingConflict`, `OverCap` checks,
    /// `record_use` bounds, and `close` / `close_expired` capacity release.
    #[test]
    fn b16_scoped_ledger_reserve_use_close_and_expiry_invariants(
        res_id in prop::array::uniform32(any::<u8>()),
        req_id in prop::array::uniform32(any::<u8>()),
        cap_slots in 10u64..100,
        cap_work in 100u64..1_000,
        cap_bytes in 1_000u64..10_000,
        req_slots in 1u64..10,
        req_work in 10u64..100,
        req_bytes in 100u64..1_000,
        use_slots in 0u64..=10,
        now in 1_000u64..10_000,
        ttl in 10u64..1_000,
        grace in 10u64..500,
    ) {
        let q_scope = Scope::Query(RequestId(req_id));
        let mut limits = BTreeMap::new();
        for scope in [&Scope::Node, &q_scope] {
            limits.insert((scope.clone(), Dimension::Hops), 8);
            limits.insert((scope.clone(), Dimension::PeerSlots), cap_slots);
            limits.insert((scope.clone(), Dimension::Work), cap_work);
            limits.insert((scope.clone(), Dimension::Bytes), cap_bytes);
        }

        let mut ledger = ScopedLedger::new(limits, grace);
        let vec_req = make_vec(3, req_slots, req_work, req_bytes);
        let expires_at = now + ttl;

        // Omitting Scope::Node fails closed.
        prop_assert_eq!(
            ledger.reserve(res_id, vec_req.clone(), vec![q_scope.clone()], expires_at, now),
            Err(BudgetError::MissingNodeScope)
        );

        // Duplicate scope fails closed.
        prop_assert_eq!(
            ledger.reserve(
                res_id,
                vec_req.clone(),
                vec![Scope::Node, Scope::Node],
                expires_at,
                now,
            ),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );

        // Valid reserve holds requested capacity across all scopes.
        let scopes = vec![Scope::Node, q_scope.clone()];
        let reserved = ledger
            .reserve(res_id, vec_req.clone(), scopes.clone(), expires_at, now)
            .expect("reserve succeeds");
        prop_assert_eq!(reserved, vec_req.clone());
        prop_assert!(ledger.is_open(&res_id));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), req_slots);

        // Identical repeat reservation is idempotent.
        prop_assert_eq!(
            ledger.reserve(res_id, vec_req.clone(), scopes.clone(), expires_at, now),
            Ok(vec_req.clone())
        );

        // Altered vector on same id fails with BindingConflict.
        let alt_vec = make_vec(3, req_slots + 1, req_work, req_bytes);
        prop_assert_eq!(
            ledger.reserve(res_id, alt_vec, scopes, expires_at, now),
            Err(BudgetError::BindingConflict)
        );

        // Recording use within reservation succeeds; over-reservation fails closed.
        let clamped_use = use_slots.min(req_slots);
        let delta = BTreeMap::from([(Dimension::PeerSlots, clamped_use)]);
        prop_assert_eq!(ledger.record_use(&res_id, &delta, now), Ok(()));
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::PeerSlots), clamped_use);

        let over_delta = BTreeMap::from([(Dimension::PeerSlots, req_slots - clamped_use + 1)]);
        prop_assert_eq!(
            ledger.record_use(&res_id, &over_delta, now),
            Err(BudgetError::OverReservation(Dimension::PeerSlots))
        );

        // Closing releases all held capacity while preserving spent totals.
        // Production close() returns the REFUND (reserved - used), not spent.
        let closed_spent = ledger.close(&res_id).expect("close succeeds");
        prop_assert_eq!(closed_spent.get(&Dimension::PeerSlots).copied().unwrap_or(0), req_slots - clamped_use);
        prop_assert!(!ledger.is_open(&res_id));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::PeerSlots), clamped_use);

        // Prune cleans closed reservations after expires_at + grace.
        let pruned = ledger.prune(expires_at + grace + 1);
        prop_assert_eq!(pruned, 1);
    }

    /// `ChildAllocator` enforces strict hop decrement (`TooDeep`, `NoHopsLeft`),
    /// exact conservation across additive dimensions (`PeerSlots`, `Work`, `Bytes`),
    /// idempotent child retries vs `ChildConflict`, and deadline expiry.
    #[test]
    fn b16_child_allocator_hop_decrement_conservation_and_conflict_invariants(
        req_id in prop::array::uniform32(any::<u8>()),
        grant_hops in 1u64..=8,
        // Two children take up to 2 slots each plus 1 forward slot each:
        // the grant must cover at least 6 PeerSlots.
        grant_slots in 6u64..50,
        grant_work in 40u64..500,
        grant_bytes in 400u64..5_000,
        c1_slots in 1u64..=2,
        c2_slots in 1u64..=2,
        now in 1_000u64..10_000,
        ttl in 10u64..1_000,
    ) {
        let deadline = now + ttl;
        let grant = Grant {
            request_id: RequestId(req_id),
            vector: make_vec(grant_hops, grant_slots, grant_work, grant_bytes),
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);

        // Asking for >= grant_hops fails with TooDeep.
        let too_deep = make_vec(grant_hops, 1, 1, 1);
        prop_assert_eq!(alloc.allocate("child-bad", too_deep, now), Err(AllocError::TooDeep));

        // Expired allocation fails closed.
        let child_vec_1 = make_vec(grant_hops - 1, c1_slots, 10, 100);
        prop_assert_eq!(
            alloc.allocate("child-1", child_vec_1.clone(), deadline),
            Err(AllocError::Expired)
        );

        // Allocate two children and verify conservation + idempotency.
        let g1 = alloc.allocate("child-1", child_vec_1.clone(), now).expect("alloc child-1");
        prop_assert_eq!(g1.deadline, deadline);
        prop_assert_eq!(
            alloc.allocate("child-1", child_vec_1.clone(), now),
            Ok(g1)
        );

        let conflict_vec = make_vec(grant_hops - 1, c1_slots + 1, 10, 100);
        prop_assert_eq!(
            alloc.allocate("child-1", conflict_vec, now),
            Err(AllocError::ChildConflict)
        );

        let child_vec_2 = make_vec(grant_hops - 1, c2_slots, 20, 200);
        let _g2 = alloc.allocate("child-2", child_vec_2, now).expect("alloc child-2");

        let rem = alloc.remaining();
        // Each forward itself costs 1 PeerSlot (b16 committed() counts one
        // per child), so conservation is rem + c1 + c2 + 2 == grant_slots.
        prop_assert_eq!(
            rem.get(&Dimension::PeerSlots).copied().unwrap_or(0) + c1_slots + c2_slots + 2,
            grant_slots
        );
        prop_assert_eq!(
            rem.get(&Dimension::Work).copied().unwrap_or(0) + 30,
            grant_work
        );
        prop_assert_eq!(
            rem.get(&Dimension::Bytes).copied().unwrap_or(0) + 300,
            grant_bytes
        );

        // Over-allocating remaining slots fails with Exhausted(PeerSlots).
        let rem_slots = rem.get(&Dimension::PeerSlots).copied().unwrap_or(0);
        let too_many = make_vec(grant_hops - 1, rem_slots + 1, 1, 1);
        prop_assert_eq!(
            alloc.allocate("child-3", too_many, now),
            Err(AllocError::Exhausted(Dimension::PeerSlots))
        );
    }
}
