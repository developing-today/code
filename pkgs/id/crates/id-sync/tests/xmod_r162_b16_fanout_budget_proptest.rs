//! Property-based tests for `federation::slices::b16_fanout_budget` (Refs #10263).
//!
//! Covers `ScopedLedger` atomic multi-scope reservations, idempotent retries
//! and binding conflicts, monotonic `spent` accounting, unused-held refunds,
//! tombstone grace pruning, and `ChildAllocator` hop-depth and breadth×depth
//! partition conservation invariants.

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, ReservationId, Scope, ScopedLedger,
    Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn vec_from(entries: &[(Dimension, u64)]) -> Vector {
    entries.iter().copied().collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn reserve_validation_idempotency_and_binding_conflict(
        res_id in any::<ReservationId>(),
        req_id in any::<[u8; 32]>(),
        cap_slots in 1u64..100,
        cap_work in 1u64..1_000,
        want_slots in 0u64..=100,
        want_work in 0u64..=1_000,
        now in 0u64..5_000,
        ttl in 1u64..500,
        grace in 1u64..500,
    ) {
        let tenant = Scope::Tenant("t1".to_owned());
        let query = Scope::Query(RequestId(req_id));
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::PeerSlots), cap_slots);
        limits.insert((Scope::Node, Dimension::Work), cap_work);
        limits.insert((tenant.clone(), Dimension::PeerSlots), cap_slots);
        limits.insert((tenant.clone(), Dimension::Work), cap_work);
        limits.insert((query.clone(), Dimension::PeerSlots), cap_slots);
        limits.insert((query.clone(), Dimension::Work), cap_work);

        let mut ledger = ScopedLedger::new(limits, grace);
        prop_assert_eq!(ledger.grace(), grace);

        let v = vec_from(&[
            (Dimension::PeerSlots, want_slots.min(cap_slots)),
            (Dimension::Work, want_work.min(cap_work)),
        ]);
        let expires_at = now + ttl;

        // Missing Scope::Node fails atomically.
        prop_assert_eq!(
            ledger.reserve(res_id, v.clone(), vec![tenant.clone()], expires_at, now),
            Err(BudgetError::MissingNodeScope)
        );
        // Duplicate scope fails atomically.
        prop_assert_eq!(
            ledger.reserve(
                res_id,
                v.clone(),
                vec![Scope::Node, Scope::Node],
                expires_at,
                now,
            ),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );
        // Expired reservation fails atomically.
        prop_assert_eq!(
            ledger.reserve(res_id, v.clone(), vec![Scope::Node], now, now),
            Err(BudgetError::Expired)
        );
        // Unconfigured dimension limit fails with NoLimit.
        let unconfigured = vec_from(&[(Dimension::Bytes, 1)]);
        prop_assert_eq!(
            ledger.reserve(res_id, unconfigured, vec![Scope::Node], expires_at, now),
            Err(BudgetError::NoLimit(Scope::Node, Dimension::Bytes))
        );
        // Over cap fails with OverCap without changing held/spent.
        let over = vec_from(&[(Dimension::PeerSlots, cap_slots + 1)]);
        prop_assert_eq!(
            ledger.reserve(res_id, over, vec![Scope::Node], expires_at, now),
            Err(BudgetError::OverCap(Scope::Node, Dimension::PeerSlots))
        );
        prop_assert_eq!(ledger.reservation_count(), 0);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 0);

        // Valid reservation succeeds.
        let scopes = vec![Scope::Node, tenant.clone(), query.clone()];
        prop_assert_eq!(
            ledger.reserve(res_id, v.clone(), scopes.clone(), expires_at, now),
            Ok(v.clone())
        );
        prop_assert!(ledger.is_open(&res_id));
        prop_assert_eq!(ledger.open_reservation_count(), 1);

        // Exact retry is idempotent and does not double-charge held.
        let held_before = ledger.held(&Scope::Node, Dimension::PeerSlots);
        prop_assert_eq!(
            ledger.reserve(res_id, v.clone(), scopes.clone(), expires_at, now),
            Ok(v)
        );
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), held_before);
        prop_assert_eq!(ledger.open_reservation_count(), 1);

        // Altered binding for same id fails with BindingConflict.
        let alt_vec = vec_from(&[(Dimension::PeerSlots, 0)]);
        prop_assert_eq!(
            ledger.reserve(res_id, alt_vec, scopes, expires_at, now),
            Err(BudgetError::BindingConflict)
        );
    }

    #[test]
    fn record_use_and_close_preserve_cap_monotonic_spent_and_refund_unused(
        res_id in any::<ReservationId>(),
        cap_work in 10u64..1_000,
        cap_bytes in 10u64..1_000,
        res_work in 1u64..=1_000,
        res_bytes in 1u64..=1_000,
        use_work_frac in 0u64..=100,
        use_bytes_frac in 0u64..=100,
        now in 0u64..5_000,
    ) {
        let w = res_work.min(cap_work);
        let b = res_bytes.min(cap_bytes);
        let used_w = (w * use_work_frac) / 100;
        let used_b = (b * use_bytes_frac) / 100;

        let tenant = Scope::Tenant("t-alpha".to_owned());
        let mut limits = BTreeMap::new();
        for s in [&Scope::Node, &tenant] {
            limits.insert((s.clone(), Dimension::Work), cap_work);
            limits.insert((s.clone(), Dimension::Bytes), cap_bytes);
        }
        let mut ledger = ScopedLedger::new(limits, 50);

        let reserved = vec_from(&[(Dimension::Work, w), (Dimension::Bytes, b)]);
        let scopes = vec![Scope::Node, tenant.clone()];
        prop_assert_eq!(
            ledger.reserve(res_id, reserved.clone(), scopes.clone(), now + 100, now),
            Ok(reserved)
        );

        // OutsideReservation and OverReservation fail atomically.
        let bad_dim = vec_from(&[(Dimension::PeerSlots, 1)]);
        prop_assert_eq!(
            ledger.record_use(&res_id, &bad_dim, now + 1),
            Err(BudgetError::OutsideReservation(Dimension::PeerSlots))
        );
        let over_use = vec_from(&[(Dimension::Work, w + 1)]);
        prop_assert_eq!(
            ledger.record_use(&res_id, &over_use, now + 1),
            Err(BudgetError::OverReservation(Dimension::Work))
        );

        // Valid partial use moves amount from held to spent across all scopes.
        let delta = vec_from(&[(Dimension::Work, used_w), (Dimension::Bytes, used_b)]);
        prop_assert_eq!(ledger.record_use(&res_id, &delta, now + 1), Ok(()));

        for s in [&Scope::Node, &tenant] {
            prop_assert_eq!(ledger.held(s, Dimension::Work), w - used_w);
            prop_assert_eq!(ledger.spent(s, Dimension::Work), used_w);
            prop_assert_eq!(ledger.held(s, Dimension::Bytes), b - used_b);
            prop_assert_eq!(ledger.spent(s, Dimension::Bytes), used_b);
            prop_assert_eq!(ledger.available(s, Dimension::Work), Some(cap_work - w));
            prop_assert_eq!(ledger.available(s, Dimension::Bytes), Some(cap_bytes - b));
        }

        // Closing refunds unused held while spent remains permanently charged.
        let refund = ledger.close(&res_id);
        prop_assert_eq!(
            refund,
            Ok(vec_from(&[
                (Dimension::Work, w - used_w),
                (Dimension::Bytes, b - used_b),
            ]))
        );
        prop_assert!(!ledger.is_open(&res_id));
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);

        // Second close refunds nothing; closed reservation rejects further use or re-open.
        prop_assert_eq!(ledger.close(&res_id), Ok(Vector::new()));
        prop_assert_eq!(
            ledger.record_use(&res_id, &delta, now + 2),
            Err(BudgetError::Closed)
        );
        prop_assert_eq!(
            ledger.reserve(res_id, vec_from(&[(Dimension::Work, w), (Dimension::Bytes, b)]), scopes, now + 100, now + 2),
            Err(BudgetError::Closed)
        );

        for s in [&Scope::Node, &tenant] {
            prop_assert_eq!(ledger.held(s, Dimension::Work), 0);
            prop_assert_eq!(ledger.spent(s, Dimension::Work), used_w);
            prop_assert_eq!(ledger.available(s, Dimension::Work), Some(cap_work - used_w));
        }
    }

    #[test]
    fn close_expired_and_prune_respect_grace_window(
        id1 in any::<ReservationId>(),
        id2 in any::<ReservationId>(),
        now in 10u64..5_000,
        ttl1 in 1u64..200,
        ttl2 in 201u64..400,
        grace in 1u64..300,
    ) {
        prop_assume!(id1 != id2);
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), 100);
        let mut ledger = ScopedLedger::new(limits, grace);

        let v = vec_from(&[(Dimension::Work, 10)]);
        let exp1 = now + ttl1;
        let exp2 = now + ttl2;
        prop_assert_eq!(ledger.reserve(id1, v.clone(), vec![Scope::Node], exp1, now), Ok(v.clone()));
        prop_assert_eq!(ledger.reserve(id2, v.clone(), vec![Scope::Node], exp2, now), Ok(v));

        // Open reservations are never pruned.
        prop_assert_eq!(ledger.prune(exp2 + grace + 100), 0);
        prop_assert_eq!(ledger.open_reservation_count(), 2);

        // At exp1, only id1 expires.
        prop_assert_eq!(ledger.close_expired(exp1), vec![id1]);
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 10);

        // Before exp1 + grace, tombstone is retained.
        prop_assert_eq!(ledger.prune(exp1 + grace - 1), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);

        // At exp1 + grace, tombstone is pruned while open id2 remains.
        prop_assert_eq!(ledger.prune(exp1 + grace), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
        prop_assert_eq!(ledger.open_reservation_count(), 1);
    }

    #[test]
    fn child_allocator_enforces_hops_peer_slots_and_partition_conservation(
        req_id in any::<[u8; 32]>(),
        grant_hops in 1u64..10,
        grant_slots in 2u64..30,
        grant_work in 10u64..500,
        deadline in 50u64..5_000,
        c1_slots in 0u64..10,
        c1_work in 0u64..200,
        local_work in 0u64..100,
    ) {
        let grant_vec = vec_from(&[
            (Dimension::Hops, grant_hops),
            (Dimension::PeerSlots, grant_slots),
            (Dimension::Work, grant_work),
        ]);
        let grant = Grant {
            request_id: RequestId(req_id),
            vector: grant_vec,
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);
        let now = deadline - 1;

        prop_assert_eq!(alloc.remaining_hops(), grant_hops);
        prop_assert!(alloc.can_forward(now));
        prop_assert!(!alloc.can_forward(deadline));

        // Allocate child-1 with bounded slots (remember +1 for the forward itself) and work.
        let s1 = c1_slots.min(grant_slots - 1);
        let w1 = c1_work.min(grant_work);
        let c1_vec = vec_from(&[
            (Dimension::Hops, grant_hops - 1),
            (Dimension::PeerSlots, s1),
            (Dimension::Work, w1),
        ]);
        let g1 = alloc.allocate("child-1", c1_vec.clone(), now);
        prop_assert_eq!(
            g1,
            Ok(Grant {
                request_id: RequestId(req_id),
                vector: c1_vec.clone(),
                deadline,
            })
        );

        // Exact retry for child-1 is idempotent; different vector conflicts.
        prop_assert_eq!(
            alloc.allocate("child-1", c1_vec, now),
            Ok(Grant {
                request_id: RequestId(req_id),
                vector: vec_from(&[
                    (Dimension::Hops, grant_hops - 1),
                    (Dimension::PeerSlots, s1),
                    (Dimension::Work, w1),
                ]),
                deadline,
            })
        );
        prop_assert_eq!(
            alloc.allocate("child-1", vec_from(&[(Dimension::Hops, 0)]), now),
            Err(AllocError::ChildConflict)
        );

        // Consume local work within remaining work.
        let rem_work_before = grant_work - w1;
        let lw = local_work.min(rem_work_before);
        prop_assert_eq!(
            alloc.consume(&vec_from(&[(Dimension::Work, lw)]), now),
            Ok(())
        );

        // Conservation invariant across PeerSlots and Work.
        let rem = alloc.remaining();
        prop_assert_eq!(
            rem.get(&Dimension::PeerSlots).copied().unwrap_or(0) + s1 + 1,
            grant_slots
        );
        prop_assert_eq!(
            rem.get(&Dimension::Work).copied().unwrap_or(0) + w1 + lw,
            grant_work
        );
        prop_assert_eq!(alloc.children().len(), 1);
    }

    #[test]
    fn child_allocator_rejects_expired_no_hops_too_deep_and_exhausted_atomically(
        req_id in any::<[u8; 32]>(),
        deadline in 10u64..5_000,
        grant_hops in 1u64..8,
        grant_slots in 1u64..10,
    ) {
        // Zero-hop grant cannot forward.
        let zero_hop = ChildAllocator::new(Grant {
            request_id: RequestId(req_id),
            vector: vec_from(&[(Dimension::Hops, 0), (Dimension::PeerSlots, grant_slots)]),
            deadline,
        });
        prop_assert!(!zero_hop.can_forward(deadline - 1));
        let mut zh = zero_hop;
        prop_assert_eq!(
            zh.allocate("c", vec_from(&[(Dimension::Hops, 0)]), deadline - 1),
            Err(AllocError::NoHopsLeft)
        );

        let mut alloc = ChildAllocator::new(Grant {
            request_id: RequestId(req_id),
            vector: vec_from(&[
                (Dimension::Hops, grant_hops),
                (Dimension::PeerSlots, grant_slots),
            ]),
            deadline,
        });
        let rem_before = alloc.remaining();

        // Expired allocate and consume fail with Expired.
        prop_assert_eq!(
            alloc.allocate("c", vec_from(&[(Dimension::Hops, 0)]), deadline),
            Err(AllocError::Expired)
        );
        prop_assert_eq!(
            alloc.consume(&vec_from(&[(Dimension::PeerSlots, 1)]), deadline),
            Err(AllocError::Expired)
        );
        // TooDeep when child requests >= grant_hops.
        prop_assert_eq!(
            alloc.allocate("c", vec_from(&[(Dimension::Hops, grant_hops)]), deadline - 1),
            Err(AllocError::TooDeep)
        );
        // Consuming Hops or uncarried dimension fails with OutsideGrant.
        prop_assert_eq!(
            alloc.consume(&vec_from(&[(Dimension::Hops, 1)]), deadline - 1),
            Err(AllocError::OutsideGrant(Dimension::Hops))
        );
        prop_assert_eq!(
            alloc.consume(&vec_from(&[(Dimension::Bytes, 1)]), deadline - 1),
            Err(AllocError::OutsideGrant(Dimension::Bytes))
        );
        // Exceeding PeerSlots fails with Exhausted.
        prop_assert_eq!(
            alloc.allocate(
                "c",
                vec_from(&[
                    (Dimension::Hops, grant_hops - 1),
                    (Dimension::PeerSlots, grant_slots),
                ]),
                deadline - 1,
            ),
            Err(AllocError::Exhausted(Dimension::PeerSlots))
        );

        // None of the refusals mutated state.
        prop_assert_eq!(alloc.remaining(), rem_before);
        prop_assert!(alloc.children().is_empty());
    }
}
