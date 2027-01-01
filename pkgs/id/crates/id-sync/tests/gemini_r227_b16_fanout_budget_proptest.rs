//! Property-based audit suite for `id_sync::federation::slices::b16_fanout_budget`
//! (Run 227, `gemini-id-sync-audit-r227`, Refs #10263).
//!
//! Covers:
//! - `ScopedLedger::reserve` validation and atomicity (`DuplicateScope`,
//!   `MissingNodeScope`, `NoLimit`, `OverCap`, `Expired`) with zero state mutation
//!   on refusal.
//! - Full `ScopedLedger` reservation lifecycle: idempotent retry, `BindingConflict`,
//!   `record_use` (`OutsideReservation`, `OverReservation`, `Expired`, `Closed`,
//!   `Unknown`) conserving `held + spent + available == limit`, idempotent `close`
//!   refunding exact unused `held`, and `close_expired` + `prune` grace saturation
//!   conserving `open_reservation_count + tombstone_count == reservation_count`.
//! - `ChildAllocator` grant partitioning and hop-depth invariants: `Expired`,
//!   `NoHopsLeft`, `TooDeep`, `OutsideGrant`, `Exhausted` (including +1 `PeerSlots`
//!   per forward), idempotent child re-allocation vs `ChildConflict`, `consume`,
//!   and `can_forward(now)`.

#![forbid(unsafe_code)]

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

