//! Property-based tests for `id_sync::federation::slices::b16_fanout_budget`
//! covering `ScopedLedger` conservation (`held + spent <= limit`), idempotent
//! retries, binding conflicts, use recording, close refunds, tombstone pruning,
//! automatic expiry reclamation, and `ChildAllocator` hop-depth and peer-slot
//! partitioning invariants.
//!
//! Producer telemetry:
//! - Model: Gemini (runtime exposes generic `Gemini` only)
//! - Timestamp (UTC): 2026-12-31T07:27:56Z
//! - Timestamp (America/Chicago): 2026-12-31T01:27:56-06:00
//! - Selection seed: `897718a04858de6d` (Rank #4 `src/federation/slices/b16_fanout_budget.rs`)

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, ReservationId, Scope, ScopedLedger,
    Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn vec_with(slots: u64, work: u64, bytes: u64) -> Vector {
    let mut v = Vector::new();
    v.insert(Dimension::PeerSlots, slots);
    v.insert(Dimension::Work, work);
    v.insert(Dimension::Bytes, bytes);
    v
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `ScopedLedger` enforces `Scope::Node` presence, rejects duplicate scopes,
    /// preserves `held + spent <= limit` and exact `available()`, returns the
    /// same vector on identical retries, and rejects mismatched bindings.
    #[test]
    fn scoped_ledger_conservation_idempotency_and_error_guards(
        res_id in any::<ReservationId>(),
        tenant in "tenant-[a-z0-9]{1,8}",
        cap_slots in 1_u64..100_u64,
        cap_work in 1_u64..1_000_u64,
        cap_bytes in 1_u64..10_000_u64,
        want_slots_raw in 0_u64..100_u64,
        want_work_raw in 0_u64..1_000_u64,
        want_bytes_raw in 0_u64..10_000_u64,
        now in 0_u64..10_000_u64,
        ttl in 1_u64..1_000_u64,
        grace in 1_u64..500_u64,
    ) {
        let tenant_scope = Scope::Tenant(tenant);
        let mut limits = BTreeMap::new();
        for scope in [Scope::Node, tenant_scope.clone()] {
            limits.insert((scope.clone(), Dimension::PeerSlots), cap_slots);
            limits.insert((scope.clone(), Dimension::Work), cap_work);
            limits.insert((scope, Dimension::Bytes), cap_bytes);
        }

        let mut ledger = ScopedLedger::new(limits, grace);
        prop_assert_eq!(ledger.grace(), grace);

        let want_slots = want_slots_raw % (cap_slots + 1);
        let want_work = want_work_raw % (cap_work + 1);
        let want_bytes = want_bytes_raw % (cap_bytes + 1);
        let req = vec_with(want_slots, want_work, want_bytes);
        let expires_at = now + ttl;

        // Missing Scope::Node and duplicate scope are refused with nothing changed.
        prop_assert_eq!(
            ledger.reserve(res_id, req.clone(), vec![tenant_scope.clone()], expires_at, now).unwrap_err(),
            BudgetError::MissingNodeScope
        );
        prop_assert_eq!(
            ledger.reserve(res_id, req.clone(), vec![Scope::Node, Scope::Node], expires_at, now).unwrap_err(),
            BudgetError::DuplicateScope(Scope::Node)
        );
        prop_assert_eq!(ledger.reservation_count(), 0);

        let scopes = vec![Scope::Node, tenant_scope.clone()];
        let granted = ledger.reserve(res_id, req.clone(), scopes.clone(), expires_at, now).unwrap();
        prop_assert_eq!(granted, req.clone());
        prop_assert!(ledger.is_open(&res_id));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);

        // Exact retry is idempotent.
        let retry = ledger.reserve(res_id, req.clone(), scopes.clone(), expires_at, now).unwrap();
        prop_assert_eq!(retry, req.clone());
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want_work);
        prop_assert_eq!(ledger.available(&Scope::Node, Dimension::Work), Some(cap_work - want_work));
        prop_assert_eq!(ledger.available(&tenant_scope, Dimension::Bytes), Some(cap_bytes - want_bytes));

        // Different expiry with same id is a BindingConflict.
        prop_assert_eq!(
            ledger.reserve(res_id, req, scopes, expires_at + 1, now).unwrap_err(),
            BudgetError::BindingConflict
        );
    }

    /// `record_use` shifts exact amounts from `held` to `spent`, rejects
    /// unreserved dimensions or over-reservation use, `close` refunds unused
    /// held amounts while retaining `spent`, and `prune` drops tombstones only
    /// once `now >= expires_at + grace`.
    #[test]
    fn scoped_ledger_use_close_refund_and_tombstone_lifecycle(
        res_id in any::<ReservationId>(),
        reserved_work in 1_u64..1_000_u64,
        reserved_bytes in 1_u64..5_000_u64,
        use_work_raw in 0_u64..1_000_u64,
        use_bytes_raw in 0_u64..5_000_u64,
        now in 0_u64..10_000_u64,
        ttl in 2_u64..500_u64,
        grace in 1_u64..500_u64,
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), reserved_work + 50);
        limits.insert((Scope::Node, Dimension::Bytes), reserved_bytes + 50);
        let mut ledger = ScopedLedger::new(limits, grace);

        let mut req = Vector::new();
        req.insert(Dimension::Work, reserved_work);
        req.insert(Dimension::Bytes, reserved_bytes);
        let expires_at = now + ttl;
        ledger.reserve(res_id, req.clone(), vec![Scope::Node], expires_at, now).unwrap();

        // Recording use on an unreserved dimension or exceeding reservation fails atomically.
        let mut bad_dim = Vector::new();
        bad_dim.insert(Dimension::PeerSlots, 1);
        prop_assert_eq!(
            ledger.record_use(&res_id, &bad_dim, now).unwrap_err(),
            BudgetError::OutsideReservation(Dimension::PeerSlots)
        );
        let mut over = Vector::new();
        over.insert(Dimension::Work, reserved_work + 1);
        prop_assert_eq!(
            ledger.record_use(&res_id, &over, now).unwrap_err(),
            BudgetError::OverReservation(Dimension::Work)
        );

        let used_work = use_work_raw % (reserved_work + 1);
        let used_bytes = use_bytes_raw % (reserved_bytes + 1);
        let mut delta = Vector::new();
        delta.insert(Dimension::Work, used_work);
        delta.insert(Dimension::Bytes, used_bytes);
        ledger.record_use(&res_id, &delta, now).unwrap();

        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), used_work);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), reserved_work - used_work);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Bytes), used_bytes);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Bytes), reserved_bytes - used_bytes);

        let refund = ledger.close(&res_id).unwrap();
        prop_assert_eq!(refund.get(&Dimension::Work).copied(), Some(reserved_work - used_work));
        prop_assert_eq!(refund.get(&Dimension::Bytes).copied(), Some(reserved_bytes - used_bytes));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), used_work);
        prop_assert!(!ledger.is_open(&res_id));
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);

        // Second close is a no-op; reopen is refused while tombstone is live.
        prop_assert!(ledger.close(&res_id).unwrap().is_empty());
        prop_assert_eq!(
            ledger.reserve(res_id, req, vec![Scope::Node], expires_at, now).unwrap_err(),
            BudgetError::Closed
        );

        // Tombstone survives before expires_at + grace and is pruned at expires_at + grace.
        let prune_at = expires_at.saturating_add(grace);
        prop_assert_eq!(ledger.prune(prune_at - 1), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.prune(prune_at), 1);
        prop_assert_eq!(ledger.reservation_count(), 0);
    }

    /// When a cap is occupied by an expired open reservation, a new `reserve`
    /// automatically closes expired reservations and reclaims their held budget.
    #[test]
    fn scoped_ledger_reclaims_expired_held_budget_on_over_cap(
        cap in 1_u64..500_u64,
        t0 in 0_u64..10_000_u64,
        ttl in 1_u64..500_u64,
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), cap);
        let mut ledger = ScopedLedger::new(limits, 10);

        let mut full = Vector::new();
        full.insert(Dimension::Work, cap);
        let id_a = [0x11; 32];
        let id_b = [0x22; 32];

        ledger.reserve(id_a, full.clone(), vec![Scope::Node], t0 + ttl, t0).unwrap();
        prop_assert_eq!(
            ledger.reserve(id_b, full.clone(), vec![Scope::Node], t0 + ttl + 5, t0).unwrap_err(),
            BudgetError::OverCap(Scope::Node, Dimension::Work)
        );

        // At t0 + ttl, id_a is expired, so reserving id_b reclaims id_a's held cap.
        let t1 = t0 + ttl;
        ledger.reserve(id_b, full, vec![Scope::Node], t1 + ttl, t1).unwrap();
        prop_assert!(!ledger.is_open(&id_a));
        prop_assert!(ledger.is_open(&id_b));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), cap);
    }

    /// `ChildAllocator` enforces hop decrement (`child_hops < grant_hops`),
    /// charges `+1` `PeerSlots` per forward, preserves exact `remaining()`,
    /// supports idempotent child retries, rejects `ChildConflict`, and blocks
    /// `consume` on `Dimension::Hops` or past `deadline`.
    #[test]
    fn child_allocator_hop_depth_slot_conservation_and_consume_guards(
        req_id in any::<[u8; 32]>(),
        parent_hops in 1_u64..8_u64,
        total_slots in 2_u64..32_u64,
        total_work in 10_u64..1_000_u64,
        child_slots_raw in 0_u64..16_u64,
        child_work_raw in 0_u64..500_u64,
        local_work_raw in 0_u64..500_u64,
        now in 0_u64..10_000_u64,
        ttl in 1_u64..500_u64,
    ) {
        let mut grant_vec = Vector::new();
        grant_vec.insert(Dimension::Hops, parent_hops);
        grant_vec.insert(Dimension::PeerSlots, total_slots);
        grant_vec.insert(Dimension::Work, total_work);
        let deadline = now + ttl;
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

        // Child requesting >= parent_hops is refused with TooDeep.
        let mut too_deep = Vector::new();
        too_deep.insert(Dimension::Hops, parent_hops);
        prop_assert_eq!(
            alloc.allocate("child-a", too_deep, now).unwrap_err(),
            AllocError::TooDeep
        );

        // Allocate child-a within remaining budget (+1 PeerSlot for the forward).
        let child_slots = child_slots_raw % total_slots; // ensures child_slots + 1 <= total_slots
        let child_work = child_work_raw % (total_work + 1);
        let mut child_vec = Vector::new();
        child_vec.insert(Dimension::Hops, parent_hops - 1);
        child_vec.insert(Dimension::PeerSlots, child_slots);
        child_vec.insert(Dimension::Work, child_work);

        let child_grant = alloc.allocate("child-a", child_vec.clone(), now).unwrap();
        prop_assert_eq!(child_grant.request_id, RequestId(req_id));
        prop_assert_eq!(child_grant.deadline, deadline);
        prop_assert_eq!(child_grant.vector, child_vec.clone());

        // Idempotent retry succeeds; conflicting vector fails.
        prop_assert_eq!(alloc.allocate("child-a", child_vec.clone(), now).unwrap(), child_grant);
        let mut conflict = child_vec;
        conflict.insert(Dimension::Work, child_work.saturating_add(1));
        prop_assert_eq!(
            alloc.allocate("child-a", conflict, now).unwrap_err(),
            AllocError::ChildConflict
        );

        let rem = alloc.remaining();
        prop_assert_eq!(rem.get(&Dimension::PeerSlots).copied(), Some(total_slots - child_slots - 1));
        prop_assert_eq!(rem.get(&Dimension::Work).copied(), Some(total_work - child_work));
        prop_assert!(!rem.contains_key(&Dimension::Hops));
        prop_assert_eq!(alloc.children().len(), 1);

        // consume rejects Hops and Expired, and accurately deducts local Work.
        let mut hop_use = Vector::new();
        hop_use.insert(Dimension::Hops, 1);
        prop_assert_eq!(
            alloc.consume(&hop_use, now).unwrap_err(),
            AllocError::OutsideGrant(Dimension::Hops)
        );
        let left_work = total_work - child_work;
        let local_work = local_work_raw % (left_work + 1);
        let mut local_use = Vector::new();
        local_use.insert(Dimension::Work, local_work);
        prop_assert_eq!(alloc.consume(&local_use, deadline).unwrap_err(), AllocError::Expired);
        alloc.consume(&local_use, now).unwrap();
        prop_assert_eq!(
            alloc.remaining().get(&Dimension::Work).copied(),
            Some(left_work - local_work)
        );

        // A grant with 0 hops cannot forward.
        let mut zero_hops_vec = Vector::new();
        zero_hops_vec.insert(Dimension::Hops, 0);
        zero_hops_vec.insert(Dimension::PeerSlots, 4);
        let mut zero_alloc = ChildAllocator::new(Grant {
            request_id: RequestId(req_id),
            vector: zero_hops_vec,
            deadline,
        });
        prop_assert!(!zero_alloc.can_forward(now));
        prop_assert_eq!(
            zero_alloc.allocate("child-z", Vector::new(), now).unwrap_err(),
            AllocError::NoHopsLeft
        );
    }
}
