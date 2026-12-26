//! Property-based integration tests for [`id_sync::federation::slices::b05_signer_binding`] (#10208).
//!
//! Run 93 audit (`seed b64e210e02eb195c`, `base_sha 3d776b3339b595df4bb447947f01c8af79a1463b`).
//! Verifies `key_fingerprint` format/injectivity, `BindingRegistry` key-exclusivity and
//! multi-key rotation/retirement accounting, identity-before-crypto precedence in
//! `verify_bound_signature`, and `legacy_preimage_v1` byte determinism and `after` omission.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, LegacyBodyV1, VerifiedIdentity, key_fingerprint,
    legacy_preimage_v1, verify_bound_signature, verify_signature_presence,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_key_fingerprint_is_64_lowercase_hex_and_injective(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
    ) {
        let fp1 = key_fingerprint(&k1);
        let fp2 = key_fingerprint(&k2);
        prop_assert_eq!(fp1.len(), 64);
        prop_assert!(fp1.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        prop_assert_eq!(k1 == k2, fp1 == fp2);
    }

    #[test]
    fn prop_registry_enforces_key_exclusivity_idempotence_and_retirement(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        k3 in any::<[u8; 32]>(),
    ) {
        prop_assume!(k1 != k2 && k2 != k3 && k1 != k3);

        let mut reg = BindingRegistry::new();
        prop_assert!(reg.is_empty());

        // Multi-key rotation: one identity can hold multiple keys, and re-binding is idempotent.
        prop_assert!(reg.bind("alice", k1).is_ok());
        prop_assert!(reg.bind("alice", k1).is_ok());
        prop_assert!(reg.bind("alice", k2).is_ok());
        prop_assert_eq!(reg.len(), 2);
        prop_assert_eq!(reg.key_count_for("alice"), 2);
        prop_assert_eq!(reg.distinct_identity_count(), 1);
        prop_assert!(reg.is_bound("alice", &k1));
        prop_assert!(reg.is_bound("alice", &k2));

        // Key exclusivity: binding alice's key to bob must fail with IdentityMismatch without mutating.
        let conflict = reg.bind("bob", k1);
        prop_assert_eq!(
            conflict,
            Err(BindingError::IdentityMismatch {
                claimed: "bob".to_owned(),
                bound_to: "alice".to_owned(),
                key_fingerprint: key_fingerprint(&k1),
            })
        );
        prop_assert_eq!(reg.identity_for(&k1), Some("alice"));
        prop_assert_eq!(reg.len(), 2);

        // Bind bob's own key, then retire alice and verify bob remains intact.
        prop_assert!(reg.bind("bob", k3).is_ok());
        prop_assert_eq!(reg.distinct_identity_count(), 2);
        prop_assert_eq!(reg.retire_identity("alice"), 2);
        prop_assert_eq!(reg.retire_identity("alice"), 0);
        prop_assert!(!reg.has_identity("alice"));
        prop_assert_eq!(reg.identity_for(&k1), None);
        prop_assert_eq!(reg.identity_for(&k2), None);
        prop_assert_eq!(reg.len(), 1);
        prop_assert!(reg.is_bound("bob", &k3));
    }

    #[test]
    fn prop_verify_bound_signature_resolves_identity_before_crypto(
        secret_a in any::<[u8; 32]>(),
        secret_b in any::<[u8; 32]>(),
        preimage in prop::collection::vec(any::<u8>(), 0..96),
        bad_sig in any::<[u8; 64]>(),
    ) {
        prop_assume!(secret_a != secret_b);
        let key_a = SigningKey::from_bytes(&secret_a);
        let key_b = SigningKey::from_bytes(&secret_b);
        let vk_a = key_a.verifying_key().to_bytes();
        let vk_b = key_b.verifying_key().to_bytes();
        let valid_sig_a = key_a.sign(&preimage).to_bytes();
        let valid_sig_b = key_b.sign(&preimage).to_bytes();

        // Presence check succeeds for valid_sig_b even though key_b is unbound.
        prop_assert!(verify_signature_presence(&vk_b, &preimage, &valid_sig_b).is_ok());

        let mut reg = BindingRegistry::new();
        reg.bind("alice", vk_a).unwrap();

        // Unbound key fails with UnboundKey (identity failure) even with a valid signature.
        let unbound = verify_bound_signature(&reg, "bob", &vk_b, &preimage, &valid_sig_b);
        prop_assert_eq!(
            unbound,
            Err(BindingError::UnboundKey {
                key_fingerprint: key_fingerprint(&vk_b),
            })
        );
        prop_assert!(unbound.unwrap_err().is_identity_failure());

        // Bound key claiming wrong identity fails with IdentityMismatch even with bogus signature bytes.
        let mismatch = verify_bound_signature(&reg, "bob", &vk_a, &preimage, &bad_sig);
        prop_assert_eq!(
            mismatch,
            Err(BindingError::IdentityMismatch {
                claimed: "bob".to_owned(),
                bound_to: "alice".to_owned(),
                key_fingerprint: key_fingerprint(&vk_a),
            })
        );
        prop_assert!(mismatch.unwrap_err().is_identity_failure());

        // Bound key claiming correct identity verifies valid signature.
        let verified = verify_bound_signature(&reg, "alice", &vk_a, &preimage, &valid_sig_a);
        prop_assert_eq!(
            verified,
            Ok(VerifiedIdentity {
                identity: "alice".to_owned(),
                key_fingerprint: key_fingerprint(&vk_a),
            })
        );

        // Corrupting the signature on a bound key yields BadSignature (non-identity failure).
        let mut flipped = valid_sig_a;
        flipped[0] ^= 0x01;
        let bad = verify_bound_signature(&reg, "alice", &vk_a, &preimage, &flipped);
        prop_assert_eq!(bad, Err(BindingError::BadSignature));
        prop_assert!(!bad.unwrap_err().is_identity_failure());
    }

    #[test]
    fn prop_legacy_preimage_v1_is_deterministic_and_omits_empty_after(
        author in "[0-9a-f]{8,16}",
        seq in any::<u64>(),
        prev in "[0-9a-f]{0,16}",
        kind in "[a-z_]{1,16}",
        text in "[a-zA-Z0-9 _-]{0,32}",
        after in prop::collection::vec("[0-9a-f]{8}", 0..4),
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
        prop_assert_eq!(obj.get("author").and_then(serde_json::Value::as_str), Some(author.as_str()));
        prop_assert_eq!(obj.get("seq").and_then(serde_json::Value::as_u64), Some(seq));
        prop_assert_eq!(obj.get("kind").and_then(serde_json::Value::as_str), Some(kind.as_str()));
        prop_assert_eq!(obj.contains_key("after"), !after.is_empty());
    }
}