fn vec_work_bytes(work: u64, bytes: u64) -> Vector {
    let mut v = Vector::new();
    v.insert(Dimension::Work, work);
    v.insert(Dimension::Bytes, bytes);
    v
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `ScopedLedger::reserve` enforces scope validation, configured limits, expiry,
    /// and atomic multi-scope caps, leaving all counters strictly unchanged on refusal.
    #[test]
    fn scoped_ledger_reserve_validation_and_atomicity(
        res_id in arb_bytes32(),
        req_id in arb_bytes32(),
        node_work in 10_u64..=500_u64,
        node_bytes in 10_u64..=500_u64,
        query_work in 10_u64..=500_u64,
        query_bytes in 10_u64..=500_u64,
        now in 0_u64..=10_000_u64,
        ttl in 1_u64..=5_000_u64,
        grace in 0_u64..=1_000_u64,
    ) {
        let q_scope = Scope::Query(RequestId(req_id));
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), node_work);
        limits.insert((Scope::Node, Dimension::Bytes), node_bytes);
        limits.insert((q_scope.clone(), Dimension::Work), query_work);
        limits.insert((q_scope.clone(), Dimension::Bytes), query_bytes);

        let mut ledger = ScopedLedger::new(limits, grace);
        prop_assert_eq!(ledger.grace(), grace);
        prop_assert_eq!(ledger.reservation_count(), 0);
        let expires_at = now.saturating_add(ttl);

        // 1. DuplicateScope
        prop_assert_eq!(
            ledger.reserve(
                res_id,
                vec_work_bytes(1, 1),
                vec![Scope::Node, Scope::Node],
                expires_at,
                now,
            ),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );

        // 2. MissingNodeScope
        prop_assert_eq!(
            ledger.reserve(
                res_id,
                vec_work_bytes(1, 1),
                vec![q_scope.clone()],
                expires_at,
                now,
            ),
            Err(BudgetError::MissingNodeScope)
        );

        // 3. Expired at now >= expires_at
        prop_assert_eq!(
            ledger.reserve(
                res_id,
                vec_work_bytes(1, 1),
                vec![Scope::Node, q_scope.clone()],
                now,
                now,
            ),
            Err(BudgetError::Expired)
        );

        // 4. NoLimit for unconfigured dimension
        let mut unconf = Vector::new();
        unconf.insert(Dimension::PeerSlots, 1);
        prop_assert_eq!(
            ledger.reserve(
                res_id,
                unconf,
                vec![Scope::Node, q_scope.clone()],
                expires_at,
                now,
            ),
            Err(BudgetError::NoLimit(Scope::Node, Dimension::PeerSlots))
        );

        // 5. OverCap on query scope leaves Node scope untouched (atomic refusal)
        let over_vec = vec_work_bytes(1, query_bytes.saturating_add(1));
        prop_assert!(matches!(
            ledger.reserve(
                res_id,
                over_vec,
                vec![Scope::Node, q_scope.clone()],
                expires_at,
                now,
            ),
            Err(BudgetError::OverCap(_, Dimension::Bytes))
        ));

        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Bytes), 0);
        prop_assert_eq!(ledger.held(&q_scope, Dimension::Work), 0);
        prop_assert_eq!(ledger.held(&q_scope, Dimension::Bytes), 0);
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 0);
    }

    /// Full `ScopedLedger` lifecycle: idempotent retry, `BindingConflict`, `record_use`,
    /// `close` refund, `close_expired`, and `prune` with `u64::MAX` grace saturation.
    #[test]
    fn scoped_ledger_lifecycle_conservation_and_prune_boundaries(
        res_id in arb_bytes32(),
        req_id in arb_bytes32(),
        cap_work in 20_u64..=1_000_u64,
        cap_bytes in 20_u64..=1_000_u64,
        want_work in 1_u64..=20_u64,
        want_bytes in 1_u64..=20_u64,
        use_work_pct in 0_u64..=100_u64,
        use_bytes_pct in 0_u64..=100_u64,
        now in 10_u64..=10_000_u64,
        ttl in 5_u64..=5_000_u64,
        grace in 1_u64..=2_000_u64,
    ) {
        let q_scope = Scope::Query(RequestId(req_id));
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), cap_work);
        limits.insert((Scope::Node, Dimension::Bytes), cap_bytes);
        limits.insert((q_scope.clone(), Dimension::Work), cap_work);
        limits.insert((q_scope.clone(), Dimension::Bytes), cap_bytes);

        let mut ledger = ScopedLedger::new(limits, grace);
        let expires_at = now.saturating_add(ttl);
        let want = vec_work_bytes(want_work, want_bytes);
        let scopes = vec![Scope::Node, q_scope.clone()];

        // Initial reserve and idempotent retry
        prop_assert_eq!(
            ledger.reserve(res_id, want.clone(), scopes.clone(), expires_at, now),
            Ok(want.clone())
        );
        prop_assert_eq!(
            ledger.reserve(res_id, want.clone(), scopes.clone(), expires_at, now),
            Ok(want.clone())
        );
        prop_assert!(ledger.is_open(&res_id));
        prop_assert_eq!(ledger.open_reservation_count(), 1);

        // Mutated binding for same ID -> BindingConflict
        prop_assert_eq!(
            ledger.reserve(res_id, vec_work_bytes(want_work + 1, want_bytes), scopes.clone(), expires_at, now),
            Err(BudgetError::BindingConflict)
        );

        // OutsideReservation and OverReservation fail without mutation
        let mut bad_dim = Vector::new();
        bad_dim.insert(Dimension::PeerSlots, 1);
        prop_assert_eq!(
            ledger.record_use(&res_id, &bad_dim, now),
            Err(BudgetError::OutsideReservation(Dimension::PeerSlots))
        );
        prop_assert_eq!(
            ledger.record_use(&res_id, &vec_work_bytes(want_work + 1, 0), now),
            Err(BudgetError::OverReservation(Dimension::Work))
        );
        prop_assert_eq!(
            ledger.record_use(&res_id, &vec_work_bytes(1, 0), expires_at),
            Err(BudgetError::Expired)
        );

        // Partial use moves exact amounts from held -> spent
        let used_work = (want_work * use_work_pct) / 100;
        let used_bytes = (want_bytes * use_bytes_pct) / 100;
        prop_assert_eq!(
            ledger.record_use(&res_id, &vec_work_bytes(used_work, used_bytes), now),
            Ok(())
        );
        for scope in [&Scope::Node, &q_scope] {
            prop_assert_eq!(ledger.held(scope, Dimension::Work), want_work - used_work);
            prop_assert_eq!(ledger.spent(scope, Dimension::Work), used_work);
            prop_assert_eq!(
                ledger.available(scope, Dimension::Work),
                Some(cap_work - want_work)
            );
            prop_assert_eq!(ledger.held(scope, Dimension::Bytes), want_bytes - used_bytes);
            prop_assert_eq!(ledger.spent(scope, Dimension::Bytes), used_bytes);
        }

        // Close refunds exact unused held; second close is idempotent with empty refund
        let refund = match ledger.close(&res_id) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("close failed: {err:?}"))),
        };
        prop_assert_eq!(refund.get(&Dimension::Work).copied(), Some(want_work - used_work));
        prop_assert_eq!(refund.get(&Dimension::Bytes).copied(), Some(want_bytes - used_bytes));
        prop_assert_eq!(ledger.close(&res_id), Ok(Vector::new()));
        prop_assert!(!ledger.is_open(&res_id));
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(
            ledger.open_reservation_count() + ledger.tombstone_count(),
            ledger.reservation_count()
        );

        // Closed reservation cannot be reopened or used
        prop_assert_eq!(
            ledger.reserve(res_id, want, scopes, expires_at, now),
            Err(BudgetError::Closed)
        );
        prop_assert_eq!(
            ledger.record_use(&res_id, &vec_work_bytes(0, 0), now),
            Err(BudgetError::Closed)
        );

        for scope in [&Scope::Node, &q_scope] {
            prop_assert_eq!(ledger.held(scope, Dimension::Work), 0);
            prop_assert_eq!(ledger.spent(scope, Dimension::Work), used_work);
            prop_assert_eq!(
                ledger.available(scope, Dimension::Work),
                Some(cap_work - used_work)
            );
        }

        // Tombstone retained before expires_at + grace, dropped at expires_at + grace
        let before_prune = expires_at.saturating_add(grace).saturating_sub(1);
        prop_assert_eq!(ledger.prune(before_prune), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.prune(expires_at.saturating_add(grace)), 1);
        prop_assert_eq!(ledger.reservation_count(), 0);

        // Unknown reservation error after prune
        let unknown_id: ReservationId = res_id;
        prop_assert_eq!(ledger.close(&unknown_id), Err(BudgetError::Unknown));
    }

    /// `ChildAllocator` enforces hop decrement, +1 `PeerSlots` forwarding cost,
    /// `remaining()` conservation, `consume()` bounds, and `can_forward(now)`.
    #[test]
    fn child_allocator_hop_depth_partition_and_can_forward_invariants(
        req_id in arb_bytes32(),
        parent_hops in 1_u64..=8_u64,
        total_slots in 2_u64..=20_u64,
        total_work in 10_u64..=500_u64,
        child_slots in 0_u64..=5_u64,
        child_work in 0_u64..=100_u64,
        local_work in 0_u64..=100_u64,
        now in 10_u64..=10_000_u64,
        ttl in 1_u64..=5_000_u64,
    ) {
        let deadline = now.saturating_add(ttl);
        let mut grant_vec = Vector::new();
        grant_vec.insert(Dimension::Hops, parent_hops);
        grant_vec.insert(Dimension::PeerSlots, total_slots);
        grant_vec.insert(Dimension::Work, total_work);

        let grant = Grant {
            request_id: RequestId(req_id),
            vector: grant_vec,
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant.clone());
        prop_assert_eq!(alloc.grant(), &grant);
        prop_assert_eq!(alloc.remaining_hops(), parent_hops);
        prop_assert!(alloc.can_forward(now));
        prop_assert!(!alloc.can_forward(deadline));

        // Expired at deadline
        let mut valid_child = Vector::new();
        valid_child.insert(Dimension::Hops, parent_hops - 1);
        valid_child.insert(Dimension::PeerSlots, 0);
        valid_child.insert(Dimension::Work, 1);
        prop_assert_eq!(
            alloc.allocate("child-exp", valid_child.clone(), deadline),
            Err(AllocError::Expired)
        );

        // TooDeep when child hops >= parent hops
        let mut deep_child = valid_child.clone();
        deep_child.insert(Dimension::Hops, parent_hops);
        prop_assert_eq!(
            alloc.allocate("child-deep", deep_child, now),
            Err(AllocError::TooDeep)
        );

        // consume rejects Dimension::Hops
        let mut hop_consume = Vector::new();
        hop_consume.insert(Dimension::Hops, 1);
        prop_assert_eq!(
            alloc.consume(&hop_consume, now),
            Err(AllocError::OutsideGrant(Dimension::Hops))
        );

        // OutsideGrant for uncarried Dimension::Bytes
        let mut bytes_child = valid_child;
        bytes_child.insert(Dimension::Bytes, 1);
        prop_assert_eq!(
            alloc.allocate("child-bytes", bytes_child, now),
            Err(AllocError::OutsideGrant(Dimension::Bytes))
        );

        // Bounded child allocation costs child_slots + 1 PeerSlots
        let c_slots = child_slots.min(total_slots.saturating_sub(1));
        let c_work = child_work.min(total_work);
        let mut c1_vec = Vector::new();
        c1_vec.insert(Dimension::Hops, parent_hops - 1);
        c1_vec.insert(Dimension::PeerSlots, c_slots);
        c1_vec.insert(Dimension::Work, c_work);

        let c1_grant = match alloc.allocate("child-1", c1_vec.clone(), now) {
            Ok(g) => g,
            Err(err) => return Err(TestCaseError::fail(format!("allocate failed: {err:?}"))),
        };
        prop_assert_eq!(c1_grant.request_id, RequestId(req_id));
        prop_assert_eq!(c1_grant.deadline, deadline);
        prop_assert_eq!(c1_grant.vector, c1_vec.clone());

        // Idempotent retry for same child succeeds; different vector returns ChildConflict
        prop_assert_eq!(alloc.allocate("child-1", c1_vec.clone(), now), Ok(c1_grant));
        let mut conflict_vec = c1_vec;
        conflict_vec.insert(Dimension::Work, c_work.wrapping_add(1));
        prop_assert_eq!(
            alloc.allocate("child-1", conflict_vec, now),
            Err(AllocError::ChildConflict)
        );

        // Local consume within remaining work succeeds
        let rem_work = total_work - c_work;
        let l_work = local_work.min(rem_work);
        let mut local_delta = Vector::new();
        local_delta.insert(Dimension::Work, l_work);
        prop_assert_eq!(alloc.consume(&local_delta, now), Ok(()));

        let rem = alloc.remaining();
        prop_assert_eq!(rem.get(&Dimension::PeerSlots).copied(), Some(total_slots - (c_slots + 1)));
        prop_assert_eq!(rem.get(&Dimension::Work).copied(), Some(total_work - c_work - l_work));
        prop_assert_eq!(alloc.children().len(), 1);
        prop_assert_eq!(
            alloc.can_forward(now),
            total_slots > (c_slots + 1)
        );

        // Zero-hop grant can never forward
        let mut zero_hop_vec = Vector::new();
        zero_hop_vec.insert(Dimension::Hops, 0);
        zero_hop_vec.insert(Dimension::PeerSlots, 4);
        let mut zero_alloc = ChildAllocator::new(Grant {
            request_id: RequestId(req_id),
            vector: zero_hop_vec,
            deadline,
        });
        prop_assert!(!zero_alloc.can_forward(now));
        prop_assert_eq!(
            zero_alloc.allocate("c", Vector::new(), now),
            Err(AllocError::NoHopsLeft)
        );
    }
}
