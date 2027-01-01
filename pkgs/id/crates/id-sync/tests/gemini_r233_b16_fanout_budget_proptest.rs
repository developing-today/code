//! Property-based tests for `id_sync::federation::slices::b16_fanout_budget`
//! (Run 233, Refs #10263).

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, ReservationId, Scope, ScopedLedger,
    Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn make_vector(entries: &[(Dimension, u64)]) -> Vector {
    let mut vec = BTreeMap::new();
    for &(dim, val) in entries {
        vec.insert(dim, val);
    }
    vec
}

proptest! {
    #[test]
    fn scoped_ledger_reserve_use_close_and_prune_conservation(
        id in any::<ReservationId>(),
        work_limit in 10u64..=10_000,
        bytes_limit in 10u64..=10_000,
        work_frac in 0u64..=100,
        bytes_frac in 0u64..=100,
        use_work_frac in 0u64..=100,
        use_bytes_frac in 0u64..=100,
        now in 0u64..=1_000_000,
        ttl in 1u64..=10_000,
        grace in 1u64..=10_000,
    ) {
        let tenant = Scope::Tenant(String::from("tenant-a"));
        let scopes = vec![Scope::Node, tenant.clone()];
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), work_limit);
        limits.insert((Scope::Node, Dimension::Bytes), bytes_limit);
        limits.insert((tenant.clone(), Dimension::Work), work_limit);
        limits.insert((tenant.clone(), Dimension::Bytes), bytes_limit);

        let mut ledger = ScopedLedger::new(limits, grace);
        prop_assert_eq!(ledger.grace(), grace);
        prop_assert_eq!(ledger.available(&Scope::Node, Dimension::Work), Some(work_limit));
        prop_assert_eq!(ledger.available(&Scope::Node, Dimension::Hops), None);

        let res_work = (work_limit * work_frac) / 100;
        let res_bytes = (bytes_limit * bytes_frac) / 100;
        let req_vec = make_vector(&[(Dimension::Work, res_work), (Dimension::Bytes, res_bytes)]);
        let expires_at = now.saturating_add(ttl);

        let reserved = ledger.reserve(id, req_vec.clone(), scopes.clone(), expires_at, now);
        prop_assert_eq!(reserved, Ok(req_vec.clone()));
        prop_assert!(ledger.is_open(&id));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
        prop_assert_eq!(ledger.reservation_count(), 1);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), res_work);
        prop_assert_eq!(ledger.held(&tenant, Dimension::Bytes), res_bytes);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);

        // Idempotent retry returns the same vector without minting more.
        let retry = ledger.reserve(id, req_vec.clone(), scopes.clone(), expires_at, now);
        prop_assert_eq!(retry, Ok(req_vec.clone()));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), res_work);

        // Conflicting expiry on same id is rejected.
        let conflict = ledger.reserve(
            id,
            req_vec,
            scopes,
            expires_at.saturating_add(1),
            now,
        );
        prop_assert_eq!(conflict, Err(BudgetError::BindingConflict));

        let use_work = (res_work * use_work_frac) / 100;
        let use_bytes = (res_bytes * use_bytes_frac) / 100;
        let delta = make_vector(&[(Dimension::Work, use_work), (Dimension::Bytes, use_bytes)]);
        prop_assert_eq!(ledger.record_use(&id, &delta, now), Ok(()));

        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), res_work - use_work);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), use_work);
        prop_assert_eq!(ledger.held(&tenant, Dimension::Bytes), res_bytes - use_bytes);
        prop_assert_eq!(ledger.spent(&tenant, Dimension::Bytes), use_bytes);
        prop_assert_eq!(
            ledger.available(&Scope::Node, Dimension::Work),
            Some(work_limit - res_work)
        );

        // Exceeding reserved amount is refused with no state mutation.
        let over = make_vector(&[(Dimension::Work, (res_work - use_work) + 1)]);
        prop_assert_eq!(
            ledger.record_use(&id, &over, now),
            Err(BudgetError::OverReservation(Dimension::Work))
        );
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), use_work);

        // Closing refunds unused held amounts while keeping spent charged.
        let expected_refund = make_vector(&[
            (Dimension::Work, res_work - use_work),
            (Dimension::Bytes, res_bytes - use_bytes),
        ]);
        prop_assert_eq!(ledger.close(&id), Ok(expected_refund));
        prop_assert!(!ledger.is_open(&id));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), use_work);
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.close(&id), Ok(Vector::new()));

        // Tombstone is retained before expires_at + grace and pruned at expires_at + grace.
        prop_assert_eq!(ledger.prune(expires_at.saturating_add(grace - 1)), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.prune(expires_at.saturating_add(grace)), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
        prop_assert_eq!(ledger.reservation_count(), 0);
    }

    #[test]
    fn scoped_ledger_rejects_invalid_scopes_expiry_and_over_cap_atomically(
        id in any::<ReservationId>(),
        limit in 0u64..=1000,
        now in 1u64..=10_000,
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::PeerSlots), limit);
        let mut ledger = ScopedLedger::new(limits, 10);

        let vec_ok = make_vector(&[(Dimension::PeerSlots, 0)]);

        // Missing Scope::Node.
        prop_assert_eq!(
            ledger.reserve(id, vec_ok.clone(), vec![Scope::Requester(String::from("r"))], now + 10, now),
            Err(BudgetError::MissingNodeScope)
        );

        // Duplicate scope.
        prop_assert_eq!(
            ledger.reserve(id, vec_ok.clone(), vec![Scope::Node, Scope::Node], now + 10, now),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );

        // Expired at now >= expires_at.
        prop_assert_eq!(
            ledger.reserve(id, vec_ok, vec![Scope::Node], now, now),
            Err(BudgetError::Expired)
        );

        // Unconfigured dimension.
        let unconfigured = make_vector(&[(Dimension::Work, 1)]);
        prop_assert_eq!(
            ledger.reserve(id, unconfigured, vec![Scope::Node], now + 10, now),
            Err(BudgetError::NoLimit(Scope::Node, Dimension::Work))
        );

        // Over cap.
        let over_cap = make_vector(&[(Dimension::PeerSlots, limit + 1)]);
        prop_assert_eq!(
            ledger.reserve(id, over_cap, vec![Scope::Node], now + 10, now),
            Err(BudgetError::OverCap(Scope::Node, Dimension::PeerSlots))
        );
        prop_assert_eq!(ledger.reservation_count(), 0);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 0);
    }

    #[test]
    fn child_allocator_enforces_hops_peer_slots_deadline_and_local_use(
        req_bytes in any::<[u8; 32]>(),
        grant_hops in 1u64..=8,
        grant_slots in 2u64..=20,
        grant_work in 10u64..=1000,
        now in 0u64..=10_000,
        ttl in 1u64..=10_000,
    ) {
        let deadline = now.saturating_add(ttl);
        let grant_vec = make_vector(&[
            (Dimension::Hops, grant_hops),
            (Dimension::PeerSlots, grant_slots),
            (Dimension::Work, grant_work),
        ]);
        let grant = Grant {
            request_id: RequestId(req_bytes),
            vector: grant_vec,
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant.clone());

        prop_assert_eq!(alloc.grant(), &grant);
        prop_assert_eq!(alloc.remaining_hops(), grant_hops);
        prop_assert!(alloc.can_forward(now));
        prop_assert!(!alloc.can_forward(deadline));

        // TooDeep rejected.
        let too_deep = make_vector(&[(Dimension::Hops, grant_hops)]);
        prop_assert_eq!(
            alloc.allocate("child-a", too_deep, now),
            Err(AllocError::TooDeep)
        );

        // Expired rejected.
        let child_vec = make_vector(&[
            (Dimension::Hops, grant_hops - 1),
            (Dimension::PeerSlots, 1),
            (Dimension::Work, grant_work / 2),
        ]);
        prop_assert_eq!(
            alloc.allocate("child-a", child_vec.clone(), deadline),
            Err(AllocError::Expired)
        );

        // Valid child allocation consumes child_slots + 1 peer slots and keeps deadline.
        let expected_child_grant = Grant {
            request_id: RequestId(req_bytes),
            vector: child_vec.clone(),
            deadline,
        };
        prop_assert_eq!(
            alloc.allocate("child-a", child_vec.clone(), now),
            Ok(expected_child_grant.clone())
        );
        prop_assert_eq!(alloc.children().len(), 1);
        prop_assert_eq!(
            alloc.remaining().get(&Dimension::PeerSlots).copied(),
            Some(grant_slots - 2)
        );
        prop_assert_eq!(
            alloc.remaining().get(&Dimension::Work).copied(),
            Some(grant_work - (grant_work / 2))
        );

        // Idempotent retry returns exact child grant; different vector conflicts.
        prop_assert_eq!(
            alloc.allocate("child-a", child_vec, now),
            Ok(expected_child_grant)
        );
        let alt_vec = make_vector(&[(Dimension::Hops, 0), (Dimension::Work, 1)]);
        prop_assert_eq!(
            alloc.allocate("child-a", alt_vec, now),
            Err(AllocError::ChildConflict)
        );

        // Local consume rejects Hops and deducts valid Work.
        let bad_local = make_vector(&[(Dimension::Hops, 1)]);
        prop_assert_eq!(
            alloc.consume(&bad_local, now),
            Err(AllocError::OutsideGrant(Dimension::Hops))
        );

        let local_work = grant_work - (grant_work / 2);
        let ok_local = make_vector(&[(Dimension::Work, local_work)]);
        prop_assert_eq!(alloc.consume(&ok_local, now), Ok(()));
        prop_assert_eq!(alloc.remaining().get(&Dimension::Work).copied(), Some(0));
    }
}
