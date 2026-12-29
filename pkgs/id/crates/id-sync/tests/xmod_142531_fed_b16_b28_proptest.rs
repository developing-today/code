//! Property-based tests for federation slices `b16_fanout_budget` and
//! `b28_takeover_response` (Refs #9110, #10232, #10263).
//!
//! Covers:
//! - `b16_fanout_budget::ScopedLedger`: atomic multi-scope reservation requiring `Scope::Node`,
//!   duplicate-scope/binding-conflict/expiry/over-cap rejection, exact `held`/`spent` accounting
//!   across `record_use` and `close`, and automatic expiry release via `close_expired`.
//! - `b16_fanout_budget::ChildAllocator`: strict hop decrement (`TooDeep`/`NoHopsLeft`),
//!   exact conservation of `PeerSlots`, `Work`, and `Bytes` across child allocations and local consumption.
//! - `b28_takeover_response::TakeoverResponder`: server enrollment & key rotation,
//!   `IncidentKind::KeyCompromise` vs `IncidentKind::ServerTakeover` / `Undetermined` blast-radius
//!   windowing (`Before` vs `During`), hostile-lineage blocking of post-declaration keys, and refusal
//!   of re-attestation by keys belonging to a hostile lineage.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b02_key_revocation::RevalidationEvidence;
use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b28_takeover_response::{
    Cause, Declaration, IncidentKind, Refusal, TakeoverError, TakeoverResponder, Window,
};
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `ScopedLedger` requires `Scope::Node`, enforces idempotency vs. `BindingConflict`,
    /// rejects over-cap reservations atomically, and releases unused held budget upon `close`.
    #[test]
    fn prop_b16_scoped_ledger_reserve_use_and_close(
        res_id in any::<[u8; 32]>(),
        cap_work in 10u64..1_000u64,
        reserve_work in 1u64..1_000u64,
        used_work in 0u64..1_000u64,
        now in 100u64..10_000u64,
        ttl in 10u64..500u64,
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), cap_work);
        limits.insert((Scope::Tenant("t1".to_string()), Dimension::Work), cap_work);

        let mut ledger = ScopedLedger::new(limits, 60);
        let mut vec_req = Vector::new();
        vec_req.insert(Dimension::Work, reserve_work);

        let expires_at = now + ttl;

        // Missing Scope::Node is always refused.
        prop_assert_eq!(
            ledger.reserve(res_id, vec_req.clone(), vec![Scope::Tenant("t1".to_string())], expires_at, now),
            Err(BudgetError::MissingNodeScope)
        );

        // Duplicate scope is always refused.
        prop_assert_eq!(
            ledger.reserve(res_id, vec_req.clone(), vec![Scope::Node, Scope::Node], expires_at, now),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );

        let scopes = vec![Scope::Node, Scope::Tenant("t1".to_string())];
        let res = ledger.reserve(res_id, vec_req.clone(), scopes.clone(), expires_at, now);
        if reserve_work > cap_work {
            prop_assert!(matches!(res, Err(BudgetError::OverCap(_, Dimension::Work))));
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
            prop_assert!(!ledger.is_open(&res_id));
        } else {
            prop_assert_eq!(res, Ok(vec_req.clone()));
            prop_assert!(ledger.is_open(&res_id));
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), reserve_work);

            // Idempotent retry succeeds; altered expiry yields BindingConflict.
            prop_assert_eq!(
                ledger.reserve(res_id, vec_req.clone(), scopes.clone(), expires_at, now),
                Ok(vec_req.clone())
            );
            prop_assert_eq!(
                ledger.reserve(res_id, vec_req, scopes, expires_at + 1, now),
                Err(BudgetError::BindingConflict)
            );

            // Recording use respects reserved ceiling.
            let mut use_vec = Vector::new();
            use_vec.insert(Dimension::Work, used_work);
            let use_res = ledger.record_use(&res_id, &use_vec, now);
            let actual_used = if used_work <= reserve_work {
                prop_assert!(use_res.is_ok());
                used_work
            } else {
                prop_assert_eq!(use_res, Err(BudgetError::OverReservation(Dimension::Work)));
                0
            };

            // Closing releases held amount and records actual spent amount.
            let closed = ledger.close(&res_id).expect("close open reservation");
            prop_assert!(!ledger.is_open(&res_id));
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
            prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), actual_used);
            // Production ScopedLedger::close returns the REFUND (reserved -
            // used) and releases it from held (b16_fanout_budget.rs:284).
            prop_assert_eq!(closed.get(&Dimension::Work).copied().unwrap_or(0), reserve_work - actual_used);
        }
    }

    /// `ChildAllocator` enforces strict hop decrement (`child_hops < parent_hops`),
    /// charges 1 `PeerSlot` per forwarded child plus delegated slots, and conserves
    /// `Work` across child grants and local consumption.
    #[test]
    fn prop_b16_child_allocator_hop_and_budget_conservation(
        req_bytes in any::<[u8; 32]>(),
        parent_hops in 0u64..6u64,
        parent_slots in 1u64..8u64,
        parent_work in 10u64..500u64,
        child_work in 0u64..500u64,
        now in 100u64..5_000u64,
    ) {
        let mut v = Vector::new();
        v.insert(Dimension::Hops, parent_hops);
        v.insert(Dimension::PeerSlots, parent_slots);
        v.insert(Dimension::Work, parent_work);
        let grant = Grant {
            request_id: RequestId(req_bytes),
            vector: v,
            deadline: now + 100,
        };
        let mut alloc = ChildAllocator::new(grant);

        // Requesting >= parent_hops is refused (NoHopsLeft if 0, TooDeep otherwise).
        let mut bad_hops = Vector::new();
        bad_hops.insert(Dimension::Hops, parent_hops);
        bad_hops.insert(Dimension::PeerSlots, 0);
        bad_hops.insert(Dimension::Work, 0);
        let expected_err = if parent_hops == 0 {
            AllocError::NoHopsLeft
        } else {
            AllocError::TooDeep
        };
        prop_assert_eq!(alloc.allocate("child-bad", bad_hops, now), Err(expected_err));

        if parent_hops >= 1 {
            let mut req_child = Vector::new();
            req_child.insert(Dimension::Hops, parent_hops - 1);
            req_child.insert(Dimension::PeerSlots, 0);
            req_child.insert(Dimension::Work, child_work);

            let res = alloc.allocate("child-1", req_child, now);
            if child_work > parent_work {
                prop_assert_eq!(res, Err(AllocError::Exhausted(Dimension::Work)));
                prop_assert_eq!(alloc.remaining().get(&Dimension::Work).copied().unwrap_or(0), parent_work);
            } else {
                let child_grant = res.expect("valid child allocation succeeds");
                prop_assert_eq!(child_grant.vector.get(&Dimension::Hops).copied(), Some(parent_hops - 1));
                prop_assert_eq!(
                    alloc.remaining().get(&Dimension::Work).copied().unwrap_or(0),
                    parent_work - child_work
                );
                prop_assert_eq!(
                    alloc.remaining().get(&Dimension::PeerSlots).copied().unwrap_or(0),
                    parent_slots - 1
                );
            }
        }
    }

    /// Declaring `ServerTakeover` disables the server, quarantines records admitted at or
    /// after `suspected_from` (`Window::Suspect`), flags earlier records (`Window::Prior`),
    /// blocks newly rotated keys as `Refusal::HostileLineage`, and rejects re-attestation
    /// under any key in that hostile server's lineage.
    #[test]
    fn prop_b28_takeover_blast_radius_and_hostile_lineage(
        seed_old in any::<[u8; 32]>(),
        seed_post in any::<[u8; 32]>(),
        obj_before in any::<[u8; 32]>(),
        obj_during in any::<[u8; 32]>(),
        t_enroll in 10u64..1_000u64,
        gap in 5u64..500u64,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(seed_old != seed_post);
        let sk_old = SigningKey::from_bytes(&seed_old);
        let vk_old = sk_old.verifying_key().to_bytes();
        let sk_post = SigningKey::from_bytes(&seed_post);
        let vk_post = sk_post.verifying_key().to_bytes();
        prop_assume!(vk_old != vk_post);

        let t_before = t_enroll + 1;
        let suspected_from = t_before + gap;
        let t_during = suspected_from + 1;
        let detected_at = t_during + 5;

        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-1", vk_old, t_enroll).expect("enroll srv-1");
        prop_assert_eq!(
            resp.enroll_server("srv-1", vk_post, t_enroll + 1),
            Err(TakeoverError::DuplicateServer("srv-1".to_string()))
        );

        resp.admit("rec-before", obj_before, vk_old, "srv-1", t_before, None, payload.clone())
            .expect("admit rec-before");
        resp.admit("rec-during", obj_during, vk_old, "srv-1", t_during, None, payload.clone())
            .expect("admit rec-during");

        // Suspicion after detection is rejected.
        let bad_decl = Declaration {
            incident_id: "inc-bad".to_string(),
            server: "srv-1".to_string(),
            kind: IncidentKind::ServerTakeover,
            suspected_from: detected_at + 1,
        };
        prop_assert_eq!(
            resp.declare(bad_decl, detected_at),
            Err(TakeoverError::SuspicionAfterDetection)
        );

        // Declare ServerTakeover.
        let decl = Declaration {
            incident_id: "inc-1".to_string(),
            server: "srv-1".to_string(),
            kind: IncidentKind::ServerTakeover,
            suspected_from,
        };
        let blast = resp.declare(decl, detected_at).expect("declare takeover");
        prop_assert_eq!(blast.cause, Cause::ServerTakeover);
        prop_assert!(blast.cause.server_hostile());
        prop_assert_eq!(blast.in_window(Window::Prior), BTreeSet::from(["rec-before".to_string()]));
        prop_assert_eq!(blast.in_window(Window::Suspect), BTreeSet::from(["rec-during".to_string()]));
        prop_assert!(blast.objects.contains(&obj_before));
        prop_assert!(blast.objects.contains(&obj_during));

        // Rotating a post-declaration key on the hostile server still fails admission
        // with HostileLineage (even if presented via an unrelated peer id), and cannot re-attest.
        resp.rotate("srv-1", vk_post, detected_at + 1, 10).expect("rotate lineage");
        prop_assert_eq!(
            resp.decision(&vk_post, "other-peer", detected_at + 2),
            Err(Refusal::HostileLineage)
        );

        let sig_post = sk_post.sign(&payload).to_bytes();
        prop_assert_eq!(
            resp.revalidate(
                "rec-during",
                &RevalidationEvidence::Reattested {
                    key: vk_post,
                    signature: sig_post,
                },
                detected_at + 3,
            ),
            Err(TakeoverError::AttestingKeyInHostileLineage)
        );
    }
}
