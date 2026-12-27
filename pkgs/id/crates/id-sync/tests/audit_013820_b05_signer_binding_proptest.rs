#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::federation::slices::b05_signer_binding`] (Run 117).
//!
//! Covers `key_fingerprint` lowercase-hex format and injectivity, `BindingRegistry` idempotent
//! re-binding, multi-key rotation, cross-identity hijack refusal, and `retire_identity`
//! conservation; `verify_bound_signature` two-stage identity-before-crypto precedence; and
//! `legacy_preimage_v1` deterministic compact JSON and `after` omission invariants.
//!
//! Refs #10208, #9110.

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, LegacyBodyV1, VerifiedIdentity, key_fingerprint,
    legacy_preimage_v1, verify_bound_signature, verify_signature_presence,
};
use proptest::prelude::*;

fn arb_identity() -> impl Strategy<Value = String> {
    "id-[a-z0-9]{1,12}"
}

proptest! {
    #[test]
    fn key_fingerprint_is_64_lowercase_hex_and_injective(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
    ) {
        let fp_a = key_fingerprint(&key_a);
        let fp_b = key_fingerprint(&key_b);
        prop_assert_eq!(fp_a.len(), 64);
        prop_assert!(fp_a.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(fp_a == fp_b, key_a == key_b);
    }

    #[test]
    fn registry_bind_rotation_conflict_and_retire_invariants(
        id_a in arb_identity(),
        id_b in arb_identity(),
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
    ) {
        prop_assume!(id_a != id_b);
        prop_assume!(k1 != k2);

        let mut reg = BindingRegistry::new();
        prop_assert!(reg.is_empty());

        // Bind k1 and k2 to id_a (rotation overlap).
        prop_assert_eq!(reg.bind(&id_a, k1), Ok(()));
        prop_assert_eq!(reg.bind(&id_a, k1), Ok(())); // idempotent
        prop_assert_eq!(reg.len(), 1);
        prop_assert_eq!(reg.bind(&id_a, k2), Ok(()));
        prop_assert_eq!(reg.len(), 2);
        prop_assert_eq!(reg.key_count_for(&id_a), 2);
        prop_assert_eq!(reg.distinct_identity_count(), 1);
        prop_assert!(reg.has_identity(&id_a));
        prop_assert!(reg.is_bound(&id_a, &k1));
        prop_assert!(reg.is_bound(&id_a, &k2));
        prop_assert_eq!(reg.identity_for(&k1), Some(id_a.as_str()));

        // Re-binding k1 to a different identity must fail without mutating the registry.
        let err = reg.bind(&id_b, k1).unwrap_err();
        prop_assert_eq!(err.label(), "identity_mismatch");
        prop_assert!(err.is_identity_failure());
        prop_assert_eq!(
            err,
            BindingError::IdentityMismatch {
                claimed: id_b.clone(),
                bound_to: id_a.clone(),
                key_fingerprint: key_fingerprint(&k1),
            }
        );
        prop_assert_eq!(reg.len(), 2);
        prop_assert!(!reg.has_identity(&id_b));

        // Retiring id_a removes both keys cleanly.
        let removed = reg.retire_identity(&id_a);
        prop_assert_eq!(removed, 2);
        prop_assert!(reg.is_empty());
        prop_assert!(!reg.has_identity(&id_a));
        prop_assert_eq!(reg.retire_identity(&id_a), 0);
    }

    #[test]
    fn verify_bound_signature_enforces_identity_before_crypto(
        seed in any::<[u8; 32]>(),
        id_a in arb_identity(),
        id_b in arb_identity(),
        preimage in prop::collection::vec(any::<u8>(), 1..128),
        flip_idx in 0usize..64,
    ) {
        prop_assume!(id_a != id_b);

        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let sig = sk.sign(&preimage).to_bytes();

        // Raw signature presence succeeds even with no binding.
        prop_assert_eq!(verify_signature_presence(&vk, &preimage, &sig), Ok(()));

        // Unbound key fails with UnboundKey (identity failure) despite valid signature.
        let mut reg = BindingRegistry::new();
        let unbound_err = verify_bound_signature(&reg, &id_a, &vk, &preimage, &sig).unwrap_err();
        prop_assert_eq!(unbound_err.label(), "unbound_key");
        prop_assert!(unbound_err.is_identity_failure());
        prop_assert_eq!(
            unbound_err,
            BindingError::UnboundKey {
                key_fingerprint: key_fingerprint(&vk),
            }
        );

        // Bind vk to id_a.
        reg.bind(&id_a, vk).unwrap();

        // Valid bound signature verifies and returns exact VerifiedIdentity.
        prop_assert_eq!(
            verify_bound_signature(&reg, &id_a, &vk, &preimage, &sig),
            Ok(VerifiedIdentity {
                identity: id_a.clone(),
                key_fingerprint: key_fingerprint(&vk),
            })
        );

        // Claiming id_b with a corrupted signature still returns IdentityMismatch (identity first).
        let mut bad_sig = sig;
        bad_sig[flip_idx] ^= 0x01;
        let mismatch_err =
            verify_bound_signature(&reg, &id_b, &vk, &preimage, &bad_sig).unwrap_err();
        prop_assert_eq!(mismatch_err.label(), "identity_mismatch");
        prop_assert!(mismatch_err.is_identity_failure());

        // Claiming id_a with a corrupted signature fails with BadSignature (crypto failure).
        let bad_sig_err =
            verify_bound_signature(&reg, &id_a, &vk, &preimage, &bad_sig).unwrap_err();
        prop_assert_eq!(bad_sig_err.clone(), BindingError::BadSignature);
        prop_assert_eq!(bad_sig_err.label(), "bad_signature");
        prop_assert!(!bad_sig_err.is_identity_failure());
    }

    #[test]
    fn legacy_preimage_v1_is_deterministic_and_omits_empty_after(
        author in "[0-9a-f]{64}",
        seq in 1u64..100_000,
        prev in "[0-9a-f]{0,64}",
        kind in "[a-z_]{3,16}",
        after in prop::collection::vec("[0-9a-f]{16}", 0..4),
    ) {
        let body_val = serde_json::json!({"msg": "ok"});
        let legacy = LegacyBodyV1 {
            author: &author,
            seq,
            prev: &prev,
            kind: &kind,
            body: &body_val,
            after: &after,
        };
        let bytes1 = legacy_preimage_v1(&legacy).unwrap();
        let bytes2 = legacy_preimage_v1(&legacy).unwrap();
        prop_assert_eq!(&bytes1, &bytes2);

        let text = String::from_utf8(bytes1).unwrap();
        if after.is_empty() {
            prop_assert!(!text.contains("\"after\""));
        } else {
            prop_assert!(text.contains("\"after\""));
        }
        // Field order starts with author, then seq, then prev.
        let i_author = text.find("\"author\":").unwrap();
        let i_seq = text.find("\"seq\":").unwrap();
        let i_prev = text.find("\"prev\":").unwrap();
        let i_kind = text.find("\"kind\":").unwrap();
        let i_body = text.find("\"body\":").unwrap();
        prop_assert!(i_author < i_seq && i_seq < i_prev && i_prev < i_kind && i_kind < i_body);
    }
}
