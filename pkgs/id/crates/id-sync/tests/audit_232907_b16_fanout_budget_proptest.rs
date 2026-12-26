//! Property-based audit suite for `id-sync` slice B16 (`b16_fanout_budget`).
//!
//! Covers `ScopedLedger` reservation idempotency, binding conflict checks,
//! held/spent/available conservation, error-path state preservation, expiry
//! and grace-period pruning, and `ChildAllocator` hop decay (Refs #10263).

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../src/federation/slices/b20_request_identity.rs"]
#[allow(dead_code)]
mod b20_request_identity;

#[path = "../src/federation/slices/b16_fanout_budget.rs"]
mod b16_fanout_budget;

use std::collections::BTreeMap;

use b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, ReservationId, Scope, ScopedLedger,
    Vector,
};
use b20_request_identity::RequestId;
use proptest::prelude::*;

use Dimension::{Bytes, Hops, PeerSlots, Work};

const DIMS: [Dimension; 4] = [Hops, PeerSlots, Work, Bytes];

fn vec_from(pairs: &[(Dimension, u64)]) -> Vector {
    pairs.iter().copied().collect()
}

const fn rid(n: u8) -> ReservationId {
    [n; 32]
}

fn default_scopes() -> Vec<Scope> {
    vec![
        Scope::Query(RequestId([1; 32])),
        Scope::Requester("alice".to_string()),
        Scope::Tenant("tenant-a".to_string()),
        Scope::Node,
    ]
}

