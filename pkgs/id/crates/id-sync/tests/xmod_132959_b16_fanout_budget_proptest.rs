//! Property-based integration tests for `b16_fanout_budget` (`ScopedLedger` and `ChildAllocator`).
//!
//! Refs #10263.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, ReservationId, Scope, ScopedLedger,
    Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn make_vec(entries: &[(Dimension, u64)]) -> Vector {
    let mut vec = Vector::new();
    for &(dim, amount) in entries {
        vec.insert(dim, amount);
    }
    vec
}

fn make_limits(scopes: &[Scope], caps: &[(Dimension, u64)]) -> BTreeMap<(Scope, Dimension), u64> {
    let mut limits = BTreeMap::new();
    for scope in scopes {
        for &(dim, cap) in caps {
            limits.insert((scope.clone(), dim), cap);
        }
    }
    limits
}

proptest! {
    #[test]
    fn scoped_ledger_reserve_validation_and_retry_idempotence(
        id_byte in any::<u8>(),
        req_byte in any::<u8>(),
        cap_slots in 10u64..=200,
        cap_work in 10u64..=500,
        want_slots in 1u64..=10,
        want_work in 1u64..=10,
        now in 1u64..=1_000,
        ttl in 1u64..=500,
        grace in 1u64..=200,
    ) {
        let id: ReservationId = [id_byte; 32];
        let query_scope = Scope::Query(RequestId([req_byte; 32]));
        let requester_scope = Scope::Requester(format!("req-{req_byte}"));
        let peer_scope = Scope::SupplyingPeer(format!("peer-{id_byte}"));
        let tenant_scope = Scope::Tenant(format!("tenant-{req_byte}"));
        let all_scopes = vec![
            Scope::Node,
            query_scope.clone(),
            requester_scope.clone(),
            peer_scope.clone(),
            tenant_scope.clone(),
        ];

        let limits = make_limits(
            &all_scopes,
            &[(Dimension::PeerSlots, cap_slots), (Dimension::Work, cap_work)],
        );
        let mut ledger = ScopedLedger::new(limits, grace);
        prop_assert_eq!(ledger.grace(), grace);

        let expires_at = now + ttl;
        let vec = make_vec(&[(Dimension::PeerSlots, want_slots), (Dimension::Work, want_work)]);

        // Missing Scope::Node must be rejected with zero state change.
        prop_assert_eq!(
            ledger.reserve(id, vec.clone(), vec![tenant_scope.clone()], expires_at, now),
            Err(BudgetError::MissingNodeScope)
        );
        // Duplicate scope must be rejected with zero state change.
        prop_assert_eq!(
            ledger.reserve(id, vec.clone(), vec![Scope::Node, Scope::Node], expires_at, now),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );
        // Expired request must be rejected with zero state change.
        prop_assert_eq!(
            ledger.reserve(id, vec.clone(), all_scopes.clone(), now, now),
            Err(BudgetError::Expired)
        );
        // Unconfigured dimension must return NoLimit.
        let unconfigured = make_vec(&[(Dimension::Bytes, 1)]);
        prop_assert_eq!(
            ledger.reserve(id, unconfigured, all_scopes.clone(), expires_at, now),
            Err(BudgetError::NoLimit(Scope::Node, Dimension::Bytes))
        );
        // Over-cap request must return OverCap and leave state untouched.
        let over_cap = make_vec(&[(Dimension::PeerSlots, cap_slots + 1)]);
        prop_assert_eq!(
            ledger.reserve(id, over_cap, all_scopes.clone(), expires_at, now),
            Err(BudgetError::OverCap(Scope::Node, Dimension::PeerSlots))
        );
        prop_assert_eq!(ledger.reservation_count(), 0);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::PeerSlots), 0);

        // Valid reservation charges every scope atomically.
        let reserved = ledger.reserve(id, vec.clone(), all_scopes.clone(), expires_at, now);
        prop_assert_eq!(reserved, Ok(vec.clone()));
        prop_assert!(ledger.is_open(&id));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
        for scope in &all_scopes {
            prop_assert_eq!(ledger.held(scope, Dimension::PeerSlots), want_slots);
            prop_assert_eq!(ledger.held(scope, Dimension::Work), want_work);
            prop_assert_eq!(ledger.spent(scope, Dimension::PeerSlots), 0);
            prop_assert_eq!(
                ledger.available(scope, Dimension::PeerSlots),
                Some(cap_slots - want_slots)
            );
            prop_assert_eq!(
                ledger.available(scope, Dimension::Work),
                Some(cap_work - want_work)
            );
        }

        // Exact retry is idempotent and does not mint additional held budget.
        let retry = ledger.reserve(id, vec.clone(), all_scopes.clone(), expires_at, now);
        prop_assert_eq!(retry, Ok(vec));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), want_slots);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want_work);

        // Conflicting binding (different vector or different expiry) is refused.
        let diff_vec = make_vec(&[(Dimension::PeerSlots, want_slots + 1)]);
        prop_assert_eq!(
            ledger.reserve(id, diff_vec, all_scopes.clone(), expires_at, now),
            Err(BudgetError::BindingConflict)
        );
        prop_assert_eq!(
            ledger.reserve(
                id,
                make_vec(&[(Dimension::PeerSlots, want_slots), (Dimension::Work, want_work)]),
                all_scopes,
                expires_at + 1,
                now,
            ),
            Err(BudgetError::BindingConflict)
        );
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), want_slots);
    }

    #[test]
    fn scoped_ledger_use_and_close_conservation(
        id_byte in any::<u8>(),
        cap_work in 50u64..=500,
        cap_bytes in 50u64..=500,
        res_work in 10u64..=50,
        res_bytes in 10u64..=50,
        use_work_frac1 in 0u64..=5,
        use_work_frac2 in 0u64..=5,
        use_bytes in 0u64..=10,
        now in 1u64..=1_000,
        ttl in 10u64..=500,
    ) {
        let id: ReservationId = [id_byte; 32];
        let unknown_id: ReservationId = [id_byte.wrapping_add(1); 32];
        let tenant = Scope::Tenant("t-alpha".to_owned());
        let scopes = vec![Scope::Node, tenant.clone()];
        let limits = make_limits(
            &scopes,
            &[(Dimension::Work, cap_work), (Dimension::Bytes, cap_bytes)],
        );
        let mut ledger = ScopedLedger::new(limits, 60);
        let expires_at = now + ttl;
        let reserved = make_vec(&[(Dimension::Work, res_work), (Dimension::Bytes, res_bytes)]);

        prop_assert_eq!(
            ledger.reserve(id, reserved.clone(), scopes.clone(), expires_at, now),
            Ok(reserved)
        );

        // Unknown id refusals.
        prop_assert_eq!(
            ledger.record_use(&unknown_id, &make_vec(&[(Dimension::Work, 1)]), now),
            Err(BudgetError::Unknown)
        );
        prop_assert_eq!(ledger.close(&unknown_id), Err(BudgetError::Unknown));

        // OutsideReservation and OverReservation refusals must not mutate held or spent.
        prop_assert_eq!(
            ledger.record_use(&id, &make_vec(&[(Dimension::Hops, 1)]), now),
            Err(BudgetError::OutsideReservation(Dimension::Hops))
        );
        prop_assert_eq!(
            ledger.record_use(&id, &make_vec(&[(Dimension::Work, res_work + 1)]), now),
            Err(BudgetError::OverReservation(Dimension::Work))
        );
        prop_assert_eq!(
            ledger.record_use(&id, &make_vec(&[(Dimension::Work, 1)]), expires_at),
            Err(BudgetError::Expired)
        );

        // Record two monotonic partial uses.
        let delta1 = make_vec(&[
            (Dimension::Work, use_work_frac1),
            (Dimension::Bytes, use_bytes),
        ]);
        prop_assert_eq!(ledger.record_use(&id, &delta1, now), Ok(()));
        let spent_after_1 = ledger.spent(&Scope::Node, Dimension::Work);
        prop_assert_eq!(spent_after_1, use_work_frac1);

        let delta2 = make_vec(&[(Dimension::Work, use_work_frac2)]);
        prop_assert_eq!(ledger.record_use(&id, &delta2, now + 1), Ok(()));
        let total_work_used = use_work_frac1 + use_work_frac2;
        prop_assert!(ledger.spent(&Scope::Node, Dimension::Work) >= spent_after_1);

        for scope in &scopes {
            let held_w = ledger.held(scope, Dimension::Work);
            let spent_w = ledger.spent(scope, Dimension::Work);
            let held_b = ledger.held(scope, Dimension::Bytes);
            let spent_b = ledger.spent(scope, Dimension::Bytes);
            prop_assert_eq!(held_w, res_work - total_work_used);
            prop_assert_eq!(spent_w, total_work_used);
            prop_assert!(held_w + spent_w <= cap_work);
            prop_assert_eq!(held_b, res_bytes - use_bytes);
            prop_assert_eq!(spent_b, use_bytes);
            prop_assert!(held_b + spent_b <= cap_bytes);
        }

        // Closing refunds only unused held amounts; spent stays charged permanently.
        let expected_refund = make_vec(&[
            (Dimension::Work, res_work - total_work_used),
            (Dimension::Bytes, res_bytes - use_bytes),
        ]);
        prop_assert_eq!(ledger.close(&id), Ok(expected_refund));
        prop_assert!(!ledger.is_open(&id));
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.reservation_count(), 1);

        for scope in &scopes {
            prop_assert_eq!(ledger.held(scope, Dimension::Work), 0);
            prop_assert_eq!(ledger.spent(scope, Dimension::Work), total_work_used);
            prop_assert_eq!(
                ledger.available(scope, Dimension::Work),
                Some(cap_work - total_work_used)
            );
            prop_assert_eq!(ledger.held(scope, Dimension::Bytes), 0);
            prop_assert_eq!(ledger.spent(scope, Dimension::Bytes), use_bytes);
            prop_assert_eq!(
                ledger.available(scope, Dimension::Bytes),
                Some(cap_bytes - use_bytes)
            );
        }

        // Second close refunds nothing; closed reservation cannot be used or reopened.
        prop_assert_eq!(ledger.close(&id), Ok(Vector::new()));
        prop_assert_eq!(
            ledger.record_use(&id, &make_vec(&[(Dimension::Work, 0)]), now + 2),
            Err(BudgetError::Closed)
        );
        prop_assert_eq!(
            ledger.reserve(
                id,
                make_vec(&[(Dimension::Work, res_work), (Dimension::Bytes, res_bytes)]),
                scopes,
                expires_at,
                now + 2,
            ),
            Err(BudgetError::Closed)
        );
    }

    #[test]
    fn scoped_ledger_expiry_and_tombstone_prune_lifecycle(
        cap in 10u64..=100,
        now in 1u64..=500,
        ttl1 in 1u64..=100,
        ttl_gap in 1u64..=100,
        grace in 1u64..=200,
    ) {
        let id1: ReservationId = [1u8; 32];
        let id2: ReservationId = [2u8; 32];
        let id3: ReservationId = [3u8; 32];
        let limits = make_limits(&[Scope::Node], &[(Dimension::PeerSlots, cap)]);
        let mut ledger = ScopedLedger::new(limits, grace);

        let exp1 = now + ttl1;
        let exp2 = exp1 + ttl_gap;
        let half = cap / 2;
        let rem = cap - half;

        prop_assert!(ledger
            .reserve(
                id1,
                make_vec(&[(Dimension::PeerSlots, half)]),
                vec![Scope::Node],
                exp1,
                now,
            )
            .is_ok());
        prop_assert!(ledger
            .reserve(
                id2,
                make_vec(&[(Dimension::PeerSlots, rem)]),
                vec![Scope::Node],
                exp2,
                now,
            )
            .is_ok());
        prop_assert_eq!(ledger.available(&Scope::Node, Dimension::PeerSlots), Some(0));

        // At exp1, close_expired closes only id1.
        let closed = ledger.close_expired(exp1);
        prop_assert_eq!(closed, vec![id1]);
        prop_assert!(!ledger.is_open(&id1));
        prop_assert!(ledger.is_open(&id2));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.available(&Scope::Node, Dimension::PeerSlots), Some(half));

        // Tombstone is retained strictly before exp1 + grace.
        prop_assert_eq!(ledger.prune(exp1 + grace - 1), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);

        // At exp1 + grace, id1 tombstone is pruned; open id2 is never pruned even past exp2 + grace.
        let dropped = ledger.prune(exp2 + grace);
        prop_assert_eq!(dropped, 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert!(ledger.is_open(&id2));

        // Reserve at exp2 triggers automatic reclamation of expired id2 when cap is tight.
        let full_vec = make_vec(&[(Dimension::PeerSlots, cap)]);
        let reclaimed = ledger.reserve(id3, full_vec.clone(), vec![Scope::Node], exp2 + 50, exp2);
        prop_assert_eq!(reclaimed, Ok(full_vec));
        prop_assert!(!ledger.is_open(&id2));
        prop_assert!(ledger.is_open(&id3));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.available(&Scope::Node, Dimension::PeerSlots), Some(0));
    }

    #[test]
    fn child_allocator_partition_conservation_and_hop_decay(
        req_byte in any::<u8>(),
        parent_hops in 1u64..=10,
        c1_slots in 0u64..=20,
        c2_slots in 0u64..=20,
        local_slots in 0u64..=10,
        extra_slots in 0u64..=10,
        c1_work in 0u64..=100,
        c2_work in 0u64..=100,
        local_work in 0u64..=100,
        extra_work in 0u64..=100,
        c1_bytes in 0u64..=500,
        c2_bytes in 0u64..=500,
        local_bytes in 0u64..=500,
        extra_bytes in 0u64..=500,
        now in 1u64..=1_000,
        ttl in 1u64..=500,
    ) {
        let deadline = now + ttl;
        let total_slots = c1_slots + c2_slots + local_slots + extra_slots + 2;
        let total_work = c1_work + c2_work + local_work + extra_work;
        let total_bytes = c1_bytes + c2_bytes + local_bytes + extra_bytes;

        let grant = Grant {
            request_id: RequestId([req_byte; 32]),
            vector: make_vec(&[
                (Dimension::Hops, parent_hops),
                (Dimension::PeerSlots, total_slots),
                (Dimension::Work, total_work),
                (Dimension::Bytes, total_bytes),
            ]),
            deadline,
        };

        let mut alloc = ChildAllocator::new(grant.clone());
        prop_assert_eq!(alloc.grant(), &grant);
        prop_assert_eq!(alloc.remaining_hops(), parent_hops);
        prop_assert!(alloc.can_forward(now));
        prop_assert!(!alloc.can_forward(deadline));

        let child_hops = parent_hops - 1;
        let v1 = make_vec(&[
            (Dimension::Hops, child_hops),
            (Dimension::PeerSlots, c1_slots),
            (Dimension::Work, c1_work),
            (Dimension::Bytes, c1_bytes),
        ]);
        let g1 = alloc.allocate("peer-1", v1.clone(), now);
        prop_assert_eq!(
            g1,
            Ok(Grant {
                request_id: grant.request_id,
                vector: v1,
                deadline,
            })
        );

        let v2 = make_vec(&[
            (Dimension::Hops, child_hops),
            (Dimension::PeerSlots, c2_slots),
            (Dimension::Work, c2_work),
            (Dimension::Bytes, c2_bytes),
        ]);
        let g2 = alloc.allocate("peer-2", v2.clone(), now);
        prop_assert_eq!(
            g2,
            Ok(Grant {
                request_id: grant.request_id,
                vector: v2,
                deadline,
            })
        );

        let local_delta = make_vec(&[
            (Dimension::PeerSlots, local_slots),
            (Dimension::Work, local_work),
            (Dimension::Bytes, local_bytes),
        ]);
        prop_assert_eq!(alloc.consume(&local_delta, now), Ok(()));

        let rem = alloc.remaining();
        prop_assert!(!rem.contains_key(&Dimension::Hops));
        prop_assert_eq!(rem.get(&Dimension::PeerSlots).copied(), Some(extra_slots));
        prop_assert_eq!(rem.get(&Dimension::Work).copied(), Some(extra_work));
        prop_assert_eq!(rem.get(&Dimension::Bytes).copied(), Some(extra_bytes));
        prop_assert_eq!(alloc.children().len(), 2);
        prop_assert_eq!(alloc.can_forward(now), extra_slots > 0);
    }

    #[test]
    fn child_allocator_retry_conflict_and_refusal_atomicity(
        req_byte in any::<u8>(),
        parent_hops in 1u64..=8,
        child_slots in 0u64..=10,
        child_work in 0u64..=100,
        now in 1u64..=1_000,
        ttl in 1u64..=500,
    ) {
        let deadline = now + ttl;
        let request_id = RequestId([req_byte; 32]);

        // Zero-hop grant cannot forward.
        let zero_hop_grant = Grant {
            request_id,
            vector: make_vec(&[(Dimension::Hops, 0), (Dimension::PeerSlots, 5)]),
            deadline,
        };
        let mut zero_alloc = ChildAllocator::new(zero_hop_grant);
        prop_assert!(!zero_alloc.can_forward(now));
        prop_assert_eq!(
            zero_alloc.allocate("peer-z", make_vec(&[(Dimension::Hops, 0)]), now),
            Err(AllocError::NoHopsLeft)
        );

        // Normal grant with Hops, PeerSlots, Work (no Bytes).
        let grant = Grant {
            request_id,
            vector: make_vec(&[
                (Dimension::Hops, parent_hops),
                (Dimension::PeerSlots, child_slots + 1),
                (Dimension::Work, child_work),
            ]),
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);

        // Expired allocate and consume.
        let valid_child = make_vec(&[
            (Dimension::Hops, parent_hops - 1),
            (Dimension::PeerSlots, child_slots),
            (Dimension::Work, child_work),
        ]);
        prop_assert_eq!(
            alloc.allocate("peer-a", valid_child.clone(), deadline),
            Err(AllocError::Expired)
        );
        prop_assert_eq!(
            alloc.consume(&make_vec(&[(Dimension::Work, 0)]), deadline),
            Err(AllocError::Expired)
        );

        // TooDeep refusal.
        prop_assert_eq!(
            alloc.allocate("peer-a", make_vec(&[(Dimension::Hops, parent_hops)]), now),
            Err(AllocError::TooDeep)
        );

        // OutsideGrant refusals (Hops in consume, uncarried Bytes in allocate/consume).
        prop_assert_eq!(
            alloc.consume(&make_vec(&[(Dimension::Hops, 1)]), now),
            Err(AllocError::OutsideGrant(Dimension::Hops))
        );
        prop_assert_eq!(
            alloc.consume(&make_vec(&[(Dimension::Bytes, 1)]), now),
            Err(AllocError::OutsideGrant(Dimension::Bytes))
        );
        prop_assert_eq!(
            alloc.allocate(
                "peer-a",
                make_vec(&[(Dimension::Hops, parent_hops - 1), (Dimension::Bytes, 1)]),
                now,
            ),
            Err(AllocError::OutsideGrant(Dimension::Bytes))
        );

        // Exhausted refusal on PeerSlots (asking for child_slots + 1 plus 1 forward slot).
        prop_assert_eq!(
            alloc.allocate(
                "peer-a",
                make_vec(&[
                    (Dimension::Hops, parent_hops - 1),
                    (Dimension::PeerSlots, child_slots + 1),
                ]),
                now,
            ),
            Err(AllocError::Exhausted(Dimension::PeerSlots))
        );
        prop_assert!(alloc.children().is_empty());

        // Valid allocation succeeds and consumes all remaining PeerSlots and Work.
        let first = alloc.allocate("peer-a", valid_child.clone(), now);
        prop_assert_eq!(
            first,
            Ok(Grant {
                request_id,
                vector: valid_child.clone(),
                deadline,
            })
        );
        prop_assert!(!alloc.can_forward(now));

        // Exact retry succeeds idempotently without needing another PeerSlot.
        let retry = alloc.allocate("peer-a", valid_child, now);
        prop_assert!(retry.is_ok());
        prop_assert_eq!(alloc.children().len(), 1);

        // Conflicting allocation for same child returns ChildConflict.
        let conflict = make_vec(&[
            (Dimension::Hops, parent_hops - 1),
            (Dimension::PeerSlots, child_slots),
            (Dimension::Work, child_work.saturating_add(1)),
        ]);
        prop_assert_eq!(
            alloc.allocate("peer-a", conflict, now),
            Err(AllocError::ChildConflict)
        );
    }
}
