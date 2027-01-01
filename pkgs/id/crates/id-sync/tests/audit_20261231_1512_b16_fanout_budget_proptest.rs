//! Property-based tests for `b16_fanout_budget` atomic multi-scope
//! `ScopedLedger` reservations, monotonic `spent` / refund invariants,
//! tombstone grace pruning, and `ChildAllocator` hop/breadth partitioning.
//!
//! Refs #4406, #25105.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn make_vec(entries: &[(Dimension, u64)]) -> Vector {
    entries.iter().copied().collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `ScopedLedger::reserve` enforces scope uniqueness, mandatory `Scope::Node`,
    /// configured limits, atomic cap checks (refusal leaves state unchanged),
    /// expiry, and idempotent retry vs `BindingConflict`.
    #[test]
    fn scoped_ledger_reserve_enforces_scope_validation_caps_and_atomicity(
        id in any::<[u8; 32]>(),
        node_cap in 10u64..100,
        tenant_cap in 5u64..50,
        now in 10u64..10_000,
        ttl in 10u64..500,
    ) {
        let tenant = Scope::Tenant("t1".to_owned());
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), node_cap);
        limits.insert((tenant.clone(), Dimension::Work), tenant_cap);
        let mut ledger = ScopedLedger::new(limits, 30);
        let expires_at = now + ttl;

        let ok_amt = node_cap.min(tenant_cap);
        let ok_vec = make_vec(&[(Dimension::Work, ok_amt)]);

        // Duplicate scope -> DuplicateScope.
        prop_assert_eq!(
            ledger.reserve(id, ok_vec.clone(), vec![Scope::Node, Scope::Node], expires_at, now),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );

        // Missing Scope::Node -> MissingNodeScope.
        prop_assert_eq!(
            ledger.reserve(id, ok_vec.clone(), vec![tenant.clone()], expires_at, now),
            Err(BudgetError::MissingNodeScope)
        );

        // Unconfigured dimension -> NoLimit.
        prop_assert_eq!(
            ledger.reserve(
                id,
                make_vec(&[(Dimension::Bytes, 1)]),
                vec![Scope::Node],
                expires_at,
                now
            ),
            Err(BudgetError::NoLimit(Scope::Node, Dimension::Bytes))
        );

        // Over tenant cap -> OverCap and atomic (Scope::Node held stays 0).
        let over_vec = make_vec(&[(Dimension::Work, tenant_cap + 1)]);
        prop_assert!(matches!(
            ledger.reserve(id, over_vec, vec![Scope::Node, tenant.clone()], expires_at, now),
            Err(BudgetError::OverCap(_, Dimension::Work))
        ));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.held(&tenant, Dimension::Work), 0);

        // Expired -> Expired.
        prop_assert_eq!(
            ledger.reserve(id, ok_vec.clone(), vec![Scope::Node, tenant.clone()], expires_at, expires_at),
            Err(BudgetError::Expired)
        );

        // Valid reserve succeeds; identical retry is idempotent; altered vector is BindingConflict.
        prop_assert_eq!(
            ledger.reserve(id, ok_vec.clone(), vec![Scope::Node, tenant.clone()], expires_at, now),
            Ok(ok_vec.clone())
        );
        prop_assert_eq!(
            ledger.reserve(id, ok_vec, vec![Scope::Node, tenant.clone()], expires_at, now + 1),
            Ok(make_vec(&[(Dimension::Work, ok_amt)]))
        );
        prop_assert_eq!(
            ledger.reserve(
                id,
                make_vec(&[(Dimension::Work, ok_amt.saturating_sub(1))]),
                vec![Scope::Node, tenant],
                expires_at,
                now + 1
            ),
            Err(BudgetError::BindingConflict)
        );
    }

    /// `record_use` moves amounts from `held` to `spent` monotonically across all
    /// scopes, rejects outside/over-reservation deltas, and `close` refunds only
    /// unused `held` while leaving `spent` permanently charged.
    #[test]
    fn scoped_ledger_record_use_and_close_refunds_only_unused_held(
        id in any::<[u8; 32]>(),
        reserved in 10u64..200,
        used_frac in 0u64..=10,
        now in 10u64..10_000,
    ) {
        let cap = reserved + 50;
        let used = (reserved * used_frac) / 10;
        let tenant = Scope::Tenant("t1".to_owned());
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), cap);
        limits.insert((tenant.clone(), Dimension::Work), cap);
        let mut ledger = ScopedLedger::new(limits, 30);

        let scopes = vec![Scope::Node, tenant.clone()];
        let vec = make_vec(&[(Dimension::Work, reserved)]);
        ledger.reserve(id, vec, scopes.clone(), now + 100, now).unwrap();

        // Unreserved dimension -> OutsideReservation.
        prop_assert_eq!(
            ledger.record_use(&id, &make_vec(&[(Dimension::Bytes, 1)]), now + 1),
            Err(BudgetError::OutsideReservation(Dimension::Bytes))
        );
        // Exceeding reserved -> OverReservation.
        prop_assert_eq!(
            ledger.record_use(&id, &make_vec(&[(Dimension::Work, reserved + 1)]), now + 1),
            Err(BudgetError::OverReservation(Dimension::Work))
        );

        // Record valid partial use.
        prop_assert_eq!(
            ledger.record_use(&id, &make_vec(&[(Dimension::Work, used)]), now + 2),
            Ok(())
        );
        for s in &scopes {
            prop_assert_eq!(ledger.held(s, Dimension::Work), reserved - used);
            prop_assert_eq!(ledger.spent(s, Dimension::Work), used);
            prop_assert!(ledger.held(s, Dimension::Work) + ledger.spent(s, Dimension::Work) <= cap);
        }

        // Close refunds exactly (reserved - used), leaving spent untouched.
        let refund = ledger.close(&id).unwrap();
        prop_assert_eq!(refund.get(&Dimension::Work).copied(), Some(reserved - used));
        prop_assert_eq!(ledger.close(&id), Ok(Vector::new())); // idempotent second close
        for s in &scopes {
            prop_assert_eq!(ledger.held(s, Dimension::Work), 0);
            prop_assert_eq!(ledger.spent(s, Dimension::Work), used);
            prop_assert_eq!(ledger.available(s, Dimension::Work), Some(cap - used));
        }
    }

    /// Closed reservations leave tombstones that block reopening until `prune`
    /// runs at `expires_at + grace`, while open reservations are never pruned.
    #[test]
    fn scoped_ledger_tombstone_blocks_reopen_until_prune_after_grace(
        id_closed in any::<[u8; 32]>(),
        id_open in any::<[u8; 32]>(),
        now in 10u64..10_000,
        ttl in 10u64..200,
        grace in 5u64..100,
    ) {
        prop_assume!(id_closed != id_open);
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::PeerSlots), 20);
        let mut ledger = ScopedLedger::new(limits, grace);
        let expires_at = now + ttl;
        let vec = make_vec(&[(Dimension::PeerSlots, 2)]);

        ledger.reserve(id_closed, vec.clone(), vec![Scope::Node], expires_at, now).unwrap();
        ledger.reserve(id_open, vec.clone(), vec![Scope::Node], expires_at, now).unwrap();
        ledger.close(&id_closed).unwrap();

        prop_assert!(!ledger.is_open(&id_closed));
        prop_assert!(ledger.is_open(&id_open));
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.open_reservation_count(), 1);

        // Reopening a closed id fails with Closed.
        prop_assert_eq!(
            ledger.reserve(id_closed, vec, vec![Scope::Node], expires_at, now + 1),
            Err(BudgetError::Closed)
        );

        // Before expires_at + grace: prune drops nothing.
        prop_assert_eq!(ledger.prune(expires_at + grace - 1), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);

        // At expires_at + grace: closed tombstone is pruned, open reservation remains.
        prop_assert_eq!(ledger.prune(expires_at + grace), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
        prop_assert_eq!(ledger.open_reservation_count(), 1);
    }

    /// `ChildAllocator` enforces hop decrement (`child_hops < grant_hops`),
    /// charges +1 `PeerSlots` per forward, preserves exact conservation across
    /// carried non-hop dimensions, and handles idempotent retries vs `ChildConflict`.
    #[test]
    fn child_allocator_enforces_hop_decrement_breadth_partition_and_retries(
        req_bytes in any::<[u8; 32]>(),
        grant_hops in 1u64..8,
        total_slots in 3u64..20,
        total_work in 20u64..200,
        child1_slots in 0u64..2,
        child1_work in 1u64..10,
        now in 10u64..10_000,
    ) {
        let deadline = now + 100;
        let grant = Grant {
            request_id: RequestId(req_bytes),
            vector: make_vec(&[
                (Dimension::Hops, grant_hops),
                (Dimension::PeerSlots, total_slots),
                (Dimension::Work, total_work),
            ]),
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);

        // TooDeep when child asks for >= grant_hops.
        prop_assert_eq!(
            alloc.allocate("c1", make_vec(&[(Dimension::Hops, grant_hops)]), now),
            Err(AllocError::TooDeep)
        );
        // Expired at deadline.
        prop_assert_eq!(
            alloc.allocate("c1", make_vec(&[(Dimension::Hops, grant_hops - 1)]), deadline),
            Err(AllocError::Expired)
        );

        let c1_vec = make_vec(&[
            (Dimension::Hops, grant_hops - 1),
            (Dimension::PeerSlots, child1_slots),
            (Dimension::Work, child1_work),
        ]);
        let g1 = alloc.allocate("c1", c1_vec.clone(), now).unwrap();
        prop_assert_eq!(g1.deadline, deadline);
        prop_assert_eq!(g1.request_id, RequestId(req_bytes));

        // Retry with exact vector returns same grant; different vector -> ChildConflict.
        prop_assert_eq!(alloc.allocate("c1", c1_vec, now + 1), Ok(g1));
        prop_assert_eq!(
            alloc.allocate("c1", make_vec(&[(Dimension::Hops, grant_hops - 1)]), now + 1),
            Err(AllocError::ChildConflict)
        );

        // Conservation: remaining PeerSlots = total_slots - child1_slots - 1 (forward cost).
        let rem = alloc.remaining();
        prop_assert_eq!(rem.get(&Dimension::PeerSlots).copied(), Some(total_slots - child1_slots - 1));
        prop_assert_eq!(rem.get(&Dimension::Work).copied(), Some(total_work - child1_work));

        // Exhausting remaining PeerSlots fails with Exhausted(PeerSlots).
        let rem_slots = total_slots - child1_slots - 1;
        prop_assert_eq!(
            alloc.allocate(
                "c2",
                make_vec(&[
                    (Dimension::Hops, grant_hops - 1),
                    (Dimension::PeerSlots, rem_slots), // +1 forward exceeds remaining
                ]),
                now + 1
            ),
            Err(AllocError::Exhausted(Dimension::PeerSlots))
        );
    }

    /// `ChildAllocator::consume` rejects `Hops`, `Expired`, and `Exhausted`,
    /// and `can_forward` reflects deadline, remaining hops, and remaining peer slots.
    #[test]
    fn child_allocator_consume_and_can_forward_boundaries(
        req_bytes in any::<[u8; 32]>(),
        total_work in 10u64..100,
        now in 10u64..10_000,
    ) {
        let deadline = now + 50;
        let grant = Grant {
            request_id: RequestId(req_bytes),
            vector: make_vec(&[
                (Dimension::Hops, 1),
                (Dimension::PeerSlots, 1),
                (Dimension::Work, total_work),
            ]),
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);
        prop_assert!(alloc.can_forward(now));
        prop_assert!(!alloc.can_forward(deadline));

        // Consuming Hops is refused as OutsideGrant.
        prop_assert_eq!(
            alloc.consume(&make_vec(&[(Dimension::Hops, 1)]), now),
            Err(AllocError::OutsideGrant(Dimension::Hops))
        );
        // Consuming at deadline -> Expired.
        prop_assert_eq!(
            alloc.consume(&make_vec(&[(Dimension::Work, 1)]), deadline),
            Err(AllocError::Expired)
        );
        // Consuming above grant -> Exhausted(Work).
        prop_assert_eq!(
            alloc.consume(&make_vec(&[(Dimension::Work, total_work + 1)]), now),
            Err(AllocError::Exhausted(Dimension::Work))
        );

        // Consuming all work leaves 0 remaining work; consuming the sole PeerSlot disables forwarding.
        prop_assert_eq!(alloc.consume(&make_vec(&[(Dimension::Work, total_work)]), now), Ok(()));
        prop_assert_eq!(alloc.remaining().get(&Dimension::Work).copied(), Some(0));
        prop_assert!(alloc.can_forward(now));
        prop_assert_eq!(alloc.consume(&make_vec(&[(Dimension::PeerSlots, 1)]), now), Ok(()));
        prop_assert!(!alloc.can_forward(now));
    }
}
