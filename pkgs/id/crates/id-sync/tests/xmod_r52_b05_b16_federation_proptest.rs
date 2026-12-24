//! Run 52 cross-module property tests for `federation::slices::b05_signer_binding`
//! and `federation::slices::b16_fanout_budget` (Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, LegacyBodyV1, key_fingerprint, legacy_preimage_v1,
    verify_bound_signature, verify_signature_presence,
};
use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

proptest! {
    #[test]
    fn b05_binding_registry_impersonation_and_retirement_invariants(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        preimage in prop::collection::vec(any::<u8>(), 0..=64),
        flip_idx in 0usize..64usize,
        flip_mask in 1u8..=255u8,
    ) {
        let sk_a = SigningKey::from_bytes(&seed_a);
        let pk_a = sk_a.verifying_key().to_bytes();
        let sk_b = SigningKey::from_bytes(&seed_b);
        let pk_b = sk_b.verifying_key().to_bytes();

        let sig_a = sk_a.sign(&preimage).to_bytes();
        prop_assert_eq!(verify_signature_presence(&pk_a, &preimage, &sig_a), Ok(()));

        let mut reg = BindingRegistry::new();
        // Unbound key fails closed even with a cryptographically valid signature.
        prop_assert_eq!(
            verify_bound_signature(&reg, "alice", &pk_a, &preimage, &sig_a),
            Err(BindingError::UnboundKey { key_fingerprint: key_fingerprint(&pk_a) })
        );

        // Bind alice -> pk_a (idempotent on repeat; refuses rebinding pk_a to bob).
        prop_assert_eq!(reg.bind("alice", pk_a), Ok(()));
        prop_assert_eq!(reg.bind("alice", pk_a), Ok(()));
        prop_assert_eq!(
            reg.bind("bob", pk_a),
            Err(BindingError::IdentityMismatch {
                claimed: "bob".to_owned(),
                bound_to: "alice".to_owned(),
                key_fingerprint: key_fingerprint(&pk_a),
            })
        );

        // Valid bound signature verifies; claiming bob fails with IdentityMismatch.
        let verified = verify_bound_signature(&reg, "alice", &pk_a, &preimage, &sig_a)
            .expect("bound signature verifies");
        prop_assert_eq!(verified.identity, "alice");
        prop_assert_eq!(verified.key_fingerprint, key_fingerprint(&pk_a));

        prop_assert!(matches!(
            verify_bound_signature(&reg, "bob", &pk_a, &preimage, &sig_a),
            Err(BindingError::IdentityMismatch { .. })
        ), "expected Err");

        // Tampered signature under bound key returns BadSignature.
        let mut bad_sig = sig_a;
        bad_sig[flip_idx] ^= flip_mask;
        prop_assert_eq!(
            verify_bound_signature(&reg, "alice", &pk_a, &preimage, &bad_sig),
            Err(BindingError::BadSignature)
        );

        // One identity can hold multiple keys (rotation overlap), and retire removes all.
        if pk_b != pk_a {
            prop_assert_eq!(reg.bind("alice", pk_b), Ok(()));
            prop_assert_eq!(reg.retire_identity("alice"), 2);
        } else {
            prop_assert_eq!(reg.retire_identity("alice"), 1);
        }
        prop_assert!(!reg.is_bound("alice", &pk_a));
    }

    #[test]
    fn b05_legacy_preimage_v1_is_deterministic_and_omits_empty_after(
        author in "[a-f0-9]{16,64}",
        seq in 1u64..10_000u64,
        kind in "[a-z_]{3,16}",
        after in prop::collection::vec("[a-f0-9]{8,16}", 0..=4),
    ) {
        let val = serde_json::json!({"seq": seq});
        let body = LegacyBodyV1 {
            author: &author,
            seq,
            prev: "",
            kind: &kind,
            body: &val,
            after: &after,
        };
        let b1 = legacy_preimage_v1(&body).expect("encode preimage 1");
        let b2 = legacy_preimage_v1(&body).expect("encode preimage 2");
        prop_assert_eq!(&b1, &b2);
        let text = String::from_utf8(b1).expect("utf8 json");
        if after.is_empty() {
            prop_assert!(!text.contains("\"after\""));
        } else {
            prop_assert!(text.contains("\"after\""));
        }
    }

    #[test]
    fn b16_scoped_ledger_reserve_use_close_conservation(
        res_id in any::<[u8; 32]>(),
        cap_work in 1u64..500u64,
        want_work in 0u64..600u64,
        use_work in 0u64..600u64,
        now in 100u64..500u64,
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), cap_work);
        limits.insert((Scope::Tenant("t1".to_owned()), Dimension::Work), cap_work);

        let mut ledger = ScopedLedger::new(limits, 50);
        let mut vec = Vector::new();
        vec.insert(Dimension::Work, want_work);
        let scopes = vec![Scope::Node, Scope::Tenant("t1".to_owned())];
        let expires = now + 100;

        // Missing Scope::Node fails closed.
        prop_assert_eq!(
            ledger.reserve(res_id, vec.clone(), vec![Scope::Tenant("t1".to_owned())], expires, now),
            Err(BudgetError::MissingNodeScope)
        );

        let r = ledger.reserve(res_id, vec.clone(), scopes.clone(), expires, now);
        if want_work > cap_work {
            prop_assert!(matches!(r, Err(BudgetError::OverCap(_, Dimension::Work))));
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
            prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);
        } else {
            prop_assert_eq!(r, Ok(vec.clone()));
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want_work);

            // Idempotent retry with identical binding succeeds.
            prop_assert_eq!(ledger.reserve(res_id, vec, scopes, expires, now), Ok(BTreeMap::from([(Dimension::Work, want_work)])));

            let mut delta = Vector::new();
            delta.insert(Dimension::Work, use_work);
            let u = ledger.record_use(&res_id, &delta, now);
            if use_work > want_work {
                prop_assert_eq!(u, Err(BudgetError::OverReservation(Dimension::Work)));
                prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want_work);
                prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);
            } else {
                prop_assert_eq!(u, Ok(()));
                prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want_work - use_work);
                prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), use_work);
            }

            let released = ledger.close(&res_id).expect("close succeeds");
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
            let expected_spent = if use_work <= want_work { use_work } else { 0 };
            prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), expected_spent);
            prop_assert_eq!(released.get(&Dimension::Work).copied().unwrap_or(0), want_work - expected_spent);
        }
    }

    #[test]
    fn b16_child_allocator_hops_and_peer_slot_conservation(
        req_id in any::<[u8; 32]>(),
        parent_hops in 0u64..6u64,
        child_hops in 0u64..6u64,
        parent_slots in 0u64..10u64,
        child_slots in 0u64..10u64,
    ) {
        let mut grant_vec = Vector::new();
        grant_vec.insert(Dimension::Hops, parent_hops);
        grant_vec.insert(Dimension::PeerSlots, parent_slots);

        let mut alloc = ChildAllocator::new(Grant {
            request_id: RequestId(req_id),
            vector: grant_vec,
            deadline: 1_000,
        });

        let mut child_vec = Vector::new();
        child_vec.insert(Dimension::Hops, child_hops);
        child_vec.insert(Dimension::PeerSlots, child_slots);

        let res = alloc.allocate("peer-1", child_vec.clone(), 500);
        if parent_hops == 0 {
            prop_assert_eq!(res, Err(AllocError::NoHopsLeft));
        } else if child_hops >= parent_hops {
            prop_assert_eq!(res, Err(AllocError::TooDeep));
        } else if child_slots + 1 > parent_slots {
            prop_assert_eq!(res, Err(AllocError::Exhausted(Dimension::PeerSlots)));
        } else {
            let child_grant = res.expect("valid child allocation succeeds");
            prop_assert_eq!(child_grant.vector, child_vec);
            prop_assert_eq!(
                alloc.remaining().get(&Dimension::PeerSlots).copied().unwrap_or(0),
                parent_slots - (child_slots + 1)
            );
        }
    }
}
