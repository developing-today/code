//! Property-based tests for `federation::slices::b16_fanout_budget`
//! (Run 223 audit, seed `9b1046ec38fa545c`, Refs #10263 #9110 #4406).

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, ReservationId, Scope, ScopedLedger,
    Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn dim_strategy() -> impl Strategy<Value = Dimension> {
    prop_oneof![
        Just(Dimension::Hops),
        Just(Dimension::PeerSlots),
        Just(Dimension::Work),
        Just(Dimension::Bytes),
    ]
}

fn non_hop_dim_strategy() -> impl Strategy<Value = Dimension> {
    prop_oneof![
        Just(Dimension::PeerSlots),
        Just(Dimension::Work),
        Just(Dimension::Bytes),
    ]
}

fn vec_from_counts(hops: u64, slots: u64, work: u64, bytes: u64) -> Vector {
    let mut v = Vector::new();
    v.insert(Dimension::Hops, hops);
    v.insert(Dimension::PeerSlots, slots);
    v.insert(Dimension::Work, work);
    v.insert(Dimension::Bytes, bytes);
    v
}

fn full_limits(
    scopes: &[Scope],
    hops_cap: u64,
    slots_cap: u64,
    work_cap: u64,
    bytes_cap: u64,
) -> BTreeMap<(Scope, Dimension), u64> {
    let mut limits = BTreeMap::new();
    for s in scopes {
        limits.insert((s.clone(), Dimension::Hops), hops_cap);
        limits.insert((s.clone(), Dimension::PeerSlots), slots_cap);
        limits.insert((s.clone(), Dimension::Work), work_cap);
        limits.insert((s.clone(), Dimension::Bytes), bytes_cap);
    }
    limits
}

