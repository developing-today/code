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
use id_sync::federation::slices::b05_signer_binding::ED25519_PUBLIC_KEY_LEN;
use id_sync::federation::slices::b05_signer_binding::ED25519_SIGNATURE_LEN;
use id_sync::federation::slices::b05_signer_binding::VerifiedIdentity;
use id_sync::artifact::signed_bytes;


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

fn identity_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_\\-]{0,23}".prop_map(String::from)
}

proptest! {
    #[test]
    fn key_fingerprint_is_64_lowercase_hex_deterministic_and_injective(
        a in key_seed_strategy(),
        b in key_seed_strategy(),
    ) {
        let fp_a1 = key_fingerprint(&a);
        let fp_a2 = key_fingerprint(&a);
        let fp_b = key_fingerprint(&b);

        prop_assert_eq!(&fp_a1, &fp_a2);
        prop_assert_eq!(fp_a1.len(), 64);
        prop_assert!(
            fp_a1
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        );
        if a != b {
            prop_assert_ne!(fp_a1, fp_b);
        } else {
            prop_assert_eq!(fp_a1, fp_b);
        }
    }

    #[test]
    fn registry_bind_is_idempotent_and_rejects_cross_identity_rebind(
        id_a in identity_strategy(),
        id_b in identity_strategy(),
        seed_1 in key_seed_strategy(),
        seed_2 in key_seed_strategy(),
    ) {
        prop_assume!(id_a != id_b);
        let vk_1 = SigningKey::from_bytes(&seed_1).verifying_key().to_bytes();
        let vk_2 = SigningKey::from_bytes(&seed_2).verifying_key().to_bytes();
        prop_assume!(vk_1 != vk_2);

        let mut registry = BindingRegistry::new();
        prop_assert_eq!(registry.bind(&id_a, vk_1), Ok(()));
        // Re-binding the exact same (identity, key) pair is idempotent.
        prop_assert_eq!(registry.bind(&id_a, vk_1), Ok(()));
        prop_assert_eq!(registry.bindings().len(), 1);
        prop_assert!(registry.is_bound(&id_a, &vk_1));
        prop_assert_eq!(registry.identity_for(&vk_1), Some(id_a.as_str()));

        // One identity may hold multiple keys (rotation overlap).
        prop_assert_eq!(registry.bind(&id_a, vk_2), Ok(()));
        prop_assert_eq!(registry.bindings().len(), 2);
        prop_assert!(registry.is_bound(&id_a, &vk_2));

        // Binding an already-bound key to a different identity fails closed
        // without mutating existing bindings.
        let err = registry.bind(&id_b, vk_1);
        prop_assert_eq!(
            err,
            Err(BindingError::IdentityMismatch {
                claimed: id_b.clone(),
                bound_to: id_a.clone(),
                key_fingerprint: key_fingerprint(&vk_1),
            })
        );
        prop_assert_eq!(registry.bindings().len(), 2);
        prop_assert_eq!(registry.identity_for(&vk_1), Some(id_a.as_str()));
        prop_assert!(!registry.is_bound(&id_b, &vk_1));
    }

    #[test]
    fn retire_identity_removes_only_target_and_blocks_subsequent_verification(
        id_a in identity_strategy(),
        id_b in identity_strategy(),
        seed_a1 in key_seed_strategy(),
        seed_a2 in key_seed_strategy(),
        seed_b in key_seed_strategy(),
        preimage in prop::collection::vec(any::<u8>(), 0..96),
    ) {
        prop_assume!(id_a != id_b);
        let sk_a1 = SigningKey::from_bytes(&seed_a1);
        let sk_a2 = SigningKey::from_bytes(&seed_a2);
        let sk_b = SigningKey::from_bytes(&seed_b);
        let vk_a1 = sk_a1.verifying_key().to_bytes();
        let vk_a2 = sk_a2.verifying_key().to_bytes();
        let vk_b = sk_b.verifying_key().to_bytes();
        prop_assume!(vk_a1 != vk_a2 && vk_a1 != vk_b && vk_a2 != vk_b);

        let mut registry = BindingRegistry::new();
        prop_assert_eq!(registry.bind(&id_a, vk_a1), Ok(()));
        prop_assert_eq!(registry.bind(&id_a, vk_a2), Ok(()));
        prop_assert_eq!(registry.bind(&id_b, vk_b), Ok(()));

        let removed = registry.retire_identity(&id_a);
        prop_assert_eq!(removed, 2);
        prop_assert_eq!(registry.retire_identity(&id_a), 0);
        prop_assert_eq!(registry.bindings().len(), 1);
        prop_assert!(!registry.is_bound(&id_a, &vk_a1));
        prop_assert!(registry.is_bound(&id_b, &vk_b));

        let sig_a1: [u8; ED25519_SIGNATURE_LEN] = sk_a1.sign(&preimage).to_bytes();
        let sig_b: [u8; ED25519_SIGNATURE_LEN] = sk_b.sign(&preimage).to_bytes();

        prop_assert_eq!(
            verify_bound_signature(&registry, &id_a, &vk_a1, &preimage, &sig_a1),
            Err(BindingError::UnboundKey {
                key_fingerprint: key_fingerprint(&vk_a1),
            })
        );
        prop_assert_eq!(
            verify_bound_signature(&registry, &id_b, &vk_b, &preimage, &sig_b),
            Ok(VerifiedIdentity {
                identity: id_b,
                key_fingerprint: key_fingerprint(&vk_b),
            })
        );
    }

    #[test]
    fn verify_bound_signature_enforces_identity_before_crypto_and_rejects_tamper(
        id_a in identity_strategy(),
        id_b in identity_strategy(),
        seed_a in key_seed_strategy(),
        seed_unbound in key_seed_strategy(),
        preimage in prop::collection::vec(any::<u8>(), 1..128),
        flip_idx in 0usize..ED25519_SIGNATURE_LEN,
        flip_mask in 1u8..=u8::MAX,
    ) {
        prop_assume!(id_a != id_b);
        let sk_a = SigningKey::from_bytes(&seed_a);
        let sk_unbound = SigningKey::from_bytes(&seed_unbound);
        let vk_a = sk_a.verifying_key().to_bytes();
        let vk_unbound = sk_unbound.verifying_key().to_bytes();
        prop_assume!(vk_a != vk_unbound);

        let mut registry = BindingRegistry::new();
        prop_assert_eq!(registry.bind(&id_a, vk_a), Ok(()));

        let sig_a: [u8; ED25519_SIGNATURE_LEN] = sk_a.sign(&preimage).to_bytes();
        let sig_unbound: [u8; ED25519_SIGNATURE_LEN] = sk_unbound.sign(&preimage).to_bytes();

        // Presence alone passes for the unbound key, but bound verification fails closed.
        prop_assert_eq!(
            verify_signature_presence(&vk_unbound, &preimage, &sig_unbound),
            Ok(())
        );
        prop_assert_eq!(
            verify_bound_signature(&registry, &id_a, &vk_unbound, &preimage, &sig_unbound),
            Err(BindingError::UnboundKey {
                key_fingerprint: key_fingerprint(&vk_unbound),
            })
        );

        // Claiming a different identity fails with IdentityMismatch even for a valid signature.
        prop_assert_eq!(
            verify_bound_signature(&registry, &id_b, &vk_a, &preimage, &sig_a),
            Err(BindingError::IdentityMismatch {
                claimed: id_b,
                bound_to: id_a.clone(),
                key_fingerprint: key_fingerprint(&vk_a),
            })
        );

        // Correct identity + valid signature succeeds.
        prop_assert_eq!(
            verify_bound_signature(&registry, &id_a, &vk_a, &preimage, &sig_a),
            Ok(VerifiedIdentity {
                identity: id_a.clone(),
                key_fingerprint: key_fingerprint(&vk_a),
            })
        );

        // Flipping any bit in the signature yields BadSignature.
        let mut bad_sig = sig_a;
        bad_sig[flip_idx] ^= flip_mask;
        prop_assert_eq!(
            verify_bound_signature(&registry, &id_a, &vk_a, &preimage, &bad_sig),
            Err(BindingError::BadSignature)
        );

        // Flipping any bit in the preimage yields BadSignature.
        let mut bad_preimage = preimage;
        bad_preimage[0] ^= flip_mask;
        prop_assert_eq!(
            verify_bound_signature(&registry, &id_a, &vk_a, &bad_preimage, &sig_a),
            Err(BindingError::BadSignature)
        );
    }

    #[test]
    fn legacy_preimage_v1_matches_production_artifact_signed_bytes(
        author in "[0-9a-f]{64}",
        seq in any::<u64>(),
        prev in "[0-9a-f]{0,64}",
        kind in "[a-z][a-z0-9_.]{0,15}",
        text in "[a-zA-Z0-9 _\\-]{0,32}",
        count in any::<u64>(),
        after in prop::collection::vec("[0-9a-f]{16}", 0..4),
    ) {
        let body = serde_json::json!({
            "text": text,
            "count": count,
        });
        let legacy = LegacyBodyV1 {
            author: &author,
            seq,
            prev: &prev,
            kind: &kind,
            body: &body,
            after: &after,
        };
        // Exercise Debug implementation added for missing_debug_implementations.
        let debug_repr = format!("{legacy:?}");
        prop_assert!(debug_repr.contains("LegacyBodyV1"));

        let Ok(v1_bytes) = legacy_preimage_v1(&legacy) else {
            return Err(TestCaseError::fail("legacy_preimage_v1 failed"));
        };
        let Ok(prod_bytes) = signed_bytes(&author, seq, &prev, &kind, &body, &after) else {
            return Err(TestCaseError::fail("artifact::signed_bytes failed"));
        };
        prop_assert_eq!(&v1_bytes, &prod_bytes);

        let Ok(as_utf8) = String::from_utf8(v1_bytes) else {
            return Err(TestCaseError::fail("legacy preimage is not valid UTF-8"));
        };
        if after.is_empty() {
            prop_assert!(!as_utf8.contains("\"after\""));
        } else {
            prop_assert!(as_utf8.contains("\"after\""));
        }
    }
}

fn key_seed_strategy() -> impl Strategy<Value = [u8; ED25519_PUBLIC_KEY_LEN]> {
    prop::array::uniform32(any::<u8>())
}
