//! Property-based tests for federation B05 signer identity binding.
//!
//! Covers key-fingerprint determinism, idempotent binding and cross-identity
//! rebind refusal, identity retirement, presence-vs-identity separation,
//! signature tampering rejection, and legacy v1 preimage determinism.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b05_signer_binding.rs"]
#[allow(dead_code)]
mod b05_signer_binding;

use b05_signer_binding::{
    BindingError, BindingRegistry, LegacyBodyV1, key_fingerprint, legacy_preimage_v1,
    verify_bound_signature, verify_signature_presence,
};
use ed25519_dalek::{Signer as _, SigningKey};
use proptest::prelude::*;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #[test]
    fn prop_key_fingerprint_is_deterministic_64_char_lowercase_hex(
        seed_a in any::<u8>(),
        seed_b in any::<u8>(),
    ) {
        let pk_a = key(seed_a).verifying_key().to_bytes();
        let pk_b = key(seed_b).verifying_key().to_bytes();

        let fp_a1 = key_fingerprint(&pk_a);
        let fp_a2 = key_fingerprint(&pk_a);
        prop_assert_eq!(&fp_a1, &fp_a2);
        prop_assert_eq!(fp_a1.len(), 64);
        prop_assert!(fp_a1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        if seed_a != seed_b {
            prop_assert_ne!(fp_a1, key_fingerprint(&pk_b));
        }
    }

    #[test]
    fn prop_registry_bind_idempotent_rejects_rebind_and_retires_cleanly(
        seed_a in 1u8..=100,
        seed_b in 101u8..=200,
        id_a in "[a-z]{3,12}",
        id_b in "[a-z]{3,12}",
    ) {
        prop_assume!(id_a != id_b);
        let pk_a = key(seed_a).verifying_key().to_bytes();
        let pk_b = key(seed_b).verifying_key().to_bytes();

        let mut reg = BindingRegistry::new();
        prop_assert_eq!(reg.bind(&id_a, pk_a), Ok(()));
        // Idempotent repeat bind of same (identity, key).
        prop_assert_eq!(reg.bind(&id_a, pk_a), Ok(()));
        prop_assert!(reg.is_bound(&id_a, &pk_a));
        prop_assert_eq!(reg.identity_for(&pk_a), Some(id_a.as_str()));

        // One identity may hold multiple keys (rotation overlap).
        prop_assert_eq!(reg.bind(&id_a, pk_b), Ok(()));
        prop_assert_eq!(reg.bindings().len(), 2);

        // Binding an already-bound key to a different identity must fail without overwrite.
        let err = reg.bind(&id_b, pk_a);
        prop_assert!(matches!(
            err,
            Err(BindingError::IdentityMismatch {
                ref claimed,
                ref bound_to,
                ..
            }) if claimed == &id_b && bound_to == &id_a
        ), "expected Err(IdentityMismatch)");
        prop_assert_eq!(reg.identity_for(&pk_a), Some(id_a.as_str()));

        // Retiring removes all keys for id_a and allows fresh binding to id_b.
        prop_assert_eq!(reg.retire_identity(&id_a), 2);
        prop_assert!(reg.identity_for(&pk_a).is_none());
        prop_assert_eq!(reg.bind(&id_b, pk_a), Ok(()));
        prop_assert_eq!(reg.identity_for(&pk_a), Some(id_b.as_str()));
    }

    #[test]
    fn prop_bound_signature_separates_presence_from_identity_and_rejects_tampering(
        seed in 1u8..=250,
        preimage in prop::collection::vec(any::<u8>(), 0..128),
        flip in 1u8..=255,
    ) {
        let sk = key(seed);
        let pk = sk.verifying_key().to_bytes();
        let sig = sk.sign(&preimage).to_bytes();

        // Presence succeeds even with no registry binding.
        prop_assert_eq!(verify_signature_presence(&pk, &preimage, &sig), Ok(()));

        // Bound verification fails closed with UnboundKey when registry is empty.
        let mut reg = BindingRegistry::new();
        prop_assert!(matches!(
            verify_bound_signature(&reg, "alice", &pk, &preimage, &sig),
            Err(BindingError::UnboundKey { .. })
        ), "expected Err(UnboundKey)");

        reg.bind("alice", pk).unwrap();

        // Impersonation fails with IdentityMismatch even for a valid signature.
        prop_assert!(matches!(
            verify_bound_signature(&reg, "bob", &pk, &preimage, &sig),
            Err(BindingError::IdentityMismatch {
                ref claimed,
                ref bound_to,
                ..
            }) if claimed == "bob" && bound_to == "alice"
        ), "expected Err(IdentityMismatch)");

        // Matching bound identity verifies and returns matching fingerprint.
        let verified = verify_bound_signature(&reg, "alice", &pk, &preimage, &sig).unwrap();
        prop_assert_eq!(verified.identity, "alice");
        prop_assert_eq!(verified.key_fingerprint, key_fingerprint(&pk));

        // Tampered signature fails BadSignature.
        let mut bad_sig = sig;
        bad_sig[0] ^= flip;
        prop_assert_eq!(
            verify_bound_signature(&reg, "alice", &pk, &preimage, &bad_sig),
            Err(BindingError::BadSignature)
        );
    }

    #[test]
    fn prop_legacy_preimage_v1_deterministic_and_after_omission(
        seq in any::<u64>(),
        text in "[a-zA-Z0-9 _-]{0,32}",
        after in prop::collection::vec("[a-f0-9]{8}", 0..4),
    ) {
        let body = serde_json::json!({ "text": text });
        let legacy = LegacyBodyV1 {
            author: "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60",
            seq,
            prev: "",
            kind: "document",
            body: &body,
            after: &after,
        };
        let b1 = legacy_preimage_v1(&legacy).unwrap();
        let b2 = legacy_preimage_v1(&legacy).unwrap();
        prop_assert_eq!(&b1, &b2);

        let as_str = std::str::from_utf8(&b1).unwrap();
        if after.is_empty() {
            prop_assert!(!as_str.contains("\"after\""));
        } else {
            prop_assert!(as_str.contains("\"after\""));
        }
    }
}
