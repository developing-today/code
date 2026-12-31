//! Property-based tests for `id_sync::federation::slices::b16_fanout_budget`
//! scoped reservation ledger invariants, cap enforcement, expiry/grace pruning,
//! and `ChildAllocator` hop-depth and conservation guarantees.
//!
//! Producer batch: `gemini-id-sync-audit-r184` (`Refs #10263, #9110`).

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, ReservationId, Scope, ScopedLedger,
    Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn make_limits(
    tenant: &str,
    node_work: u64,
    node_bytes: u64,
    tenant_work: u64,
    tenant_bytes: u64,
) -> BTreeMap<(Scope, Dimension), u64> {
    let mut limits = BTreeMap::new();
    limits.insert((Scope::Node, Dimension::Work), node_work);
    limits.insert((Scope::Node, Dimension::Bytes), node_bytes);
    limits.insert(
        (Scope::Tenant(tenant.to_owned()), Dimension::Work),
        tenant_work,
    );
    limits.insert(
        (Scope::Tenant(tenant.to_owned()), Dimension::Bytes),
        tenant_bytes,
    );
    limits
}

proptest! {
    #[test]
    fn scoped_ledger_reserve_idempotent_record_use_and_close(
        id in any::<ReservationId>(),
        tenant in "[a-z]{1,10}",
        work_cap in 10u64..=10_000u64,
        bytes_cap in 10u64..=10_000u64,
        work_req in 1u64..=10u64,
        bytes_req in 1u64..=10u64,
        work_use_frac in 0u64..=10u64,
        now in 0u64..1_000_000u64,
        ttl in 1u64..=10_000u64,
    ) {
        let limits = make_limits(&tenant, work_cap, bytes_cap, work_cap, bytes_cap);
        let mut ledger = ScopedLedger::new(limits, 60);
        let scopes = vec![Scope::Node, Scope::Tenant(tenant.clone())];
        let mut vec = Vector::new();
        vec.insert(Dimension::Work, work_req);
        vec.insert(Dimension::Bytes, bytes_req);
        let expires_at = now + ttl;

        let res1 = ledger.reserve(id, vec.clone(), scopes.clone(), expires_at, now);
        prop_assert_eq!(res1, Ok(vec.clone()));
        prop_assert!(ledger.is_open(&id));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), work_req);
        prop_assert_eq!(ledger.available(&Scope::Node, Dimension::Work), Some(work_cap - work_req));

        // Idempotent retry with identical binding
        let res2 = ledger.reserve(id, vec.clone(), scopes.clone(), expires_at, now);
        prop_assert_eq!(res2, Ok(vec));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), work_req);

        // Record valid use within reservation
        let actual_work = work_use_frac.min(work_req);
        let mut delta = Vector::new();
        delta.insert(Dimension::Work, actual_work);
        prop_assert_eq!(ledger.record_use(&id, &delta, now), Ok(()));
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), actual_work);
        prop_assert_eq!(
            ledger.spent(&Scope::Tenant(tenant.clone()), Dimension::Work),
            actual_work
        );

        // Over-reservation and unreserved dimension are rejected
        let mut over = Vector::new();
        over.insert(Dimension::Work, work_req - actual_work + 1);
        prop_assert_eq!(
            ledger.record_use(&id, &over, now),
            Err(BudgetError::OverReservation(Dimension::Work))
        );
        let mut outside = Vector::new();
        outside.insert(Dimension::PeerSlots, 1);
        prop_assert_eq!(
            ledger.record_use(&id, &outside, now),
            Err(BudgetError::OutsideReservation(Dimension::PeerSlots))
        );

        // Close releases unspent hold and tombstones the reservation
        let closed = ledger.close(&id);
        prop_assert!(closed.is_ok());
        prop_assert!(!ledger.is_open(&id));
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Bytes), 0);

        // Closed reservation cannot be re-reserved or used
        let mut retry_vec = Vector::new();
        retry_vec.insert(Dimension::Work, work_req);
        retry_vec.insert(Dimension::Bytes, bytes_req);
        prop_assert_eq!(
            ledger.reserve(id, retry_vec, scopes, expires_at, now),
            Err(BudgetError::Closed)
        );
    }

    #[test]
    fn scoped_ledger_enforces_scope_rules_caps_and_expiry(
        id in any::<ReservationId>(),
        tenant in "[a-z]{1,8}",
        cap in 1u64..=1000u64,
        extra in 1u64..=100u64,
        now in 0u64..1_000_000u64,
    ) {
        let limits = make_limits(&tenant, cap, cap, cap, cap);
        let mut ledger = ScopedLedger::new(limits, 30);

        let mut vec = Vector::new();
        vec.insert(Dimension::Work, 1);

        // Missing Node scope
        prop_assert_eq!(
            ledger.reserve(id, vec.clone(), vec![Scope::Tenant(tenant.clone())], now + 10, now),
            Err(BudgetError::MissingNodeScope)
        );

        // Duplicate scope
        prop_assert_eq!(
            ledger.reserve(id, vec.clone(), vec![Scope::Node, Scope::Node], now + 10, now),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );

        // Already expired
        prop_assert_eq!(
            ledger.reserve(id, vec, vec![Scope::Node], now, now),
            Err(BudgetError::Expired)
        );

        // Unconfigured dimension
        let mut no_lim = Vector::new();
        no_lim.insert(Dimension::Hops, 1);
        prop_assert_eq!(
            ledger.reserve(id, no_lim, vec![Scope::Node], now + 10, now),
            Err(BudgetError::NoLimit(Scope::Node, Dimension::Hops))
        );

        // Over cap leaves ledger untouched
        let mut over = Vector::new();
        over.insert(Dimension::Work, cap + extra);
        prop_assert_eq!(
            ledger.reserve(id, over, vec![Scope::Node], now + 10, now),
            Err(BudgetError::OverCap(Scope::Node, Dimension::Work))
        );
        prop_assert_eq!(ledger.reservation_count(), 0);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
    }

    #[test]
    fn scoped_ledger_binding_conflict_and_grace_window_pruning(
        id in any::<ReservationId>(),
        tenant in "[a-z]{1,8}",
        grace in 1u64..=1000u64,
        now in 0u64..1_000_000u64,
        ttl in 1u64..=1000u64,
    ) {
        let limits = make_limits(&tenant, 100, 100, 100, 100);
        let mut ledger = ScopedLedger::new(limits, grace);
        prop_assert_eq!(ledger.grace(), grace);

        let expires_at = now + ttl;
        let mut v1 = Vector::new();
        v1.insert(Dimension::Work, 10);
        prop_assert!(ledger.reserve(id, v1, vec![Scope::Node], expires_at, now).is_ok());

        let mut v2 = Vector::new();
        v2.insert(Dimension::Work, 11);
        prop_assert_eq!(
            ledger.reserve(id, v2, vec![Scope::Node], expires_at, now),
            Err(BudgetError::BindingConflict)
        );

        let expired_ids = ledger.close_expired(expires_at);
        prop_assert_eq!(expired_ids, vec![id]);
        prop_assert_eq!(ledger.tombstone_count(), 1);

        prop_assert_eq!(ledger.prune(expires_at + grace - 1), 0);
        prop_assert_eq!(ledger.reservation_count(), 1);

        prop_assert_eq!(ledger.prune(expires_at + grace), 1);
        prop_assert_eq!(ledger.reservation_count(), 0);
    }

    #[test]
    fn child_allocator_conserves_budget_and_enforces_hop_depth(
        req_bytes in any::<[u8; 32]>(),
        hops in 2u64..=8u64,
        work in 10u64..=1000u64,
        bytes in 10u64..=1000u64,
        c1_work in 1u64..=5u64,
        c2_work in 1u64..=5u64,
        deadline in 10u64..=1_000_000u64,
    ) {
        let mut root_vec = Vector::new();
        root_vec.insert(Dimension::Hops, hops);
        root_vec.insert(Dimension::PeerSlots, 4);
        root_vec.insert(Dimension::Work, work);
        root_vec.insert(Dimension::Bytes, bytes);

        let grant = Grant {
            request_id: RequestId(req_bytes),
            vector: root_vec,
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant.clone());
        let now = deadline - 1;
        prop_assert_eq!(alloc.grant(), &grant);
        prop_assert_eq!(alloc.remaining_hops(), hops);
        prop_assert!(alloc.can_forward(now));
        prop_assert!(!alloc.can_forward(deadline));

        // TooDeep rejected when child asks for >= parent hops
        let mut too_deep = Vector::new();
        too_deep.insert(Dimension::Hops, hops);
        too_deep.insert(Dimension::Work, 1);
        prop_assert_eq!(
            alloc.allocate("peer-deep", too_deep, now),
            Err(AllocError::TooDeep)
        );

        // Allocate to two distinct children with strictly smaller hops
        let mut child1 = Vector::new();
        child1.insert(Dimension::Hops, hops - 1);
        child1.insert(Dimension::Work, c1_work);
        let g1 = alloc.allocate("peer-a", child1.clone(), now);
        prop_assert!(g1.is_ok());

        // Conflicting re-allocation for same child rejected
        let mut child1_alt = child1;
        child1_alt.insert(Dimension::Work, c1_work + 1);
        prop_assert_eq!(
            alloc.allocate("peer-a", child1_alt, now),
            Err(AllocError::ChildConflict)
        );

        let mut child2 = Vector::new();
        child2.insert(Dimension::Hops, hops - 1);
        child2.insert(Dimension::Work, c2_work);
        prop_assert!(alloc.allocate("peer-b", child2, now).is_ok());

        // Conservation check on Work
        let rem = alloc.remaining();
        let rem_work = rem.get(&Dimension::Work).copied().unwrap_or(0);
        prop_assert_eq!(rem_work + c1_work + c2_work, work);
        prop_assert_eq!(alloc.children().len(), 2);

        // Expired allocation refused
        let mut late = Vector::new();
        late.insert(Dimension::Hops, 1);
        late.insert(Dimension::Work, 1);
        prop_assert_eq!(
            alloc.allocate("peer-late", late, deadline),
            Err(AllocError::Expired)
        );
    }
}
