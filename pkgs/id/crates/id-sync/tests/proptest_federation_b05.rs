//! Property-based tests for B05 signer identity binding (`b05_signer_binding.rs`).
//!
//! Verifies key-fingerprint injectivity/format, binding registry idempotency and
//! cross-identity collision refusal, identity retirement isolation, strict
//! identity-before-signature error precedence, and `legacy_preimage_v1` JSON
//! determinism and `after`-field omission rules.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

#[path = "../src/federation/slices/b05_signer_binding.rs"]
mod b05_signer_binding;

use b05_signer_binding::{
    BindingError, BindingRegistry, LegacyBodyV1, key_fingerprint, legacy_preimage_v1,
    verify_bound_signature, verify_signature_presence,
};
use ed25519_dalek::{Signer, SigningKey};
use proptest::prelude::*;

fn identity_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,23}"
}

fn seed_strategy() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>()
}

proptest! {
    #[test]
    fn key_fingerprint_is_64_lowercase_hex_and_injective(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
    ) {
        let fp1 = key_fingerprint(&k1);
        let fp2 = key_fingerprint(&k2);
        prop_assert_eq!(fp1.len(), 64);
        prop_assert!(fp1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(fp1.clone(), key_fingerprint(&k1));
        prop_assert_eq!(k1 == k2, fp1 == fp2);
    }

    #[test]
    fn binding_registry_is_idempotent_and_rejects_cross_identity_rebind(
        id_a in identity_strategy(),
        id_b in identity_strategy(),
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
    ) {
        prop_assume!(id_a != id_b);
        prop_assume!(k1 != k2);

        let mut reg = BindingRegistry::new();
        prop_assert_eq!(reg.bind(&id_a, k1), Ok(()));
        // Idempotent re-bind for the same identity does not duplicate entries.
        prop_assert_eq!(reg.bind(&id_a, k1), Ok(()));
        prop_assert_eq!(reg.bindings().len(), 1);
        prop_assert_eq!(reg.identity_for(&k1), Some(id_a.as_str()));
        prop_assert!(reg.is_bound(&id_a, &k1));
        prop_assert!(!reg.is_bound(&id_b, &k1));

        // Re-binding the same key to a distinct identity fails without mutating state.
        let err = reg.bind(&id_b, k1).unwrap_err();
        prop_assert_eq!(
            err,
            BindingError::IdentityMismatch {
                claimed: id_b.clone(),
                bound_to: id_a.clone(),
                key_fingerprint: key_fingerprint(&k1),
            }
        );
        prop_assert_eq!(reg.identity_for(&k1), Some(id_a.as_str()));
        prop_assert_eq!(reg.bindings().len(), 1);

        // One identity may hold multiple distinct keys (rotation overlap).
        prop_assert_eq!(reg.bind(&id_a, k2), Ok(()));
        prop_assert_eq!(reg.bindings().len(), 2);
        prop_assert!(reg.is_bound(&id_a, &k2));
    }

    #[test]
    fn retire_identity_removes_only_target_bindings(
        id_a in identity_strategy(),
        id_b in identity_strategy(),
        keys_a in prop::collection::vec(any::<[u8; 32]>(), 1..=4),
        keys_b in prop::collection::vec(any::<[u8; 32]>(), 1..=4),
    ) {
        prop_assume!(id_a != id_b);
        let mut reg = BindingRegistry::new();
        let mut added_a = 0usize;
        for k in &keys_a {
            if reg.identity_for(k).is_none() {
                reg.bind(&id_a, *k).unwrap();
                added_a += 1;
            }
        }
        let mut kept_b = Vec::new();
        for k in &keys_b {
            if reg.identity_for(k).is_none() {
                reg.bind(&id_b, *k).unwrap();
                kept_b.push(*k);
            }
        }

        let removed = reg.retire_identity(&id_a);
        prop_assert_eq!(removed, added_a);
        prop_assert_eq!(reg.retire_identity(&id_a), 0);
        for k in &keys_a {
            prop_assert!(!reg.is_bound(&id_a, k));
        }
        for k in &kept_b {
            prop_assert!(reg.is_bound(&id_b, k));
            prop_assert_eq!(reg.identity_for(k), Some(id_b.as_str()));
        }
        prop_assert_eq!(reg.bindings().len(), kept_b.len());
    }

    #[test]
    fn verify_bound_signature_enforces_identity_before_crypto_and_detects_tampering(
        id_a in identity_strategy(),
        id_b in identity_strategy(),
        seed in seed_strategy(),
        msg in prop::collection::vec(any::<u8>(), 1..=128),
        flip_idx in 0usize..64,
        flip_bit in 0u8..8,
    ) {
        prop_assume!(id_a != id_b);
        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let sig = sk.sign(&msg).to_bytes();

        // Presence check succeeds independently of any registry.
        prop_assert_eq!(verify_signature_presence(&vk, &msg, &sig), Ok(()));

        // Unbound key fails with UnboundKey even though signature is valid.
        let mut reg = BindingRegistry::new();
        prop_assert_eq!(
            verify_bound_signature(&reg, &id_a, &vk, &msg, &sig),
            Err(BindingError::UnboundKey {
                key_fingerprint: key_fingerprint(&vk),
            })
        );

        // Bind to id_a; claiming id_b fails with IdentityMismatch even for valid sig.
        reg.bind(&id_a, vk).unwrap();
        prop_assert_eq!(
            verify_bound_signature(&reg, &id_b, &vk, &msg, &sig),
            Err(BindingError::IdentityMismatch {
                claimed: id_b,
                bound_to: id_a.clone(),
                key_fingerprint: key_fingerprint(&vk),
            })
        );

        // Matching identity + valid signature succeeds with exact attribution.
        let verified = verify_bound_signature(&reg, &id_a, &vk, &msg, &sig).unwrap();
        prop_assert_eq!(verified.identity, id_a.clone());
        prop_assert_eq!(verified.key_fingerprint, key_fingerprint(&vk));

        // Flipping any bit in the signature yields BadSignature.
        let mut bad_sig = sig;
        bad_sig[flip_idx] ^= 1u8 << flip_bit;
        prop_assert_eq!(
            verify_bound_signature(&reg, &id_a, &vk, &msg, &bad_sig),
            Err(BindingError::BadSignature)
        );

        // Flipping a bit in the preimage yields BadSignature.
        let mut bad_msg = msg;
        bad_msg[0] ^= 0x01;
        prop_assert_eq!(
            verify_bound_signature(&reg, &id_a, &vk, &bad_msg, &sig),
            Err(BindingError::BadSignature)
        );
    }

    #[test]
    fn legacy_preimage_v1_is_deterministic_and_omits_empty_after(
        author in "[0-9a-f]{64}",
        seq in 1u64..100_000,
        prev in "[0-9a-f]{0,64}",
        kind in "[a-z_]{1,16}",
        text in "[a-zA-Z0-9 _-]{0,32}",
        after in prop::collection::vec("[0-9a-f]{8}", 0..=4),
    ) {
        let body_val = serde_json::json!({ "text": text });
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

        let parsed: serde_json::Value = serde_json::from_slice(&bytes1).unwrap();
        let obj = parsed.as_object().unwrap();
        prop_assert_eq!(obj.get("author").and_then(|v| v.as_str()), Some(author.as_str()));
        prop_assert_eq!(obj.get("seq").and_then(|v| v.as_u64()), Some(seq));
        prop_assert_eq!(obj.get("prev").and_then(|v| v.as_str()), Some(prev.as_str()));
        prop_assert_eq!(obj.get("kind").and_then(|v| v.as_str()), Some(kind.as_str()));
        prop_assert_eq!(obj.get("body"), Some(&body_val));
        if after.is_empty() {
            prop_assert!(!obj.contains_key("after"));
        } else {
            let expected: Vec<serde_json::Value> = after
                .iter()
                .map(|s| serde_json::Value::String(s.clone()))
                .collect();
            prop_assert_eq!(obj.get("after"), Some(&serde_json::Value::Array(expected)));
        }
    }
}