proptest! {
    /// Verifies that `held + spent <= limit`, `available == limit - (held + spent)`,
    /// `spent` is monotonically non-decreasing, and closing refunds only unused `held`.
    #[test]
    fn prop_scoped_ledger_cap_and_monotonic_spent_invariant(
        cap_work in 1u64..=1_000,
        cap_bytes in 1u64..=10_000,
        req_work in 0u64..=500,
        req_bytes in 0u64..=5_000,
        use_work_frac in 0u64..=100,
        use_bytes_frac in 0u64..=100,
        grace in 1u64..=60,
        res_byte in any::<u8>(),
        req_byte in any::<u8>(),
    ) {
        let scopes = vec![
            Scope::Node,
            Scope::Tenant("tenant-a".to_owned()),
            Scope::Requester("req-a".to_owned()),
            Scope::SupplyingPeer("peer-a".to_owned()),
            Scope::Query(RequestId([req_byte; 32])),
        ];
        let limits = full_limits(&scopes, 16, 64, cap_work, cap_bytes);
        let mut ledger = ScopedLedger::new(limits, grace);
        prop_assert_eq!(ledger.grace(), grace);
        prop_assert_eq!(ledger.reservation_count(), 0);
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 0);

        let id: ReservationId = [res_byte; 32];
        let mut want = Vector::new();
        want.insert(Dimension::Work, req_work);
        want.insert(Dimension::Bytes, req_bytes);

        let res = ledger.reserve(id, want.clone(), scopes.clone(), 100, 10);
        if req_work <= cap_work && req_bytes <= cap_bytes {
            prop_assert_eq!(res, Ok(want));
            prop_assert!(ledger.is_open(&id));
            prop_assert_eq!(ledger.open_reservation_count(), 1);
            prop_assert_eq!(ledger.tombstone_count(), 0);

            let use_work = (req_work.saturating_mul(use_work_frac)) / 100;
            let use_bytes = (req_bytes.saturating_mul(use_bytes_frac)) / 100;
            let mut delta = Vector::new();
            delta.insert(Dimension::Work, use_work);
            delta.insert(Dimension::Bytes, use_bytes);

            let spent_before_work = ledger.spent(&Scope::Node, Dimension::Work);
            let spent_before_bytes = ledger.spent(&Scope::Node, Dimension::Bytes);
            prop_assert_eq!(ledger.record_use(&id, &delta, 20), Ok(()));

            for s in &scopes {
                let held_w = ledger.held(s, Dimension::Work);
                let spent_w = ledger.spent(s, Dimension::Work);
                prop_assert_eq!(held_w, req_work - use_work);
                prop_assert_eq!(spent_w, use_work);
                prop_assert!(spent_w >= spent_before_work);
                prop_assert!(held_w.saturating_add(spent_w) <= cap_work);
                prop_assert_eq!(
                    ledger.available(s, Dimension::Work),
                    Some(cap_work - req_work)
                );

                let held_b = ledger.held(s, Dimension::Bytes);
                let spent_b = ledger.spent(s, Dimension::Bytes);
                prop_assert_eq!(held_b, req_bytes - use_bytes);
                prop_assert_eq!(spent_b, use_bytes);
                prop_assert!(spent_b >= spent_before_bytes);
                prop_assert!(held_b.saturating_add(spent_b) <= cap_bytes);
                prop_assert_eq!(
                    ledger.available(s, Dimension::Bytes),
                    Some(cap_bytes - req_bytes)
                );
            }

            let refund = ledger.close(&id);
            let mut expected_refund = Vector::new();
            expected_refund.insert(Dimension::Work, req_work - use_work);
            expected_refund.insert(Dimension::Bytes, req_bytes - use_bytes);
            prop_assert_eq!(refund, Ok(expected_refund));
            prop_assert!(!ledger.is_open(&id));
            prop_assert_eq!(ledger.open_reservation_count(), 0);
            prop_assert_eq!(ledger.tombstone_count(), 1);
            // Closing again is idempotent and refunds nothing.
            prop_assert_eq!(ledger.close(&id), Ok(Vector::new()));

            for s in &scopes {
                prop_assert_eq!(ledger.held(s, Dimension::Work), 0);
                prop_assert_eq!(ledger.spent(s, Dimension::Work), use_work);
                prop_assert_eq!(
                    ledger.available(s, Dimension::Work),
                    Some(cap_work - use_work)
                );
                prop_assert_eq!(ledger.held(s, Dimension::Bytes), 0);
                prop_assert_eq!(ledger.spent(s, Dimension::Bytes), use_bytes);
                prop_assert_eq!(
                    ledger.available(s, Dimension::Bytes),
                    Some(cap_bytes - use_bytes)
                );
            }
        } else {
            prop_assert!(matches!(res, Err(BudgetError::OverCap(_, _))));
            prop_assert!(!ledger.is_open(&id));
            prop_assert_eq!(ledger.reservation_count(), 0);
            for s in &scopes {
                prop_assert_eq!(ledger.held(s, Dimension::Work), 0);
                prop_assert_eq!(ledger.held(s, Dimension::Bytes), 0);
            }
        }
    }

    /// Verifies idempotent retry for identical bindings and `BindingConflict`
    /// whenever vector, expiry, or scope list differs.
    #[test]
    fn prop_scoped_ledger_idempotent_retry_and_binding_conflict(
        work in 1u64..=200,
        alt_delta in 1u64..=50,
        expires_at in 50u64..=500,
        id_byte in any::<u8>(),
    ) {
        let scopes = vec![Scope::Node, Scope::Tenant("t1".to_owned())];
        let limits = full_limits(&scopes, 10, 10, 500, 500);
        let mut ledger = ScopedLedger::new(limits, 30);
        let id: ReservationId = [id_byte; 32];

        let mut want = Vector::new();
        want.insert(Dimension::Work, work);

        prop_assert_eq!(
            ledger.reserve(id, want.clone(), scopes.clone(), expires_at, 10),
            Ok(want.clone())
        );
        // Exact retry returns the same vector without double-charging held.
        prop_assert_eq!(
            ledger.reserve(id, want.clone(), scopes.clone(), expires_at, 20),
            Ok(want.clone())
        );
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), work);

        // Changed vector triggers BindingConflict.
        let mut alt_vec = Vector::new();
        alt_vec.insert(Dimension::Work, work + alt_delta);
        prop_assert_eq!(
            ledger.reserve(id, alt_vec, scopes.clone(), expires_at, 20),
            Err(BudgetError::BindingConflict)
        );

        // Changed expiry triggers BindingConflict.
        prop_assert_eq!(
            ledger.reserve(id, want.clone(), scopes.clone(), expires_at + 1, 20),
            Err(BudgetError::BindingConflict)
        );

        // Reordered scopes currently trigger BindingConflict (Vec equality).
        let reversed_scopes = vec![Scope::Tenant("t1".to_owned()), Scope::Node];
        prop_assert_eq!(
            ledger.reserve(id, want.clone(), reversed_scopes, expires_at, 20),
            Err(BudgetError::BindingConflict)
        );

        // Held remains unchanged after all conflicts.
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), work);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);
    }

    /// Verifies atomic refusal on missing Node scope, duplicate scope, missing
    /// limit, expiry, and out-of-reservation/over-reservation use.
    #[test]
    fn prop_scoped_ledger_validation_errors_atomic(
        work in 1u64..=100,
        over_extra in 1u64..=100,
        now in 100u64..=1_000,
        dim in dim_strategy(),
        id_byte in any::<u8>(),
    ) {
        let scopes = vec![Scope::Node, Scope::Tenant("t".to_owned())];
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), 200);
        limits.insert((Scope::Tenant("t".to_owned()), Dimension::Work), 200);
        let mut ledger = ScopedLedger::new(limits, 10);
        let id: ReservationId = [id_byte; 32];

        let mut want = Vector::new();
        want.insert(Dimension::Work, work);

        // Missing Scope::Node.
        prop_assert_eq!(
            ledger.reserve(id, want.clone(), vec![Scope::Tenant("t".to_owned())], now + 50, now),
            Err(BudgetError::MissingNodeScope)
        );

        // Duplicate scope.
        prop_assert_eq!(
            ledger.reserve(id, want.clone(), vec![Scope::Node, Scope::Node], now + 50, now),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );

        // Already expired at reserve time.
        prop_assert_eq!(
            ledger.reserve(id, want.clone(), scopes.clone(), now, now),
            Err(BudgetError::Expired)
        );

        // Unconfigured dimension limit.
        if dim != Dimension::Work {
            let mut unlim = Vector::new();
            unlim.insert(dim, 1);
            prop_assert_eq!(
                ledger.reserve(id, unlim, scopes.clone(), now + 50, now),
                Err(BudgetError::NoLimit(Scope::Node, dim))
            );
        }

        // Unknown reservation id for record_use and close.
        prop_assert_eq!(ledger.record_use(&id, &want, now), Err(BudgetError::Unknown));
        prop_assert_eq!(ledger.close(&id), Err(BudgetError::Unknown));

        // Now reserve validly and check record_use guards.
        prop_assert_eq!(
            ledger.reserve(id, want.clone(), scopes, now + 50, now),
            Ok(want)
        );

        let mut over = Vector::new();
        over.insert(Dimension::Work, work + over_extra);
        prop_assert_eq!(
            ledger.record_use(&id, &over, now + 1),
            Err(BudgetError::OverReservation(Dimension::Work))
        );

        if dim != Dimension::Work {
            let mut outside = Vector::new();
            outside.insert(dim, 1);
            prop_assert_eq!(
                ledger.record_use(&id, &outside, now + 1),
                Err(BudgetError::OutsideReservation(dim))
            );
        }

        // Expired record_use leaves held/spent untouched.
        let mut unit = Vector::new();
        unit.insert(Dimension::Work, 1);
        prop_assert_eq!(
            ledger.record_use(&id, &unit, now + 50),
            Err(BudgetError::Expired)
        );
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), work);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);
    }

    /// Verifies expiry closure, tombstone retention through `expires_at + grace`,
    /// and pruning without dropping open reservations.
    #[test]
    fn prop_scoped_ledger_expiry_close_and_tombstone_grace(
        expires_a in 10u64..=500,
        grace in 1u64..=200,
        work in 1u64..=100,
    ) {
        let scopes = vec![Scope::Node];
        let limits = full_limits(&scopes, 10, 10, 500, 500);
        let mut ledger = ScopedLedger::new(limits, grace);

        let id_a: ReservationId = [1u8; 32];
        let id_b: ReservationId = [2u8; 32];
        let mut want = Vector::new();
        want.insert(Dimension::Work, work);

        prop_assert_eq!(
            ledger.reserve(id_a, want.clone(), scopes.clone(), expires_a, 0),
            Ok(want.clone())
        );
        let expires_b = expires_a.saturating_add(grace).saturating_add(100);
        prop_assert_eq!(
            ledger.reserve(id_b, want.clone(), scopes.clone(), expires_b, 0),
            Ok(want.clone())
        );

        // Close expired at expires_a: only id_a closes.
        let closed = ledger.close_expired(expires_a);
        prop_assert_eq!(closed, vec![id_a]);
        prop_assert!(!ledger.is_open(&id_a));
        prop_assert!(ledger.is_open(&id_b));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), work);

        // Reopening id_a while tombstone is active returns Closed.
        prop_assert_eq!(
            ledger.reserve(id_a, want.clone(), scopes.clone(), expires_a, expires_a - 1),
            Err(BudgetError::Closed)
        );

        // Pruning before expires_a + grace drops nothing.
        prop_assert_eq!(ledger.prune(expires_a + grace - 1), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.open_reservation_count(), 1);

        // Pruning at expires_a + grace drops id_a tombstone but preserves open id_b.
        prop_assert_eq!(ledger.prune(expires_a + grace), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert!(ledger.is_open(&id_b));
    }

    /// Verifies `ChildAllocator` hop decay, peer-slot forward overhead (+1 per child),
    /// exact remaining accounting, deadline preservation, and retry idempotence.
    #[test]
    fn prop_child_allocator_partition_and_hop_decay(
        grant_hops in 1u64..=8,
        grant_slots in 2u64..=20,
        grant_work in 10u64..=500,
        grant_bytes in 10u64..=5_000,
        child_slots_a in 0u64..=5,
        child_work_a in 0u64..=200,
        child_bytes_a in 0u64..=2_000,
        deadline in 50u64..=1_000,
        req_byte in any::<u8>(),
    ) {
        let req_id = RequestId([req_byte; 32]);
        let grant = Grant {
            request_id: req_id,
            vector: vec_from_counts(grant_hops, grant_slots, grant_work, grant_bytes),
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant.clone());
        prop_assert_eq!(alloc.grant(), &grant);
        prop_assert_eq!(alloc.remaining_hops(), grant_hops);
        prop_assert!(alloc.can_forward(deadline - 1));
        prop_assert!(!alloc.can_forward(deadline));

        // Asking for child_hops >= grant_hops is always TooDeep.
        let too_deep = vec_from_counts(grant_hops, 0, 0, 0);
        prop_assert_eq!(
            alloc.allocate("child-deep", too_deep, deadline - 1),
            Err(AllocError::TooDeep)
        );

        let child_vec = vec_from_counts(
            grant_hops - 1,
            child_slots_a,
            child_work_a,
            child_bytes_a,
        );
        let fits = child_slots_a + 1 <= grant_slots
            && child_work_a <= grant_work
            && child_bytes_a <= grant_bytes;

        let res = alloc.allocate("child-a", child_vec.clone(), deadline - 1);
        if fits {
            let child_grant = Grant {
                request_id: req_id,
                vector: child_vec.clone(),
                deadline,
            };
            prop_assert_eq!(res, Ok(child_grant.clone()));
            // Exact retry returns the same Grant without charging another peer slot.
            prop_assert_eq!(
                alloc.allocate("child-a", child_vec, deadline - 1),
                Ok(child_grant)
            );
            // Conflicting retry for same child returns ChildConflict.
            let conflict_vec = vec_from_counts(
                grant_hops - 1,
                child_slots_a,
                child_work_a.saturating_add(1),
                child_bytes_a,
            );
            prop_assert_eq!(
                alloc.allocate("child-a", conflict_vec, deadline - 1),
                Err(AllocError::ChildConflict)
            );

            let rem = alloc.remaining();
            prop_assert!(!rem.contains_key(&Dimension::Hops));
            prop_assert_eq!(rem.get(&Dimension::PeerSlots).copied(), Some(grant_slots - child_slots_a - 1));
            prop_assert_eq!(rem.get(&Dimension::Work).copied(), Some(grant_work - child_work_a));
            prop_assert_eq!(rem.get(&Dimension::Bytes).copied(), Some(grant_bytes - child_bytes_a));
            prop_assert_eq!(alloc.children().len(), 1);
            prop_assert_eq!(
                alloc.can_forward(deadline - 1),
                grant_slots - child_slots_a - 1 > 0
            );
        } else {
            prop_assert!(matches!(res, Err(AllocError::Exhausted(_))));
            prop_assert!(alloc.children().is_empty());
        }
    }

    /// Verifies `ChildAllocator::consume` guards (`Hops` rejected, expiry rejected,
    /// exhaustion atomic) and `NoHopsLeft` when `grant.vector[Hops] == 0`.
    #[test]
    fn prop_child_allocator_can_forward_and_consume_guards(
        grant_slots in 1u64..=10,
        grant_work in 1u64..=200,
        consume_amt in 0u64..=300,
        deadline in 10u64..=500,
        dim in non_hop_dim_strategy(),
    ) {
        // Zero-hop grant cannot forward even with available PeerSlots.
        let zero_hop_grant = Grant {
            request_id: RequestId([7u8; 32]),
            vector: vec_from_counts(0, grant_slots, grant_work, 100),
            deadline,
        };
        let mut zero_alloc = ChildAllocator::new(zero_hop_grant);
        prop_assert_eq!(zero_alloc.remaining_hops(), 0);
        prop_assert!(!zero_alloc.can_forward(0));
        prop_assert_eq!(
            zero_alloc.allocate("c1", Vector::new(), 0),
            Err(AllocError::NoHopsLeft)
        );

        // Consuming Hops is always OutsideGrant(Dimension::Hops).
        let mut hops_delta = Vector::new();
        hops_delta.insert(Dimension::Hops, 1);
        prop_assert_eq!(
            zero_alloc.consume(&hops_delta, 0),
            Err(AllocError::OutsideGrant(Dimension::Hops))
        );

        // Consuming at or after deadline is always Expired.
        let mut delta = Vector::new();
        delta.insert(dim, 1);
        prop_assert_eq!(zero_alloc.consume(&delta, deadline), Err(AllocError::Expired));

        // Consuming an arbitrary amount in a non-hop carried dimension.
        let mut d_work = Vector::new();
        d_work.insert(Dimension::Work, consume_amt);
        let res = zero_alloc.consume(&d_work, 0);
        if consume_amt <= grant_work {
            prop_assert_eq!(res, Ok(()));
            prop_assert_eq!(
                zero_alloc.remaining().get(&Dimension::Work).copied(),
                Some(grant_work - consume_amt)
            );
        } else {
            prop_assert_eq!(res, Err(AllocError::Exhausted(Dimension::Work)));
            prop_assert_eq!(
                zero_alloc.remaining().get(&Dimension::Work).copied(),
                Some(grant_work)
            );
        }
    }
}
