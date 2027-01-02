//! ABI.md drift-audit note (2027-01-01): pure Rust host-side property test.
//! Verifies `id_sync::federation::slices::b05_signer_binding` only; defines no
//! `wasm32` `web_*` exports, `plaza_*` guest ABI v1 symbols, or
//! `roc_init`/`roc_update`/`roc_view` native stdio callbacks.
//! Property-based tests for `id_sync::federation::slices::b05_signer_binding`
//! (Crate Audit 1A, 2026-12-28 07:27 UTC; Refs #4406, Refs #25105).

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, ED25519_PUBLIC_KEY_LEN, ED25519_SIGNATURE_LEN, LegacyBodyV1,
    VerifiedIdentity, key_fingerprint, legacy_preimage_v1, verify_bound_signature,
    verify_signature_presence,
};
use proptest::prelude::*;
use serde_json::json;

fn arb_seed() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_identity() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{1,15}"
}

proptest! {
    #[test]
    fn key_fingerprint_is_64_lowercase_hex_and_injective(
        k1 in arb_seed(),
        k2 in arb_seed(),
    ) {
        let fp1 = key_fingerprint(&k1);
        let fp2 = key_fingerprint(&k2);

        prop_assert_eq!(fp1.len(), ED25519_PUBLIC_KEY_LEN * 2);
        prop_assert!(fp1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(k1 == k2, fp1 == fp2);
    }

    #[test]
    fn bind_idempotence_rotation_conflict_and_retirement(
        id_a in arb_identity(),
        id_b in arb_identity(),
        k1 in arb_seed(),
        k2 in arb_seed(),
        k3 in arb_seed(),
    ) {
        prop_assume!(id_a != id_b);
        prop_assume!(k1 != k2 && k1 != k3 && k2 != k3);

        let mut reg = BindingRegistry::new();
        prop_assert!(reg.is_empty());
        prop_assert_eq!(reg.len(), 0);
        prop_assert_eq!(reg.distinct_identity_count(), 0);

        // Initial bind + idempotent re-bind.
        prop_assert_eq!(reg.bind(&id_a, k1), Ok(()));
        prop_assert_eq!(reg.bind(&id_a, k1), Ok(()));
        prop_assert_eq!(reg.len(), 1);
        prop_assert_eq!(reg.key_count_for(&id_a), 1);
        prop_assert!(reg.has_identity(&id_a));
        prop_assert!(reg.is_bound(&id_a, &k1));
        prop_assert_eq!(reg.identity_for(&k1), Some(id_a.as_str()));

        // Multi-key rotation under the same identity.
        prop_assert_eq!(reg.bind(&id_a, k2), Ok(()));
        prop_assert_eq!(reg.bind(&id_b, k3), Ok(()));
        prop_assert_eq!(reg.len(), 3);
        prop_assert_eq!(reg.key_count_for(&id_a), 2);
        prop_assert_eq!(reg.key_count_for(&id_b), 1);
        prop_assert_eq!(reg.distinct_identity_count(), 2);

        // Cross-identity re-bind is rejected without mutating the registry.
        let conflict = reg.bind(&id_b, k1);
        prop_assert_eq!(
            conflict.clone(),
            Err(BindingError::IdentityMismatch {
                claimed: id_b.clone(),
                bound_to: id_a.clone(),
                key_fingerprint: key_fingerprint(&k1),
            })
        );
        if let Err(err) = conflict {
            prop_assert!(err.is_identity_failure());
            prop_assert_eq!(err.label(), "identity_mismatch");
        }
        prop_assert_eq!(reg.len(), 3);
        prop_assert_eq!(reg.identity_for(&k1), Some(id_a.as_str()));

        // Retiring id_a removes exactly its two keys and preserves id_b.
        prop_assert_eq!(reg.retire_identity(&id_a), 2);
        prop_assert_eq!(reg.retire_identity(&id_a), 0);
        prop_assert!(!reg.has_identity(&id_a));
        prop_assert_eq!(reg.key_count_for(&id_a), 0);
        prop_assert_eq!(reg.identity_for(&k1), None);
        prop_assert_eq!(reg.identity_for(&k2), None);
        prop_assert_eq!(reg.len(), 1);
        prop_assert_eq!(reg.distinct_identity_count(), 1);
        prop_assert!(reg.is_bound(&id_b, &k3));
    }

    #[test]
    fn verify_bound_signature_enforces_identity_before_crypto(
        id_a in arb_identity(),
        id_b in arb_identity(),
        seed_a in arb_seed(),
        seed_unbound in arb_seed(),
        preimage in prop::collection::vec(any::<u8>(), 1..128),
        flip_idx in 0usize..ED25519_SIGNATURE_LEN,
        flip_mask in 1u8..=u8::MAX,
    ) {
        prop_assume!(id_a != id_b);
        prop_assume!(seed_a != seed_unbound);

        let sk_a = SigningKey::from_bytes(&seed_a);
        let vk_a = sk_a.verifying_key().to_bytes();
        let sig_a = sk_a.sign(&preimage).to_bytes();

        let sk_u = SigningKey::from_bytes(&seed_unbound);
        let vk_u = sk_u.verifying_key().to_bytes();
        let sig_u = sk_u.sign(&preimage).to_bytes();

        let mut reg = BindingRegistry::new();
        prop_assert_eq!(reg.bind(&id_a, vk_a), Ok(()));

        // 1. Valid signature under an unbound key proves presence, never identity.
        prop_assert_eq!(verify_signature_presence(&vk_u, &preimage, &sig_u), Ok(()));
        let unbound_err = verify_bound_signature(&reg, &id_a, &vk_u, &preimage, &sig_u);
        prop_assert_eq!(
            unbound_err.clone(),
            Err(BindingError::UnboundKey {
                key_fingerprint: key_fingerprint(&vk_u),
            })
        );
        if let Err(err) = unbound_err {
            prop_assert!(err.is_identity_failure());
            prop_assert_eq!(err.label(), "unbound_key");
        }

        // 2. Bound key claiming another identity fails with IdentityMismatch even with a valid
        //    or corrupted signature (binding check precedes signature check).
        let mut bad_sig = sig_a;
        bad_sig[flip_idx] ^= flip_mask;
        for sig in [&sig_a, &bad_sig] {
            let mismatch = verify_bound_signature(&reg, &id_b, &vk_a, &preimage, sig);
            prop_assert_eq!(
                mismatch,
                Err(BindingError::IdentityMismatch {
                    claimed: id_b.clone(),
                    bound_to: id_a.clone(),
                    key_fingerprint: key_fingerprint(&vk_a),
                })
            );
        }

        // 3. Matching identity + valid signature succeeds with exact fingerprint.
        prop_assert_eq!(
            verify_bound_signature(&reg, &id_a, &vk_a, &preimage, &sig_a),
            Ok(VerifiedIdentity {
                identity: id_a.clone(),
                key_fingerprint: key_fingerprint(&vk_a),
            })
        );

        // 4. Matching identity + tampered signature fails with BadSignature (not identity failure).
        let crypto_err = verify_bound_signature(&reg, &id_a, &vk_a, &preimage, &bad_sig);
        prop_assert_eq!(crypto_err.clone(), Err(BindingError::BadSignature));
        if let Err(err) = crypto_err {
            prop_assert!(!err.is_identity_failure());
            prop_assert_eq!(err.label(), "bad_signature");
        }
    }

    #[test]
    fn legacy_preimage_v1_determinism_and_after_omission(
        author in "[0-9a-f]{8,16}",
        seq in 1u64..100_000,
        prev in "[0-9a-f]{0,16}",
        kind in "[a-z_]{3,12}",
        val in any::<i64>(),
        after in prop::collection::vec("[0-9a-f]{4,8}", 0..4),
    ) {
        let body_val = json!({ "v": val });
        let legacy = LegacyBodyV1 {
            author: &author,
            seq,
            prev: &prev,
            kind: &kind,
            body: &body_val,
            after: &after,
        };

        let bytes1 = legacy_preimage_v1(&legacy);
        let bytes2 = legacy_preimage_v1(&legacy);
        prop_assert!(bytes1.is_ok());
        prop_assert_eq!(bytes1.as_ref().ok(), bytes2.as_ref().ok());

        if let Ok(raw) = bytes1 {
            let text = String::from_utf8_lossy(&raw);
            let idx_author = text.find("\"author\"");
            let idx_seq = text.find("\"seq\"");
            let idx_prev = text.find("\"prev\"");
            let idx_kind = text.find("\"kind\"");
            let idx_body = text.find("\"body\"");
            prop_assert!(idx_author < idx_seq);
            prop_assert!(idx_seq < idx_prev);
            prop_assert!(idx_prev < idx_kind);
            prop_assert!(idx_kind < idx_body);
            prop_assert_eq!(text.contains("\"after\""), !after.is_empty());
        }
    }
}
