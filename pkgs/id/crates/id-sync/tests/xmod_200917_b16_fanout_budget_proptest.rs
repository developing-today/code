//! Property-based audit suite for `id_sync::federation::slices::b16_fanout_budget`.
//!
//! Run: `200917` (`2027-01-01T20:09:17Z` / `2027-01-01T14:09:17-06:00`, Refs #10263).
//! Statically audited only (`compiled_by_producer: false`).

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, ReservationId, Scope, ScopedLedger,
    Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn make_limits(
    node_cap: u64,
    tenant_cap: u64,
    query_cap: u64,
    req_id: RequestId,
) -> (BTreeMap<(Scope, Dimension), u64>, Scope, Scope) {
    let tenant = Scope::Tenant(String::from("tenant-alpha"));
    let query = Scope::Query(req_id);
    let mut limits = BTreeMap::new();
    for dim in [
        Dimension::Hops,
        Dimension::PeerSlots,
        Dimension::Work,
        Dimension::Bytes,
    ] {
        limits.insert((Scope::Node, dim), node_cap);
        limits.insert((tenant.clone(), dim), tenant_cap);
        limits.insert((query.clone(), dim), query_cap);
    }
    (limits, tenant, query)
}

fn single_vec(dim: Dimension, amount: u64) -> Vector {
    let mut v = Vector::new();
    v.insert(dim, amount);
    v
}

