#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_sync::federation::slices::b05_signer_binding`.
//!
//! Covers key-fingerprint hex formatting, `BindingRegistry` idempotence and
//! single-owner key exclusivity, multi-key rotation and retirement accounting,
//! identity-first `verify_bound_signature` precedence (`UnboundKey` and
//! `IdentityMismatch` before crypto), `BadSignature` detection, and
//! deterministic `legacy_preimage_v1` serialization.
//!
//! Refs #4406, #20785.

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, ED25519_SIGNATURE_LEN, LegacyBodyV1, key_fingerprint,
    legacy_preimage_v1, verify_bound_signature, verify_signature_presence,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_key_fingerprint_is_64_lowercase_hex_chars_and_injective(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
    ) {
        let fp1 = key_fingerprint(&k1);
        let fp2 = key_fingerprint(&k2);
        prop_assert_eq!(fp1.len(), 64);
        prop_assert!(fp1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(fp1 == fp2, k1 == k2);
    }

    #[test]
    fn prop_binding_registry_exclusivity_idempotence_and_retirement(
        id_a in "[a-z0-9_-]{1,12}",
        id_b in "[a-z0-9_-]{1,12}",
        key_1 in any::<[u8; 32]>(),
        key_2 in any::<[u8; 32]>(),
    ) {
        prop_assume!(id_a != id_b);
        prop_assume!(key_1 != key_2);

        let mut reg = BindingRegistry::new();
        prop_assert!(reg.is_empty());
        prop_assert_eq!(reg.len(), 0);
        prop_assert_eq!(reg.distinct_identity_count(), 0);

        // Bind key_1 -> id_a; re-binding same pair is idempotent.
        prop_assert!(reg.bind(&id_a, key_1).is_ok());
        prop_assert!(reg.bind(&id_a, key_1).is_ok());
        prop_assert_eq!(reg.len(), 1);
        prop_assert_eq!(reg.key_count_for(&id_a), 1);
        prop_assert!(reg.has_identity(&id_a));
        prop_assert!(reg.is_bound(&id_a, &key_1));
        prop_assert_eq!(reg.identity_for(&key_1), Some(id_a.as_str()));

        // Binding key_1 -> id_b is refused as IdentityMismatch.
        let err = reg.bind(&id_b, key_1).unwrap_err();
        prop_assert_eq!(
            &err,
            &BindingError::IdentityMismatch {
                claimed: id_b.clone(),
                bound_to: id_a.clone(),
                key_fingerprint: key_fingerprint(&key_1),
            }
        );
        prop_assert!(err.is_identity_failure());
        prop_assert_eq!(err.label(), "identity_mismatch");
        prop_assert_eq!(reg.len(), 1);

        // One identity may hold multiple keys (overlap during rotation).
        prop_assert!(reg.bind(&id_a, key_2).is_ok());
        prop_assert_eq!(reg.key_count_for(&id_a), 2);
        prop_assert_eq!(reg.distinct_identity_count(), 1);

        // Retiring id_a removes both keys and frees them.
        prop_assert_eq!(reg.retire_identity(&id_a), 2);
        prop_assert_eq!(reg.retire_identity(&id_a), 0);
        prop_assert!(reg.is_empty());
        prop_assert!(!reg.has_identity(&id_a));
        prop_assert_eq!(reg.identity_for(&key_1), None);
    }

    #[test]
    fn prop_verify_bound_signature_checks_identity_before_crypto(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        preimage in prop::collection::vec(any::<u8>(), 0..=128),
        flip_idx in 0usize..ED25519_SIGNATURE_LEN,
        flip_mask in 1u8..=255u8,
    ) {
        prop_assume!(seed_a != seed_b);
        let key_a = SigningKey::from_bytes(&seed_a);
        let pub_a = key_a.verifying_key().to_bytes();
        let sig_a = key_a.sign(&preimage).to_bytes();

        let key_b = SigningKey::from_bytes(&seed_b);
        let pub_b = key_b.verifying_key().to_bytes();
        let sig_b = key_b.sign(&preimage).to_bytes();

        // Presence check succeeds on any valid key/signature pair.
        prop_assert!(verify_signature_presence(&pub_a, &preimage, &sig_a).is_ok());

        // Empty registry fails closed with UnboundKey even for a valid signature.
        let mut reg = BindingRegistry::new();
        let unbound = verify_bound_signature(&reg, "alice", &pub_a, &preimage, &sig_a).unwrap_err();
        prop_assert_eq!(
            &unbound,
            &BindingError::UnboundKey {
                key_fingerprint: key_fingerprint(&pub_a),
            }
        );
        prop_assert!(unbound.is_identity_failure());
        prop_assert_eq!(unbound.label(), "unbound_key");

        // Bind pub_a -> alice and pub_b -> bob.
        reg.bind("alice", pub_a).unwrap();
        reg.bind("bob", pub_b).unwrap();

        // Valid bound verification succeeds.
        let verified = verify_bound_signature(&reg, "alice", &pub_a, &preimage, &sig_a).unwrap();
        prop_assert_eq!(verified.identity, "alice");
        prop_assert_eq!(verified.key_fingerprint, key_fingerprint(&pub_a));

        // Claiming alice with bob's key (even with invalid sig) fails as IdentityMismatch.
        let mut garbage_sig = sig_b;
        garbage_sig[flip_idx] ^= flip_mask;
        let mismatch = verify_bound_signature(&reg, "alice", &pub_b, &preimage, &garbage_sig).unwrap_err();
        prop_assert_eq!(
            mismatch,
            BindingError::IdentityMismatch {
                claimed: "alice".to_owned(),
                bound_to: "bob".to_owned(),
                key_fingerprint: key_fingerprint(&pub_b),
            }
        );

        // Bound key with tampered signature fails as BadSignature (!is_identity_failure).
        let mut bad_sig = sig_a;
        bad_sig[flip_idx] ^= flip_mask;
        let bad_err = verify_bound_signature(&reg, "alice", &pub_a, &preimage, &bad_sig).unwrap_err();
        prop_assert_eq!(&bad_err, &BindingError::BadSignature);
        prop_assert!(!bad_err.is_identity_failure());
        prop_assert_eq!(bad_err.label(), "bad_signature");
    }

    #[test]
    fn prop_legacy_preimage_v1_omits_empty_after_and_is_deterministic(
        author in "[a-f0-9]{8,16}",
        seq in any::<u64>(),
        prev in "[a-f0-9]{0,16}",
        kind in "[a-z_]{1,12}",
        after in prop::collection::vec("[a-f0-9]{4,8}", 0..=3),
    ) {
        let body_val = serde_json::json!({ "k": seq });
        let req = LegacyBodyV1 {
            author: &author,
            seq,
            prev: &prev,
            kind: &kind,
            body: &body_val,
            after: &after,
        };
        let bytes1 = legacy_preimage_v1(&req).unwrap();
        let bytes2 = legacy_preimage_v1(&req).unwrap();
        prop_assert_eq!(&bytes1, &bytes2);

        let text = String::from_utf8(bytes1).unwrap();
        if after.is_empty() {
            prop_assert!(!text.contains("\"after\""));
        } else {
            prop_assert!(text.contains("\"after\""));
        }
    }
}
