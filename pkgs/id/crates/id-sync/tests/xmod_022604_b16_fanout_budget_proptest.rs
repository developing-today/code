#![forbid(unsafe_code)]
//! Property-based integration tests for `id_sync::federation::slices::b16_fanout_budget`
//! (`ScopedLedger` and `ChildAllocator`, Refs #10263).

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, ReservationId, Scope, ScopedLedger,
    Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn make_vec(entries: &[(Dimension, u64)]) -> Vector {
    let mut vec = Vector::new();
    for &(dim, val) in entries {
        vec.insert(dim, val);
    }
    vec
}

fn make_limits(
    scopes: &[Scope],
    dims: &[(Dimension, u64)],
) -> BTreeMap<(Scope, Dimension), u64> {
    let mut limits = BTreeMap::new();
    for scope in scopes {
        for &(dim, cap) in dims {
            limits.insert((scope.clone(), dim), cap);
        }
    }
    limits
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn ledger_reserve_refuses_invalid_inputs_atomically(
        peer_slots in 1u64..100,
        work in 1u64..100,
        expires_at in 10u64..1000,
        past_offset in 0u64..500,
        id_byte in any::<u8>(),
    ) {
        let tenant = Scope::Tenant("tenant-a".to_owned());
        let scopes_cfg = [Scope::Node, tenant.clone()];
        let limits = make_limits(
            &scopes_cfg,
            &[(Dimension::PeerSlots, 200), (Dimension::Work, 200)],
        );
        let mut ledger = ScopedLedger::new(limits, 30);
        let id: ReservationId = [id_byte; 32];
        let vec = make_vec(&[(Dimension::PeerSlots, peer_slots), (Dimension::Work, work)]);

        // Duplicate scope must fail without mutating ledger.
        let dup_err = ledger.reserve(
            id,
            vec.clone(),
            vec![Scope::Node, Scope::Node],
            expires_at,
            0,
        );
        prop_assert_eq!(dup_err, Err(BudgetError::DuplicateScope(Scope::Node)));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 0);
        prop_assert_eq!(ledger.reservation_count(), 0);

        // Missing Scope::Node must fail without mutating ledger.
        let missing_node = ledger.reserve(
            id,
            vec.clone(),
            vec![tenant.clone()],
            expires_at,
            0,
        );
        prop_assert_eq!(missing_node, Err(BudgetError::MissingNodeScope));
        prop_assert_eq!(ledger.held(&tenant, Dimension::PeerSlots), 0);
        prop_assert_eq!(ledger.reservation_count(), 0);

        // Unconfigured dimension limit must fail without mutating ledger.
        let unconfigured = make_vec(&[(Dimension::PeerSlots, peer_slots), (Dimension::Bytes, 1)]);
        let no_limit = ledger.reserve(
            id,
            unconfigured,
            vec![Scope::Node, tenant.clone()],
            expires_at,
            0,
        );
        prop_assert_eq!(
            no_limit,
            Err(BudgetError::NoLimit(Scope::Node, Dimension::Bytes))
        );
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 0);
        prop_assert_eq!(ledger.reservation_count(), 0);

        // Expired at submission time (now >= expires_at) must fail cleanly.
        let now = expires_at.saturating_add(past_offset);
        let expired = ledger.reserve(
            id,
            vec,
            vec![Scope::Node, tenant],
            expires_at,
            now,
        );
        prop_assert_eq!(expired, Err(BudgetError::Expired));
        prop_assert_eq!(ledger.reservation_count(), 0);
    }

    #[test]
    fn ledger_reserve_over_cap_is_atomic_across_scopes(
        node_cap in 50u64..200,
        tenant_cap in 1u64..49,
        extra in 1u64..50,
    ) {
        let tenant = Scope::Tenant("t1".to_owned());
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), node_cap);
        limits.insert((tenant.clone(), Dimension::Work), tenant_cap);
        let mut ledger = ScopedLedger::new(limits, 10);

        let want = tenant_cap.saturating_add(extra).min(node_cap);
        let vec = make_vec(&[(Dimension::Work, want)]);
        let res = ledger.reserve(
            [1u8; 32],
            vec,
            vec![Scope::Node, tenant.clone()],
            100,
            10,
        );
        prop_assert_eq!(res, Err(BudgetError::OverCap(tenant.clone(), Dimension::Work)));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.held(&tenant, Dimension::Work), 0);
        prop_assert_eq!(ledger.available(&Scope::Node, Dimension::Work), Some(node_cap));
        prop_assert_eq!(ledger.available(&tenant, Dimension::Work), Some(tenant_cap));
        prop_assert_eq!(ledger.open_reservation_count(), 0);
    }

    #[test]
    fn ledger_idempotent_retry_and_binding_conflict(
        want in 1u64..50,
        alt_delta in 1u64..10,
        expires_at in 20u64..500,
        id_byte in any::<u8>(),
    ) {
        let limits = make_limits(&[Scope::Node], &[(Dimension::Bytes, 200)]);
        let mut ledger = ScopedLedger::new(limits, 25);
        let id: ReservationId = [id_byte; 32];
        let vec = make_vec(&[(Dimension::Bytes, want)]);

        let first = ledger.reserve(id, vec.clone(), vec![Scope::Node], expires_at, 5);
        prop_assert_eq!(first, Ok(vec.clone()));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Bytes), want);
        prop_assert_eq!(ledger.open_reservation_count(), 1);

        // Exact retry returns the same vector without double-charging.
        let retry = ledger.reserve(id, vec.clone(), vec![Scope::Node], expires_at, 10);
        prop_assert_eq!(retry, Ok(vec.clone()));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Bytes), want);
        prop_assert_eq!(ledger.open_reservation_count(), 1);

        // Different vector on same id is a binding conflict.
        let conflict_vec = make_vec(&[(Dimension::Bytes, want + alt_delta)]);
        let conflict = ledger.reserve(id, conflict_vec, vec![Scope::Node], expires_at, 10);
        prop_assert_eq!(conflict, Err(BudgetError::BindingConflict));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Bytes), want);

        // Different expiry on same id is also a binding conflict.
        let conflict_exp = ledger.reserve(id, vec.clone(), vec![Scope::Node], expires_at + 1, 10);
        prop_assert_eq!(conflict_exp, Err(BudgetError::BindingConflict));

        // Exact retry at or past expiry returns Expired.
        let retry_expired = ledger.reserve(id, vec.clone(), vec![Scope::Node], expires_at, expires_at);
        prop_assert_eq!(retry_expired, Err(BudgetError::Expired));

        // Closing prevents reopening with exact same binding.
        let closed = ledger.close(&id);
        prop_assert_eq!(closed, Ok(vec.clone()));
        let reopen = ledger.reserve(id, vec, vec![Scope::Node], expires_at, 10);
        prop_assert_eq!(reopen, Err(BudgetError::Closed));
    }

    #[test]
    fn ledger_record_use_and_close_preserve_conservation(
        cap in 100u64..500,
        reserved in 20u64..100,
        use1_pct in 0u64..=50,
        use2_pct in 0u64..=50,
        req_byte in any::<u8>(),
    ) {
        let query = Scope::Query(RequestId([req_byte; 32]));
        let peer = Scope::SupplyingPeer("peer-1".to_owned());
        let scopes = vec![Scope::Node, query.clone(), peer.clone()];
        let limits = make_limits(&scopes, &[(Dimension::Work, cap)]);
        let mut ledger = ScopedLedger::new(limits, 15);

        let id = [req_byte; 32];
        let vec = make_vec(&[(Dimension::Work, reserved)]);
        prop_assert!(ledger.reserve(id, vec, scopes.clone(), 100, 10).is_ok());

        let u1 = (reserved * use1_pct) / 100;
        let u2 = (reserved * use2_pct) / 100;
        let total_used = u1 + u2;
        prop_assert!(total_used <= reserved);

        // Unreserved dimension is rejected without mutation.
        let outside = make_vec(&[(Dimension::Bytes, 1)]);
        prop_assert_eq!(
            ledger.record_use(&id, &outside, 15),
            Err(BudgetError::OutsideReservation(Dimension::Bytes))
        );

        prop_assert_eq!(
            ledger.record_use(&id, &make_vec(&[(Dimension::Work, u1)]), 20),
            Ok(())
        );
        let spent_after_u1 = ledger.spent(&Scope::Node, Dimension::Work);
        prop_assert_eq!(spent_after_u1, u1);

        // Over-reservation is rejected atomically.
        let too_much = reserved - u1 + 1;
        prop_assert_eq!(
            ledger.record_use(&id, &make_vec(&[(Dimension::Work, too_much)]), 25),
            Err(BudgetError::OverReservation(Dimension::Work))
        );
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), u1);

        prop_assert_eq!(
            ledger.record_use(&id, &make_vec(&[(Dimension::Work, u2)]), 30),
            Ok(())
        );

        for scope in &scopes {
            let held = ledger.held(scope, Dimension::Work);
            let spent = ledger.spent(scope, Dimension::Work);
            prop_assert_eq!(spent, total_used);
            prop_assert_eq!(held, reserved - total_used);
            prop_assert!(spent >= spent_after_u1);
            prop_assert!(held + spent <= cap);
            prop_assert_eq!(ledger.available(scope, Dimension::Work), Some(cap - (held + spent)));
        }

        // Close refunds only unused held amount; spent remains permanently charged.
        let expected_refund = make_vec(&[(Dimension::Work, reserved - total_used)]);
        prop_assert_eq!(ledger.close(&id), Ok(expected_refund));
        prop_assert!(!ledger.is_open(&id));
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);

        // Second close is idempotent and refunds nothing.
        prop_assert_eq!(ledger.close(&id), Ok(Vector::new()));

        for scope in &scopes {
            prop_assert_eq!(ledger.held(scope, Dimension::Work), 0);
            prop_assert_eq!(ledger.spent(scope, Dimension::Work), total_used);
            prop_assert_eq!(ledger.available(scope, Dimension::Work), Some(cap - total_used));
        }
    }

    #[test]
    fn ledger_close_expired_and_prune_respect_grace_window(
        expires_at in 20u64..200,
        grace in 1u64..100,
        want in 1u64..50,
    ) {
        let limits = make_limits(&[Scope::Node], &[(Dimension::PeerSlots, want)]);
        let mut ledger = ScopedLedger::new(limits, grace);
        prop_assert_eq!(ledger.grace(), grace);

        let id1 = [1u8; 32];
        let id2 = [2u8; 32];
        let vec = make_vec(&[(Dimension::PeerSlots, want)]);
        prop_assert!(ledger.reserve(id1, vec.clone(), vec![Scope::Node], expires_at, 0).is_ok());

        // Prune before close never drops open reservations even far past expiry.
        prop_assert_eq!(ledger.prune(expires_at + grace + 50), 0);
        prop_assert!(ledger.is_open(&id1));

        // Before expiry, close_expired does nothing.
        prop_assert!(ledger.close_expired(expires_at - 1).is_empty());
        prop_assert!(ledger.is_open(&id1));

        // At expiry, reserve on a new id auto-reclaims id1's held capacity.
        let res2 = ledger.reserve(
            id2,
            vec,
            vec![Scope::Node],
            expires_at + grace + 100,
            expires_at,
        );
        prop_assert!(res2.is_ok());
        prop_assert!(!ledger.is_open(&id1));
        prop_assert!(ledger.is_open(&id2));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.tombstone_count(), 1);

        // Tombstone for id1 stays until expires_at + grace.
        prop_assert_eq!(ledger.prune(expires_at + grace - 1), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);

        // At expires_at + grace, id1's tombstone is pruned while open id2 remains.
        prop_assert_eq!(ledger.prune(expires_at + grace), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
        prop_assert_eq!(ledger.open_reservation_count(), 1);
    }

    #[test]
    fn child_allocator_enforces_depth_and_conserves_dimensions(
        hops in 1u64..8,
        peer_slots in 4u64..30,
        work in 20u64..200,
        bytes in 20u64..200,
        deadline in 50u64..500,
        c1_slots in 0u64..4,
        c1_work in 0u64..20,
        c1_bytes in 0u64..20,
        c2_slots in 0u64..4,
        c2_work in 0u64..20,
        c2_bytes in 0u64..20,
        local_work in 0u64..10,
        local_bytes in 0u64..10,
    ) {
        let req_id = RequestId([9u8; 32]);
        let grant_vec = make_vec(&[
            (Dimension::Hops, hops),
            (Dimension::PeerSlots, peer_slots),
            (Dimension::Work, work),
            (Dimension::Bytes, bytes),
        ]);
        let grant = Grant {
            request_id: req_id,
            vector: grant_vec,
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);
        prop_assert_eq!(alloc.remaining_hops(), hops);
        prop_assert_eq!(alloc.grant().deadline, deadline);

        // Asking for >= grant hops is refused as TooDeep without mutating state.
        let too_deep = make_vec(&[(Dimension::Hops, hops), (Dimension::PeerSlots, 0)]);
        prop_assert_eq!(alloc.allocate("deep", too_deep, 1), Err(AllocError::TooDeep));
        prop_assert!(alloc.children().is_empty());

        // Allocating at or past deadline is refused as Expired.
        let valid_child = make_vec(&[
            (Dimension::Hops, hops - 1),
            (Dimension::PeerSlots, c1_slots),
            (Dimension::Work, c1_work),
            (Dimension::Bytes, c1_bytes),
        ]);
        prop_assert_eq!(
            alloc.allocate("c1", valid_child.clone(), deadline),
            Err(AllocError::Expired)
        );

        let mut total_c_slots = 0u64;
        let mut total_c_work = 0u64;
        let mut total_c_bytes = 0u64;
        let mut forward_count = 0u64;

        // Allocate child 1 if affordable (costs c1_slots + 1 peer slots).
        if c1_slots + 1 <= peer_slots && c1_work <= work && c1_bytes <= bytes {
            let g1 = alloc.allocate("c1", valid_child.clone(), 10);
            prop_assert_eq!(
                g1,
                Ok(Grant {
                    request_id: req_id,
                    vector: valid_child.clone(),
                    deadline,
                })
            );
            total_c_slots += c1_slots;
            total_c_work += c1_work;
            total_c_bytes += c1_bytes;
            forward_count += 1;

            // Idempotent retry for c1 returns identical grant without charging extra slot.
            let retry = alloc.allocate("c1", valid_child, 11);
            prop_assert!(retry.is_ok());

            // Different vector for c1 is ChildConflict.
            let conflict_vec = make_vec(&[(Dimension::Hops, hops - 1), (Dimension::Work, c1_work + 1)]);
            prop_assert_eq!(
                alloc.allocate("c1", conflict_vec, 12),
                Err(AllocError::ChildConflict)
            );
        }

        // Local consume.
        let mut total_l_work = 0u64;
        let mut total_l_bytes = 0u64;
        let local_delta = make_vec(&[(Dimension::Work, local_work), (Dimension::Bytes, local_bytes)]);
        if total_c_work + local_work <= work && total_c_bytes + local_bytes <= bytes {
            prop_assert_eq!(alloc.consume(&local_delta, 15), Ok(()));
            total_l_work += local_work;
            total_l_bytes += local_bytes;
        }

        // Allocate child 2 if affordable.
        let c2_vec = make_vec(&[
            (Dimension::Hops, hops - 1),
            (Dimension::PeerSlots, c2_slots),
            (Dimension::Work, c2_work),
            (Dimension::Bytes, c2_bytes),
        ]);
        let slots_needed = total_c_slots + forward_count + c2_slots + 1;
        let work_needed = total_c_work + total_l_work + c2_work;
        let bytes_needed = total_c_bytes + total_l_bytes + c2_bytes;
        if slots_needed <= peer_slots && work_needed <= work && bytes_needed <= bytes {
            prop_assert!(alloc.allocate("c2", c2_vec, 20).is_ok());
            total_c_slots += c2_slots;
            total_c_work += c2_work;
            total_c_bytes += c2_bytes;
            forward_count += 1;
        }

        let rem = alloc.remaining();
        prop_assert!(!rem.contains_key(&Dimension::Hops));
        prop_assert_eq!(
            rem.get(&Dimension::PeerSlots).copied().unwrap_or(0) + total_c_slots + forward_count,
            peer_slots
        );
        prop_assert_eq!(
            rem.get(&Dimension::Work).copied().unwrap_or(0) + total_c_work + total_l_work,
            work
        );
        prop_assert_eq!(
            rem.get(&Dimension::Bytes).copied().unwrap_or(0) + total_c_bytes + total_l_bytes,
            bytes
        );
    }

    #[test]
    fn child_allocator_consume_and_can_forward_exact_predicate(
        hops in 0u64..4,
        peer_slots in 0u64..4,
        deadline in 10u64..200,
        now in 0u64..250,
    ) {
        let grant_vec = make_vec(&[
            (Dimension::Hops, hops),
            (Dimension::PeerSlots, peer_slots),
        ]);
        let mut alloc = ChildAllocator::new(Grant {
            request_id: RequestId([3u8; 32]),
            vector: grant_vec,
            deadline,
        });

        let expected_can_forward = now < deadline && hops > 0 && peer_slots > 0;
        prop_assert_eq!(alloc.can_forward(now), expected_can_forward);

        // Consuming Hops is always rejected as OutsideGrant(Hops) before deadline.
        if now < deadline {
            prop_assert_eq!(
                alloc.consume(&make_vec(&[(Dimension::Hops, 1)]), now),
                Err(AllocError::OutsideGrant(Dimension::Hops))
            );
            prop_assert_eq!(
                alloc.consume(&make_vec(&[(Dimension::Bytes, 1)]), now),
                Err(AllocError::OutsideGrant(Dimension::Bytes))
            );
            prop_assert_eq!(
                alloc.consume(&make_vec(&[(Dimension::PeerSlots, peer_slots + 1)]), now),
                Err(AllocError::Exhausted(Dimension::PeerSlots))
            );
            if hops == 0 {
                prop_assert_eq!(
                    alloc.allocate("leaf", Vector::new(), now),
                    Err(AllocError::NoHopsLeft)
                );
            }
        } else {
            prop_assert_eq!(
                alloc.consume(&make_vec(&[(Dimension::PeerSlots, 0)]), now),
                Err(AllocError::Expired)
            );
        }
    }
}