proptest! {
    /// Reservations missing `Scope::Node` or duplicating any scope must fail
    /// atomically without modifying held/spent totals or reservation counts.
    #[test]
    fn scoped_ledger_rejects_duplicate_and_missing_node_scope_atomically(
        cap in 1_u64..=10_000_u64,
        want in 1_u64..=500_u64,
        now in 0_u64..=50_000_u64,
        ttl in 1_u64..=10_000_u64,
        id_byte in any::<u8>(),
    ) {
        let req_id = RequestId([id_byte; 32]);
        let (limits, tenant, query) = make_limits(cap, cap, cap, req_id);
        let mut ledger = ScopedLedger::new(limits, 60);
        let id: ReservationId = [id_byte; 32];
        let vec = single_vec(Dimension::Work, want);
        let expires = now.saturating_add(ttl);

        let missing = ledger.reserve(id, vec.clone(), vec![tenant.clone()], expires, now);
        prop_assert_eq!(missing, Err(BudgetError::MissingNodeScope));

        let dup = ledger.reserve(
            id,
            vec,
            vec![Scope::Node, query.clone(), query],
            expires,
            now,
        );
        prop_assert!(matches!(dup, Err(BudgetError::DuplicateScope(_))));
        prop_assert_eq!(ledger.reservation_count(), 0);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.available(&Scope::Node, Dimension::Work), Some(cap));
        prop_assert_eq!(ledger.held(&tenant, Dimension::Work), 0);
    }

    /// Exact retries return the existing reservation without double-charging;
    /// altered bindings return `BindingConflict`; closed reservations stay
    /// tombstoned and refuse reuse until pruned past `expires_at + grace`.
    #[test]
    fn scoped_ledger_retry_idempotent_and_conflict_refused(
        cap in 10_u64..=10_000_u64,
        want in 1_u64..=10_u64,
        now in 0_u64..=50_000_u64,
        ttl in 2_u64..=5_000_u64,
        grace in 1_u64..=5_000_u64,
        id_byte in any::<u8>(),
    ) {
        let req_id = RequestId([id_byte; 32]);
        let (limits, tenant, _query) = make_limits(cap, cap, cap, req_id);
        let mut ledger = ScopedLedger::new(limits, grace);
        let id: ReservationId = [id_byte; 32];
        let vec = single_vec(Dimension::PeerSlots, want);
        let scopes = vec![Scope::Node, tenant];
        let expires = now.saturating_add(ttl);

        let first = ledger.reserve(id, vec.clone(), scopes.clone(), expires, now);
        prop_assert_eq!(first, Ok(vec.clone()));

        let retry = ledger.reserve(id, vec.clone(), scopes.clone(), expires, now);
        prop_assert_eq!(retry, Ok(vec.clone()));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), want);

        let conflict_vec = single_vec(Dimension::PeerSlots, want.saturating_add(1));
        let conflict = ledger.reserve(id, conflict_vec, scopes.clone(), expires, now);
        prop_assert_eq!(conflict, Err(BudgetError::BindingConflict));

        let closed = ledger.close(&id);
        prop_assert_eq!(closed, Ok(vec.clone()));
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.open_reservation_count(), 0);

        let reopen = ledger.reserve(id, vec, scopes, expires, now);
        prop_assert_eq!(reopen, Err(BudgetError::Closed));
    }

    /// Partial `record_use` moves exact deltas from `held` to `spent`, rejects
    /// unreserved dimensions or over-reservation, and `close` refunds exactly
    /// `reserved - used` (with a second `close` refunding nothing).
    #[test]
    fn scoped_ledger_record_use_and_close_conserve_budget_and_refund(
        node_cap in 20_u64..=10_000_u64,
        tenant_cap in 20_u64..=10_000_u64,
        reserve_frac in 1_u64..=20_u64,
        use_pct in 0_u64..=100_u64,
        now in 0_u64..=10_000_u64,
        ttl in 1_u64..=5_000_u64,
        id_byte in any::<u8>(),
    ) {
        let min_cap = node_cap.min(tenant_cap);
        let reserved = reserve_frac.min(min_cap);
        let used = reserved.saturating_mul(use_pct) / 100;
        let req_id = RequestId([id_byte; 32]);
        let (limits, tenant, _query) = make_limits(node_cap, tenant_cap, min_cap, req_id);
        let mut ledger = ScopedLedger::new(limits, 30);
        let id: ReservationId = [id_byte; 32];
        let expires = now.saturating_add(ttl);

        let res = ledger.reserve(
            id,
            single_vec(Dimension::Bytes, reserved),
            vec![Scope::Node, tenant.clone()],
            expires,
            now,
        );
        prop_assert!(res.is_ok());

        let outside = ledger.record_use(&id, &single_vec(Dimension::Work, 1), now);
        prop_assert_eq!(outside, Err(BudgetError::OutsideReservation(Dimension::Work)));

        let over = ledger.record_use(
            &id,
            &single_vec(Dimension::Bytes, reserved.saturating_add(1)),
            now,
        );
        prop_assert_eq!(over, Err(BudgetError::OverReservation(Dimension::Bytes)));

        let rec = ledger.record_use(&id, &single_vec(Dimension::Bytes, used), now);
        prop_assert_eq!(rec, Ok(()));
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Bytes), used);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Bytes), reserved.saturating_sub(used));
        prop_assert_eq!(ledger.spent(&tenant, Dimension::Bytes), used);
        prop_assert_eq!(ledger.held(&tenant, Dimension::Bytes), reserved.saturating_sub(used));

        let refund = ledger.close(&id);
        prop_assert_eq!(refund, Ok(single_vec(Dimension::Bytes, reserved.saturating_sub(used))));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Bytes), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Bytes), used);
        prop_assert_eq!(
            ledger.available(&Scope::Node, Dimension::Bytes),
            Some(node_cap.saturating_sub(used))
        );

        let second_close = ledger.close(&id);
        prop_assert_eq!(second_close, Ok(Vector::new()));
    }

    /// `close_expired` closes only expired open reservations, and `prune` never
    /// drops open entries while dropping tombstones once `now >= expires + grace`.
    #[test]
    fn scoped_ledger_prune_respects_open_and_grace_boundary(
        cap in 10_u64..=1_000_u64,
        ttl_short in 1_u64..=50_u64,
        ttl_extra in 1_u64..=50_u64,
        grace in 1_u64..=50_u64,
    ) {
        let req_id = RequestId([9_u8; 32]);
        let (limits, _tenant, _query) = make_limits(cap, cap, cap, req_id);
        let mut ledger = ScopedLedger::new(limits, grace);
        let id_short: ReservationId = [1_u8; 32];
        let id_long: ReservationId = [2_u8; 32];
        let exp_short = ttl_short;
        let exp_long = ttl_short.saturating_add(ttl_extra);

        prop_assert!(ledger.reserve(id_short, single_vec(Dimension::Work, 1), vec![Scope::Node], exp_short, 0).is_ok());
        prop_assert!(ledger.reserve(id_long, single_vec(Dimension::Work, 1), vec![Scope::Node], exp_long, 0).is_ok());

        let due = ledger.close_expired(exp_short);
        prop_assert_eq!(due, vec![id_short]);
        prop_assert!(!ledger.is_open(&id_short));
        prop_assert!(ledger.is_open(&id_long));

        let before_grace = exp_short.saturating_add(grace).saturating_sub(1);
        prop_assert_eq!(ledger.prune(before_grace), 0);
        prop_assert_eq!(ledger.reservation_count(), 2);

        let at_grace = exp_short.saturating_add(grace);
        prop_assert_eq!(ledger.prune(at_grace), 1);
        prop_assert!(ledger.is_open(&id_long));
        prop_assert_eq!(ledger.reservation_count(), 1);
    }

    /// `ChildAllocator` enforces strict hop decrement, charges one peer slot
    /// per forward plus child slots, preserves the grant deadline, and returns
    /// identical allocations on retry while rejecting conflicting reallocations.
    #[test]
    fn child_allocator_depth_and_slot_conservation(
        parent_hops in 1_u64..=8_u64,
        parent_slots in 2_u64..=64_u64,
        parent_work in 10_u64..=1_000_u64,
        child_slots_raw in 0_u64..=10_u64,
        child_work_raw in 0_u64..=100_u64,
        deadline in 10_u64..=5_000_u64,
    ) {
        let mut grant_vec = Vector::new();
        grant_vec.insert(Dimension::Hops, parent_hops);
        grant_vec.insert(Dimension::PeerSlots, parent_slots);
        grant_vec.insert(Dimension::Work, parent_work);
        let grant = Grant {
            request_id: RequestId([3_u8; 32]),
            vector: grant_vec,
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);
        let now = deadline.saturating_sub(1);

        let child_slots = child_slots_raw.min(parent_slots.saturating_sub(1));
        let child_work = child_work_raw.min(parent_work);
        let mut child_vec = Vector::new();
        child_vec.insert(Dimension::Hops, parent_hops.saturating_sub(1));
        child_vec.insert(Dimension::PeerSlots, child_slots);
        child_vec.insert(Dimension::Work, child_work);

        let too_deep = single_vec(Dimension::Hops, parent_hops);
        prop_assert_eq!(alloc.allocate("deep-peer", too_deep, now), Err(AllocError::TooDeep));

        let granted = alloc.allocate("peer-1", child_vec.clone(), now);
        let expected_grant = Grant {
            request_id: RequestId([3_u8; 32]),
            vector: child_vec.clone(),
            deadline,
        };
        prop_assert_eq!(granted, Ok(expected_grant.clone()));

        let retry = alloc.allocate("peer-1", child_vec, now);
        prop_assert_eq!(retry, Ok(expected_grant));

        let conflict = alloc.allocate("peer-1", single_vec(Dimension::Hops, 0), now);
        prop_assert_eq!(conflict, Err(AllocError::ChildConflict));

        let rem = alloc.remaining();
        let expected_slots = parent_slots.saturating_sub(child_slots.saturating_add(1));
        let expected_work = parent_work.saturating_sub(child_work);
        prop_assert_eq!(rem.get(&Dimension::PeerSlots).copied(), Some(expected_slots));
        prop_assert_eq!(rem.get(&Dimension::Work).copied(), Some(expected_work));
        prop_assert_eq!(rem.get(&Dimension::Hops), None);
        prop_assert_eq!(alloc.can_forward(now), expected_slots > 0);
        prop_assert!(!alloc.can_forward(deadline));
    }

    /// `ChildAllocator::consume` refuses `Dimension::Hops` as `OutsideGrant`,
    /// refuses calls at or after the deadline as `Expired`, and decrements
    /// remaining headroom atomically on valid local consumption.
    #[test]
    fn child_allocator_consume_rejects_hops_and_expiry(
        work_cap in 1_u64..=1_000_u64,
        spend_raw in 0_u64..=1_000_u64,
        deadline in 1_u64..=5_000_u64,
    ) {
        let mut grant_vec = Vector::new();
        grant_vec.insert(Dimension::Hops, 2);
        grant_vec.insert(Dimension::PeerSlots, 2);
        grant_vec.insert(Dimension::Work, work_cap);
        let mut alloc = ChildAllocator::new(Grant {
            request_id: RequestId([4_u8; 32]),
            vector: grant_vec,
            deadline,
        });

        let now = deadline.saturating_sub(1);
        let bad_hops = alloc.consume(&single_vec(Dimension::Hops, 1), now);
        prop_assert_eq!(bad_hops, Err(AllocError::OutsideGrant(Dimension::Hops)));

        let expired = alloc.consume(&single_vec(Dimension::Work, 1), deadline);
        prop_assert_eq!(expired, Err(AllocError::Expired));

        let spend = spend_raw.min(work_cap);
        prop_assert_eq!(alloc.consume(&single_vec(Dimension::Work, spend), now), Ok(()));
        prop_assert_eq!(
            alloc.remaining().get(&Dimension::Work).copied(),
            Some(work_cap.saturating_sub(spend))
        );
    }
}