fn uniform_limits(scopes: &[Scope], cap: u64) -> BTreeMap<(Scope, Dimension), u64> {
    scopes
        .iter()
        .flat_map(|s| DIMS.iter().map(move |d| ((s.clone(), *d), cap)))
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn reserve_idempotent_and_binding_conflict_preserves_state(
        cap in 10_u64..1_000,
        hops in 1_u64..10,
        slots in 1_u64..10,
        work in 1_u64..10,
        bytes in 1_u64..10,
        now in 0_u64..5_000,
        ttl in 1_u64..1_000,
        grace in 0_u64..500,
    ) {
        let scopes = default_scopes();
        let mut ledger = ScopedLedger::new(uniform_limits(&scopes, cap), grace);
        let req = vec_from(&[(Hops, hops), (PeerSlots, slots), (Work, work), (Bytes, bytes)]);
        let expires_at = now.saturating_add(ttl);

        let first = ledger.reserve(rid(1), req.clone(), scopes.clone(), expires_at, now).unwrap();
        prop_assert_eq!(&first, &req);
        prop_assert!(ledger.is_open(&rid(1)));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.grace(), grace);

        // Retrying the exact same reservation is idempotent and does not double-hold.
        let retry = ledger.reserve(rid(1), req.clone(), scopes.clone(), expires_at, now).unwrap();
        prop_assert_eq!(&retry, &req);
        for s in &scopes {
            for &d in &DIMS {
                prop_assert_eq!(ledger.held(s, d), req[&d]);
                prop_assert_eq!(ledger.spent(s, d), 0);
            }
        }

        // Changing expiry or vector with the same id yields BindingConflict without mutating state.
        let conflict = ledger.reserve(
            rid(1),
            req.clone(),
            scopes.clone(),
            expires_at.saturating_add(1),
            now,
        );
        prop_assert_eq!(conflict, Err(BudgetError::BindingConflict));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
    }

    #[test]
    fn reserve_use_close_accounting_conservation(
        cap in 20_u64..500,
        r_slots in 1_u64..20,
        r_work in 1_u64..20,
        r_bytes in 1_u64..20,
        u_slots_frac in 0_u64..=20,
        u_work_frac in 0_u64..=20,
        u_bytes_frac in 0_u64..=20,
    ) {
        let scopes = default_scopes();
        let mut ledger = ScopedLedger::new(uniform_limits(&scopes, cap), 60);
        let req = vec_from(&[(PeerSlots, r_slots), (Work, r_work), (Bytes, r_bytes)]);
        ledger.reserve(rid(2), req.clone(), scopes.clone(), 1_000, 100).unwrap();

        let use_slots = u_slots_frac.min(r_slots);
        let use_work = u_work_frac.min(r_work);
        let use_bytes = u_bytes_frac.min(r_bytes);
        let delta = vec_from(&[(PeerSlots, use_slots), (Work, use_work), (Bytes, use_bytes)]);
        ledger.record_use(&rid(2), &delta, 200).unwrap();

        for s in &scopes {
            for (&d, &reserved) in &req {
                let spent = ledger.spent(s, d);
                let held = ledger.held(s, d);
                let avail = ledger.available(s, d).unwrap();
                prop_assert_eq!(spent, delta[&d]);
                prop_assert_eq!(held, reserved - spent);
                prop_assert_eq!(held + spent + avail, cap);
            }
        }

        let refunded = ledger.close(&rid(2)).unwrap();
        prop_assert!(!ledger.is_open(&rid(2)));
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.reservation_count(), 1);

        for (&d, &reserved) in &req {
            let expected_refund = reserved - delta[&d];
            prop_assert_eq!(refunded.get(&d).copied().unwrap_or(0), expected_refund);
            for s in &scopes {
                prop_assert_eq!(ledger.held(s, d), 0);
                prop_assert_eq!(ledger.spent(s, d), delta[&d]);
                prop_assert_eq!(ledger.available(s, d), Some(cap - delta[&d]));
            }
        }

        // Closed reservation cannot be used or closed again.
        prop_assert_eq!(ledger.record_use(&rid(2), &delta, 250), Err(BudgetError::Closed));
    }

    #[test]
    fn error_paths_leave_ledger_unchanged(
        cap in 5_u64..100,
        over_by in 1_u64..50,
    ) {
        let scopes = default_scopes();
        let mut ledger = ScopedLedger::new(uniform_limits(&scopes, cap), 30);

        // MissingNodeScope
        let no_node = vec![Scope::Requester("alice".to_string())];
        prop_assert_eq!(
            ledger.reserve(rid(10), vec_from(&[(Work, 1)]), no_node, 500, 100),
            Err(BudgetError::MissingNodeScope)
        );

        // DuplicateScope
        let dup = vec![Scope::Node, Scope::Node];
        prop_assert_eq!(
            ledger.reserve(rid(11), vec_from(&[(Work, 1)]), dup, 500, 100),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );

        // Expired at creation
        prop_assert_eq!(
            ledger.reserve(rid(12), vec_from(&[(Work, 1)]), scopes.clone(), 100, 100),
            Err(BudgetError::Expired)
        );

        // OverCap
        let too_big = cap.saturating_add(over_by);
        prop_assert!(matches!(
            ledger.reserve(rid(13), vec_from(&[(Work, too_big)]), scopes.clone(), 500, 100),
            Err(BudgetError::OverCap(_, Work))
        ));

        // Unknown id on use/close
        prop_assert_eq!(
            ledger.record_use(&rid(99), &vec_from(&[(Work, 1)]), 100),
            Err(BudgetError::Unknown)
        );
        prop_assert_eq!(ledger.close(&rid(99)), Err(BudgetError::Unknown));

        // All failed calls must leave zero held/spent and zero reservations.
        prop_assert_eq!(ledger.reservation_count(), 0);
        for s in &scopes {
            for &d in &DIMS {
                prop_assert_eq!(ledger.held(s, d), 0);
                prop_assert_eq!(ledger.spent(s, d), 0);
                prop_assert_eq!(ledger.available(s, d), Some(cap));
            }
        }
    }

    #[test]
    fn close_expired_and_prune_handle_u64_boundaries(
        expires_at in prop_oneof![Just(10_u64), Just(u64::MAX - 5), 10_u64..10_000],
        grace in prop_oneof![Just(0_u64), Just(u64::MAX), 0_u64..1_000],
    ) {
        let scopes = default_scopes();
        let mut ledger = ScopedLedger::new(uniform_limits(&scopes, 100), grace);
        let now = expires_at.saturating_sub(1);
        ledger.reserve(rid(20), vec_from(&[(Work, 10)]), scopes.clone(), expires_at, now).unwrap();

        let closed_early = ledger.close_expired(now);
        prop_assert!(closed_early.is_empty());
        prop_assert_eq!(ledger.open_reservation_count(), 1);

        let closed_at = ledger.close_expired(expires_at);
        prop_assert_eq!(closed_at, vec![rid(20)]);
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.held(&Scope::Node, Work), 0);

        // Pruning before expires_at + grace must not panic or wrap.
        let prune_limit = expires_at.saturating_add(grace);
        if prune_limit < u64::MAX {
            let pruned = ledger.prune(prune_limit);
            prop_assert_eq!(pruned, 1);
            prop_assert_eq!(ledger.tombstone_count(), 0);
        } else {
            let _ = ledger.prune(u64::MAX);
        }
    }

    #[test]
    fn child_allocator_hop_decay_and_conservation(
        parent_hops in 0_u64..6,
        parent_slots in 1_u64..12,
        parent_work in 1_u64..100,
        child_slots in 0_u64..6,
        child_work in 0_u64..50,
        local_work in 0_u64..50,
    ) {
        let grant = Grant {
            request_id: RequestId([7; 32]),
            vector: vec_from(&[(Hops, parent_hops), (PeerSlots, parent_slots), (Work, parent_work)]),
            deadline: 1_000,
        };
        let mut alloc = ChildAllocator::new(grant.clone());
        prop_assert_eq!(alloc.remaining_hops(), parent_hops);
        prop_assert_eq!(alloc.grant().deadline, 1_000);
        prop_assert_eq!(alloc.can_forward(500), parent_hops > 0 && parent_slots > 0);
        prop_assert!(!alloc.can_forward(1_000));

        // Consuming Hops directly is forbidden.
        prop_assert_eq!(
            alloc.consume(&vec_from(&[(Hops, 1)]), 500),
            Err(AllocError::OutsideGrant(Hops))
        );

        // Expired allocation is rejected.
        prop_assert_eq!(
            alloc.allocate("child-exp", vec_from(&[(Hops, 0), (PeerSlots, 0), (Work, 0)]), 1_000),
            Err(AllocError::Expired)
        );

        if parent_hops == 0 {
            prop_assert_eq!(
                alloc.allocate("child-a", vec_from(&[(Hops, 0), (PeerSlots, 0), (Work, 0)]), 500),
                Err(AllocError::NoHopsLeft)
            );
        } else {
            // Asking for >= parent_hops is TooDeep.
            prop_assert_eq!(
                alloc.allocate("child-deep", vec_from(&[(Hops, parent_hops), (PeerSlots, 0), (Work, 0)]), 500),
                Err(AllocError::TooDeep)
            );

            let child_vec = vec_from(&[
                (Hops, parent_hops - 1),
                (PeerSlots, child_slots),
                (Work, child_work),
            ]);
            let res = alloc.allocate("child-a", child_vec.clone(), 500);
            let should_fit = child_slots.saturating_add(1) <= parent_slots && child_work <= parent_work;
            if should_fit {
                let child_grant = res.unwrap();
                prop_assert_eq!(child_grant.request_id, grant.request_id);
                prop_assert_eq!(child_grant.deadline, grant.deadline);
                prop_assert_eq!(&child_grant.vector, &child_vec);
                prop_assert_eq!(alloc.children().len(), 1);

                // Idempotent retry succeeds; conflicting vector fails.
                prop_assert!(alloc.allocate("child-a", child_vec, 500).is_ok());
                let diff = vec_from(&[(Hops, 0), (PeerSlots, 0), (Work, child_work.saturating_add(1))]);
                prop_assert_eq!(alloc.allocate("child-a", diff, 500), Err(AllocError::ChildConflict));

                let rem_after_child = alloc.remaining();
                prop_assert_eq!(rem_after_child[&PeerSlots], parent_slots - child_slots - 1);
                prop_assert_eq!(rem_after_child[&Work], parent_work - child_work);

                if local_work <= rem_after_child[&Work] {
                    alloc.consume(&vec_from(&[(Work, local_work)]), 500).unwrap();
                    let rem_final = alloc.remaining();
                    prop_assert_eq!(rem_final[&Work] + child_work + local_work, parent_work);
                } else {
                    prop_assert_eq!(
                        alloc.consume(&vec_from(&[(Work, local_work)]), 500),
                        Err(AllocError::Exhausted(Work))
                    );
                }
            } else {
                prop_assert!(matches!(res, Err(AllocError::Exhausted(_))));
                prop_assert!(alloc.children().is_empty());
            }
        }
    }
}
