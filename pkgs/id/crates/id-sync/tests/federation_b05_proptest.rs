//! Property-based tests for federation slice B05 (`b05_signer_binding`).
//!
//! Covers key fingerprinting, registry binding invariants, retirement counts,
//! binding-before-crypto verification precedence, and legacy v1 preimage encoding.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b05_signer_binding.rs"]
mod b05_signer_binding;

use b05_signer_binding::{
    BindingError, BindingRegistry, ED25519_PUBLIC_KEY_LEN, ED25519_SIGNATURE_LEN, LegacyBodyV1,
    SignerBinding, VerifiedIdentity, key_fingerprint, legacy_preimage_v1, verify_bound_signature,
    verify_signature_presence,
};
use ed25519_dalek::{Signer, SigningKey};
use proptest::prelude::*;

fn identity_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,15}".prop_map(|s| s)
}

proptest! {
    #[test]
    fn key_fingerprint_is_lowercase_hex_and_injective(
        a in any::<[u8; ED25519_PUBLIC_KEY_LEN]>(),
        b in any::<[u8; ED25519_PUBLIC_KEY_LEN]>(),
    ) {
        let fa = key_fingerprint(&a);
        let fb = key_fingerprint(&b);
        prop_assert_eq!(fa.len(), ED25519_PUBLIC_KEY_LEN * 2);
        prop_assert!(fa.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)));
        prop_assert_eq!(fa == fb, a == b);
    }

    #[test]
    fn registry_bind_idempotence_conflict_and_retirement(
        id_a in identity_strategy(),
        id_b in identity_strategy(),
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
    ) {
        prop_assume!(id_a != id_b);
        let key_a = SigningKey::from_bytes(&seed_a).verifying_key().to_bytes();
        let key_b = SigningKey::from_bytes(&seed_b).verifying_key().to_bytes();
        prop_assume!(key_a != key_b);

        let mut reg = BindingRegistry::new();
        prop_assert!(reg.bind(&id_a, key_a).is_ok());
        // Re-binding the same (identity, key) pair is idempotent.
        prop_assert!(reg.bind(&id_a, key_a).is_ok());
        prop_assert_eq!(reg.bindings().len(), 1);
        prop_assert_eq!(
            &reg.bindings()[0],
            &SignerBinding {
                identity: id_a.clone(),
                verifying_key: key_a,
            }
        );
        prop_assert!(reg.is_bound(&id_a, &key_a));
        prop_assert_eq!(reg.identity_for(&key_a), Some(id_a.as_str()));

        // Re-binding key_a to a different identity must fail without mutating state.
        let conflict = reg.bind(&id_b, key_a);
        prop_assert_eq!(
            conflict,
            Err(BindingError::IdentityMismatch {
                claimed: id_b.clone(),
                bound_to: id_a.clone(),
                key_fingerprint: key_fingerprint(&key_a),
            })
        );
        prop_assert_eq!(reg.identity_for(&key_a), Some(id_a.as_str()));

        // A single identity may hold multiple keys (rotation overlap).
        prop_assert!(reg.bind(&id_a, key_b).is_ok());
        prop_assert_eq!(reg.bindings().len(), 2);

        // Retiring removes all keys for that identity and returns exact count.
        prop_assert_eq!(reg.retire_identity(&id_a), 2);
        prop_assert_eq!(reg.retire_identity(&id_a), 0);
        prop_assert!(reg.bindings().is_empty());
    }

    #[test]
    fn verify_bound_signature_enforces_binding_before_crypto(
        id_a in identity_strategy(),
        id_b in identity_strategy(),
        seed in any::<[u8; 32]>(),
        preimage in prop::collection::vec(any::<u8>(), 0..128),
        flip_idx in 0usize..ED25519_SIGNATURE_LEN,
    ) {
        prop_assume!(id_a != id_b);
        let signing_key = SigningKey::from_bytes(&seed);
        let verifying_key = signing_key.verifying_key().to_bytes();
        let sig = signing_key.sign(&preimage).to_bytes();

        // Presence check succeeds on the raw key.
        prop_assert!(verify_signature_presence(&verifying_key, &preimage, &sig).is_ok());

        // Empty registry rejects even a valid signature as UnboundKey.
        let mut reg = BindingRegistry::new();
        prop_assert_eq!(
            verify_bound_signature(&reg, &id_a, &verifying_key, &preimage, &sig),
            Err(BindingError::UnboundKey {
                key_fingerprint: key_fingerprint(&verifying_key),
            })
        );

        // Bind to id_a: claiming id_a succeeds; claiming id_b returns IdentityMismatch.
        reg.bind(&id_a, verifying_key).unwrap();
        prop_assert_eq!(
            verify_bound_signature(&reg, &id_a, &verifying_key, &preimage, &sig),
            Ok(VerifiedIdentity {
                identity: id_a.clone(),
                key_fingerprint: key_fingerprint(&verifying_key),
            })
        );
        prop_assert_eq!(
            verify_bound_signature(&reg, &id_b, &verifying_key, &preimage, &sig),
            Err(BindingError::IdentityMismatch {
                claimed: id_b,
                bound_to: id_a.clone(),
                key_fingerprint: key_fingerprint(&verifying_key),
            })
        );

        // Corrupting any byte of the signature fails with BadSignature.
        let mut bad_sig = sig;
        bad_sig[flip_idx] ^= 0x01;
        prop_assert_eq!(
            verify_bound_signature(&reg, &id_a, &verifying_key, &preimage, &bad_sig),
            Err(BindingError::BadSignature)
        );
    }

    #[test]
    fn legacy_preimage_v1_omits_empty_after_and_roundtrips_json(
        author in "[0-9a-f]{8,16}",
        seq in 1u64..10_000,
        prev in "[0-9a-f]{0,16}",
        kind in "[a-z]{1,12}",
        after in prop::collection::vec("[0-9a-f]{4,8}", 0..4),
    ) {
        let body_val = serde_json::json!({ "seq": seq });
        let legacy = LegacyBodyV1 {
            author: &author,
            seq,
            prev: &prev,
            kind: &kind,
            body: &body_val,
            after: &after,
        };
        let debug_repr = format!("{legacy:?}");
        prop_assert!(debug_repr.contains("LegacyBodyV1"));

        let bytes = legacy_preimage_v1(&legacy).unwrap();
        let parsed: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let obj = parsed.as_object().unwrap();
        prop_assert_eq!(obj.get("author").and_then(serde_json::Value::as_str), Some(author.as_str()));
        prop_assert_eq!(obj.get("seq").and_then(serde_json::Value::as_u64), Some(seq));
        prop_assert_eq!(obj.contains_key("after"), !after.is_empty());
    }
}
