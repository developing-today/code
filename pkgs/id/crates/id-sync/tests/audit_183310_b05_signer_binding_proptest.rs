//! Property-based tests for `id_sync::federation::slices::b05_signer_binding` (Refs #10208).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, LegacyBodyV1, key_fingerprint, legacy_preimage_v1,
    verify_bound_signature, verify_signature_presence,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn key_fingerprint_is_64_lowercase_hex_chars_and_injective(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
    ) {
        let fp1 = key_fingerprint(&k1);
        prop_assert_eq!(fp1.len(), 64);
        prop_assert!(fp1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        if k1 != k2 {
            prop_assert_ne!(fp1, key_fingerprint(&k2));
        }
    }

    #[test]
    fn registry_bind_is_idempotent_rejects_cross_identity_and_retires_cleanly(
        id_a in "[a-z]{3,10}",
        id_b in "[a-z]{3,10}",
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
    ) {
        prop_assume!(id_a != id_b && k1 != k2);
        let mut reg = BindingRegistry::new();
        prop_assert!(reg.is_empty());

        prop_assert_eq!(reg.bind(&id_a, k1), Ok(()));
        prop_assert_eq!(reg.bind(&id_a, k1), Ok(()));
        prop_assert_eq!(reg.len(), 1);
        prop_assert!(reg.is_bound(&id_a, &k1));
        prop_assert_eq!(reg.identity_for(&k1), Some(id_a.as_str()));

        let conflict = reg.bind(&id_b, k1).unwrap_err();
        prop_assert!(matches!(
            conflict,
            BindingError::IdentityMismatch { ref claimed, ref bound_to, .. }
                if claimed == &id_b && bound_to == &id_a
        ), "expected IdentityMismatch binding conflict");
        prop_assert!(conflict.is_identity_failure());

        prop_assert_eq!(reg.bind(&id_a, k2), Ok(()));
        prop_assert_eq!(reg.key_count_for(&id_a), 2);
        prop_assert_eq!(reg.distinct_identity_count(), 1);

        prop_assert_eq!(reg.retire_identity(&id_a), 2);
        prop_assert!(reg.is_empty());
        prop_assert!(!reg.has_identity(&id_a));
    }

    #[test]
    fn verify_bound_signature_enforces_binding_before_crypto(
        key_seed in any::<[u8; 32]>(),
        id_alice in "[a-z]{3,10}",
        id_bob in "[a-z]{3,10}",
        preimage in proptest::collection::vec(any::<u8>(), 0..64),
        flip_idx in 0usize..64,
    ) {
        prop_assume!(id_alice != id_bob);
        let signing = SigningKey::from_bytes(&key_seed);
        let vk = signing.verifying_key().to_bytes();
        let sig = signing.sign(&preimage).to_bytes();

        // Valid signature alone passes presence check.
        prop_assert_eq!(verify_signature_presence(&vk, &preimage, &sig), Ok(()));

        // Empty registry rejects with UnboundKey (identity failure).
        let mut reg = BindingRegistry::new();
        let unbound = verify_bound_signature(&reg, &id_alice, &vk, &preimage, &sig).unwrap_err();
        prop_assert!(matches!(unbound, BindingError::UnboundKey { .. }), "expected UnboundKey");
        prop_assert!(unbound.is_identity_failure());

        // Bind to alice: claiming bob fails with IdentityMismatch even with valid signature.
        reg.bind(&id_alice, vk).unwrap();
        let mismatch = verify_bound_signature(&reg, &id_bob, &vk, &preimage, &sig).unwrap_err();
        prop_assert!(matches!(mismatch, BindingError::IdentityMismatch { .. }), "expected IdentityMismatch");
        prop_assert!(mismatch.is_identity_failure());

        // Claiming alice succeeds and returns fingerprint.
        let verified = verify_bound_signature(&reg, &id_alice, &vk, &preimage, &sig).unwrap();
        prop_assert_eq!(&verified.identity, &id_alice);
        prop_assert_eq!(verified.key_fingerprint, key_fingerprint(&vk));

        // Mutated signature fails with BadSignature (non-identity failure).
        let mut bad_sig = sig;
        bad_sig[flip_idx] ^= 0xFF;
        let bad = verify_bound_signature(&reg, &verified.identity, &vk, &preimage, &bad_sig)
            .unwrap_err();
        prop_assert_eq!(&bad, &BindingError::BadSignature);
        prop_assert!(!bad.is_identity_failure());
    }

    #[test]
    fn legacy_preimage_v1_is_deterministic_and_omits_empty_after_field(
        author in "[a-f0-9]{8,16}",
        seq in 1u64..=10_000,
        prev in "[a-f0-9]{0,16}",
        kind in r"[a-z]{2,8}\.[a-z]{2,8}",
        msg in "[a-zA-Z0-9 _-]{0,32}",
        after_item in "[a-f0-9]{4,12}",
    ) {
        let body = serde_json::json!({ "msg": msg });
        let v1_empty = LegacyBodyV1 {
            author: &author,
            seq,
            prev: &prev,
            kind: &kind,
            body: &body,
            after: &[],
        };
        let bytes_a = legacy_preimage_v1(&v1_empty).unwrap();
        let bytes_b = legacy_preimage_v1(&v1_empty).unwrap();
        prop_assert_eq!(&bytes_a, &bytes_b);
        let parsed_empty: serde_json::Value = serde_json::from_slice(&bytes_a).unwrap();
        prop_assert!(parsed_empty.get("after").is_none());

        let after_vec = vec![after_item];
        let v1_with_after = LegacyBodyV1 {
            author: &author,
            seq,
            prev: &prev,
            kind: &kind,
            body: &body,
            after: &after_vec,
        };
        let bytes_after = legacy_preimage_v1(&v1_with_after).unwrap();
        let parsed_after: serde_json::Value = serde_json::from_slice(&bytes_after).unwrap();
        prop_assert!(parsed_after.get("after").is_some());
    }
}
