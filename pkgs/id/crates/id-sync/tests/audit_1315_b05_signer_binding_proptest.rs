//! Property-based audit suite for `id_sync::federation::slices::b05_signer_binding`
//! (`Refs #4406`, `Refs #25105`).
//!
//! Covers `key_fingerprint` 64-char lowercase hex encoding, `BindingRegistry`
//! idempotence, multi-key binding, impersonation refusal, and identity
//! retirement, identity-before-crypto verification precedence in
//! `verify_bound_signature`, `BindingError` classification, and
//! `legacy_preimage_v1` deterministic field-order serialization.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, LegacyBodyV1, key_fingerprint, legacy_preimage_v1,
    verify_bound_signature, verify_signature_presence,
};
use proptest::prelude::*;

fn arb_identity() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{1,20}"
}

proptest! {
    #[test]
    fn key_fingerprint_is_64_lowercase_hex_and_bijective(
        vk_a in any::<[u8; 32]>(),
        vk_b in any::<[u8; 32]>(),
    ) {
        let fp_a = key_fingerprint(&vk_a);
        prop_assert_eq!(fp_a.len(), 64);
        prop_assert!(fp_a.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        // Decode pairs back to verify exact byte representation.
        let mut decoded = [0u8; 32];
        for (idx, chunk) in fp_a.as_bytes().chunks_exact(2).enumerate() {
            let s = std::str::from_utf8(chunk).unwrap();
            decoded[idx] = u8::from_str_radix(s, 16).unwrap();
        }
        prop_assert_eq!(decoded, vk_a);
        prop_assert_eq!(fp_a == key_fingerprint(&vk_b), vk_a == vk_b);
    }

    #[test]
    fn registry_idempotence_multi_key_impersonation_and_retirement(
        id_a in arb_identity(),
        id_b in arb_identity(),
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
    ) {
        prop_assume!(id_a != id_b);
        let vk1 = SigningKey::from_bytes(&seed1).verifying_key().to_bytes();
        let vk2 = SigningKey::from_bytes(&seed2).verifying_key().to_bytes();
        prop_assume!(vk1 != vk2);

        let mut reg = BindingRegistry::new();
        prop_assert!(reg.is_empty());
        prop_assert_eq!(reg.len(), 0);
        prop_assert_eq!(reg.distinct_identity_count(), 0);

        // Bind first key and re-bind idempotently.
        prop_assert_eq!(reg.bind(&id_a, vk1), Ok(()));
        prop_assert_eq!(reg.bind(&id_a, vk1), Ok(()));
        prop_assert_eq!(reg.len(), 1);
        prop_assert_eq!(reg.key_count_for(&id_a), 1);
        prop_assert!(reg.has_identity(&id_a));
        prop_assert!(reg.is_bound(&id_a, &vk1));
        prop_assert_eq!(reg.identity_for(&vk1), Some(id_a.as_str()));

        // Same identity may hold multiple keys (rotation overlap).
        prop_assert_eq!(reg.bind(&id_a, vk2), Ok(()));
        prop_assert_eq!(reg.len(), 2);
        prop_assert_eq!(reg.key_count_for(&id_a), 2);
        prop_assert_eq!(reg.distinct_identity_count(), 1);

        // Binding an already-bound key to a different identity fails without mutation.
        let err = reg.bind(&id_b, vk1).unwrap_err();
        prop_assert_eq!(
            err,
            BindingError::IdentityMismatch {
                claimed: id_b.clone(),
                bound_to: id_a.clone(),
                key_fingerprint: key_fingerprint(&vk1),
            }
        );
        prop_assert_eq!(reg.len(), 2);
        prop_assert!(!reg.has_identity(&id_b));

        // Retiring id_a removes both keys and returns exact count.
        prop_assert_eq!(reg.retire_identity(&id_a), 2);
        prop_assert!(reg.is_empty());
        prop_assert_eq!(reg.key_count_for(&id_a), 0);
        prop_assert_eq!(reg.identity_for(&vk1), None);
        prop_assert_eq!(reg.retire_identity(&id_a), 0);
    }

    #[test]
    fn verify_bound_signature_enforces_identity_before_crypto(
        id_a in arb_identity(),
        id_b in arb_identity(),
        seed_a in any::<[u8; 32]>(),
        seed_unbound in any::<[u8; 32]>(),
        preimage in prop::collection::vec(any::<u8>(), 0..=128),
        flip_idx in any::<usize>(),
    ) {
        prop_assume!(id_a != id_b);
        let sk_a = SigningKey::from_bytes(&seed_a);
        let sk_u = SigningKey::from_bytes(&seed_unbound);
        let vk_a = sk_a.verifying_key().to_bytes();
        let vk_u = sk_u.verifying_key().to_bytes();
        prop_assume!(vk_a != vk_u);

        let mut reg = BindingRegistry::new();
        reg.bind(&id_a, vk_a).unwrap();

        let sig_a = sk_a.sign(&preimage).to_bytes();
        let sig_u = sk_u.sign(&preimage).to_bytes();

        // Bound key + matching identity + valid signature succeeds.
        let verified = verify_bound_signature(&reg, &id_a, &vk_a, &preimage, &sig_a).unwrap();
        prop_assert_eq!(verified.identity, id_a.clone());
        prop_assert_eq!(verified.key_fingerprint, key_fingerprint(&vk_a));

        // Unbound key with valid crypto signature still fails as UnboundKey (identity failure).
        prop_assert_eq!(verify_signature_presence(&vk_u, &preimage, &sig_u), Ok(()));
        let unbound_err =
            verify_bound_signature(&reg, &id_a, &vk_u, &preimage, &sig_u).unwrap_err();
        prop_assert!(unbound_err.is_identity_failure());
        prop_assert_eq!(unbound_err.label(), "unbound_key");
        prop_assert_eq!(
            unbound_err,
            BindingError::UnboundKey {
                key_fingerprint: key_fingerprint(&vk_u),
            }
        );

        // Bound key claiming wrong identity fails as IdentityMismatch even with invalid/valid sig.
        let mut bad_sig_a = sig_a;
        bad_sig_a[flip_idx % 64] ^= 0x01;
        let mismatch_err =
            verify_bound_signature(&reg, &id_b, &vk_a, &preimage, &bad_sig_a).unwrap_err();
        prop_assert!(mismatch_err.is_identity_failure());
        prop_assert_eq!(mismatch_err.label(), "identity_mismatch");
        prop_assert_eq!(
            mismatch_err,
            BindingError::IdentityMismatch {
                claimed: id_b,
                bound_to: id_a.clone(),
                key_fingerprint: key_fingerprint(&vk_a),
            }
        );

        // Matching bound identity + tampered signature fails as BadSignature (crypto failure).
        let bad_sig_err =
            verify_bound_signature(&reg, &id_a, &vk_a, &preimage, &bad_sig_a).unwrap_err();
        prop_assert!(!bad_sig_err.is_identity_failure());
        prop_assert_eq!(bad_sig_err.label(), "bad_signature");
        prop_assert_eq!(bad_sig_err, BindingError::BadSignature);
    }

    #[test]
    fn legacy_preimage_v1_is_deterministic_and_omits_empty_after(
        author in arb_identity(),
        seq in 1u64..=10_000u64,
        prev in "[a-f0-9]{0,16}",
        kind in "[a-z_]{1,16}",
        after in prop::collection::vec("[a-f0-9]{4,12}", 0..=3),
    ) {
        let body_val = serde_json::json!({ "seq": seq, "ok": true });
        let v1 = LegacyBodyV1 {
            author: &author,
            seq,
            prev: &prev,
            kind: &kind,
            body: &body_val,
            after: &after,
        };
        let bytes1 = legacy_preimage_v1(&v1).unwrap();
        let bytes2 = legacy_preimage_v1(&v1).unwrap();
        prop_assert_eq!(&bytes1, &bytes2);

        let text = std::str::from_utf8(&bytes1).unwrap();
        let pos_author = text.find("\"author\":\").unwrap();
        let pos_seq = text.find("\"seq\":\").unwrap();
        let pos_prev = text.find("\"prev\":\").unwrap();
        let pos_kind = text.find("\"kind\":\").unwrap();
        let pos_body = text.find("\"body\":\").unwrap();
        prop_assert!(pos_author < pos_seq);
        prop_assert!(pos_seq < pos_prev);
        prop_assert!(pos_prev < pos_kind);
        prop_assert!(pos_kind < pos_body);

        if after.is_empty() {
            prop_assert!(!text.contains("\"after\":\"));
        } else {
            let pos_after = text.find("\"after\":\").unwrap();
            prop_assert!(pos_body < pos_after);
        }
    }
}
