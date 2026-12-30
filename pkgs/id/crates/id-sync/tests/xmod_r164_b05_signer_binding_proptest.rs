//! Property-based tests for `id_sync::federation::slices::b05_signer_binding` (Refs #10208).
//!
//! Covers key fingerprinting, `BindingRegistry` invariants (idempotent re-bind,
//! cross-identity conflict refusal, multi-key rotation, and retirement isolation),
//! strict binding-before-crypto precedence in `verify_bound_signature`, signature
//! tamper rejection, `BindingError` metadata, and `legacy_preimage_v1` wire stability.

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, ED25519_PUBLIC_KEY_LEN, ED25519_SIGNATURE_LEN, LegacyBodyV1,
    VerifiedIdentity, key_fingerprint, legacy_preimage_v1, verify_bound_signature,
    verify_signature_presence,
};
use proptest::prelude::*;
use serde_json::json;

fn arb_identity() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,15}"
}

fn arb_key_bytes() -> impl Strategy<Value = [u8; ED25519_PUBLIC_KEY_LEN]> {
    any::<[u8; ED25519_PUBLIC_KEY_LEN]>()
}

proptest! {
    #[test]
    fn prop_key_fingerprint_format_and_injectivity(
        k1 in arb_key_bytes(),
        k2 in arb_key_bytes(),
    ) {
        let fp1 = key_fingerprint(&k1);
        let fp2 = key_fingerprint(&k2);

        prop_assert_eq!(fp1.len(), ED25519_PUBLIC_KEY_LEN * 2);
        prop_assert!(fp1.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        prop_assert_eq!(&fp1, &key_fingerprint(&k1));
        prop_assert_eq!(k1 == k2, fp1 == fp2);
    }

    #[test]
    fn prop_bind_idempotent_and_counts_consistent(
        identity in arb_identity(),
        key in arb_key_bytes(),
    ) {
        let mut reg = BindingRegistry::new();
        prop_assert!(reg.is_empty());
        prop_assert_eq!(reg.len(), 0);
        prop_assert_eq!(reg.distinct_identity_count(), 0);
        prop_assert!(!reg.has_identity(&identity));
        prop_assert_eq!(reg.identity_for(&key), None);
        prop_assert!(!reg.is_bound(&identity, &key));

        prop_assert_eq!(reg.bind(&identity, key), Ok(()));
        prop_assert!(!reg.is_empty());
        prop_assert_eq!(reg.len(), 1);
        prop_assert_eq!(reg.key_count_for(&identity), 1);
        prop_assert_eq!(reg.distinct_identity_count(), 1);
        prop_assert!(reg.has_identity(&identity));
        prop_assert_eq!(reg.identity_for(&key), Some(identity.as_str()));
        prop_assert!(reg.is_bound(&identity, &key));

        // Re-binding the exact same pair is idempotent.
        prop_assert_eq!(reg.bind(&identity, key), Ok(()));
        prop_assert_eq!(reg.len(), 1);
        prop_assert_eq!(reg.key_count_for(&identity), 1);
        prop_assert_eq!(reg.distinct_identity_count(), 1);
        prop_assert_eq!(reg.bindings().len(), 1);
    }

    #[test]
    fn prop_bind_conflict_refuses_different_identity(
        id1 in arb_identity(),
        id2 in arb_identity(),
        key in arb_key_bytes(),
    ) {
        prop_assume!(id1 != id2);
        let mut reg = BindingRegistry::new();
        prop_assert_eq!(reg.bind(&id1, key), Ok(()));

        let err = reg.bind(&id2, key);
        prop_assert_eq!(
            err,
            Err(BindingError::IdentityMismatch {
                claimed: id2.clone(),
                bound_to: id1.clone(),
                key_fingerprint: key_fingerprint(&key),
            })
        );
        prop_assert_eq!(reg.len(), 1);
        prop_assert_eq!(reg.identity_for(&key), Some(id1.as_str()));
        prop_assert!(!reg.has_identity(&id2));
    }

    #[test]
    fn prop_multi_key_rotation_and_retire_isolation(
        id1 in arb_identity(),
        id2 in arb_identity(),
        k1 in arb_key_bytes(),
        k2 in arb_key_bytes(),
        k3 in arb_key_bytes(),
    ) {
        prop_assume!(id1 != id2);
        prop_assume!(k1 != k2 && k1 != k3 && k2 != k3);

        let mut reg = BindingRegistry::new();
        prop_assert_eq!(reg.bind(&id1, k1), Ok(()));
        prop_assert_eq!(reg.bind(&id1, k2), Ok(()));
        prop_assert_eq!(reg.bind(&id2, k3), Ok(()));

        prop_assert_eq!(reg.len(), 3);
        prop_assert_eq!(reg.key_count_for(&id1), 2);
        prop_assert_eq!(reg.key_count_for(&id2), 1);
        prop_assert_eq!(reg.distinct_identity_count(), 2);

        let removed = reg.retire_identity(&id1);
        prop_assert_eq!(removed, 2);
        prop_assert_eq!(reg.retire_identity(&id1), 0);
        prop_assert!(!reg.has_identity(&id1));
        prop_assert_eq!(reg.key_count_for(&id1), 0);
        prop_assert_eq!(reg.identity_for(&k1), None);
        prop_assert_eq!(reg.identity_for(&k2), None);

        prop_assert!(reg.has_identity(&id2));
        prop_assert!(reg.is_bound(&id2, &k3));
        prop_assert_eq!(reg.len(), 1);
        prop_assert_eq!(reg.distinct_identity_count(), 1);
    }

    #[test]
    fn prop_verify_bound_signature_roundtrip(
        seed in any::<[u8; 32]>(),
        identity in arb_identity(),
        preimage in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let sig = sk.sign(&preimage).to_bytes();

        prop_assert_eq!(verify_signature_presence(&vk, &preimage, &sig), Ok(()));

        let mut reg = BindingRegistry::new();
        prop_assert_eq!(reg.bind(&identity, vk), Ok(()));

        let verified = verify_bound_signature(&reg, &identity, &vk, &preimage, &sig);
        prop_assert_eq!(
            verified,
            Ok(VerifiedIdentity {
                identity,
                key_fingerprint: key_fingerprint(&vk),
            })
        );
    }

    #[test]
    fn prop_unbound_key_rejected_even_with_valid_signature(
        seed in any::<[u8; 32]>(),
        identity in arb_identity(),
        preimage in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let sig = sk.sign(&preimage).to_bytes();

        prop_assert_eq!(verify_signature_presence(&vk, &preimage, &sig), Ok(()));

        let reg = BindingRegistry::new();
        let err = verify_bound_signature(&reg, &identity, &vk, &preimage, &sig);
        match err {
            Err(BindingError::UnboundKey { key_fingerprint: fp }) => {
                prop_assert_eq!(fp, key_fingerprint(&vk));
            }
            other => {
                prop_assert!(false, "expected UnboundKey, got {other:?}");
            }
        }
    }

    #[test]
    fn prop_identity_mismatch_precedes_signature_verification(
        seed in any::<[u8; 32]>(),
        bound_id in arb_identity(),
        claimed_id in arb_identity(),
        preimage in prop::collection::vec(any::<u8>(), 0..128),
        corrupt_sig in any::<[u8; ED25519_SIGNATURE_LEN]>(),
    ) {
        prop_assume!(bound_id != claimed_id);

        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let valid_sig = sk.sign(&preimage).to_bytes();

        let mut reg = BindingRegistry::new();
        prop_assert_eq!(reg.bind(&bound_id, vk), Ok(()));

        let expected = Err(BindingError::IdentityMismatch {
            claimed: claimed_id.clone(),
            bound_to: bound_id.clone(),
            key_fingerprint: key_fingerprint(&vk),
        });
        prop_assert_eq!(
            verify_bound_signature(&reg, &claimed_id, &vk, &preimage, &valid_sig),
            expected.clone()
        );
        prop_assert_eq!(
            verify_bound_signature(&reg, &claimed_id, &vk, &preimage, &corrupt_sig),
            expected
        );
    }

    #[test]
    fn prop_bound_key_rejects_tampered_signature_or_preimage(
        seed in any::<[u8; 32]>(),
        identity in arb_identity(),
        preimage in prop::collection::vec(any::<u8>(), 1..128),
        sig_byte_idx in 0usize..ED25519_SIGNATURE_LEN,
        sig_bit in 0u8..8u8,
        msg_bit in 0u8..8u8,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let sig = sk.sign(&preimage).to_bytes();

        let mut reg = BindingRegistry::new();
        prop_assert_eq!(reg.bind(&identity, vk), Ok(()));

        let mut bad_sig = sig;
        bad_sig[sig_byte_idx] ^= 1u8 << sig_bit;
        prop_assert_eq!(
            verify_bound_signature(&reg, &identity, &vk, &preimage, &bad_sig),
            Err(BindingError::BadSignature)
        );

        let mut bad_preimage = preimage;
        bad_preimage[0] ^= 1u8 << msg_bit;
        prop_assert_eq!(
            verify_bound_signature(&reg, &identity, &vk, &bad_preimage, &sig),
            Err(BindingError::BadSignature)
        );
    }

    #[test]
    fn prop_binding_error_labels_display_and_classification(
        claimed in arb_identity(),
        bound_to in arb_identity(),
        key in arb_key_bytes(),
    ) {
        let fp = key_fingerprint(&key);
        let unknown = BindingError::UnknownIdentity(claimed.clone());
        let unbound = BindingError::UnboundKey {
            key_fingerprint: fp.clone(),
        };
        let mismatch = BindingError::IdentityMismatch {
            claimed: claimed.clone(),
            bound_to: bound_to.clone(),
            key_fingerprint: fp.clone(),
        };
        let bad_sig = BindingError::BadSignature;

        prop_assert_eq!(unknown.label(), "unknown_identity");
        prop_assert!(unknown.is_identity_failure());
        let unknown_msg = format!("{unknown}");
        prop_assert!(unknown_msg.contains(&claimed));

        prop_assert_eq!(unbound.label(), "unbound_key");
        prop_assert!(unbound.is_identity_failure());
        let unbound_msg = format!("{unbound}");
        prop_assert!(unbound_msg.contains(&fp));

        prop_assert_eq!(mismatch.label(), "identity_mismatch");
        prop_assert!(mismatch.is_identity_failure());
        let mismatch_msg = format!("{mismatch}");
        prop_assert!(mismatch_msg.contains(&claimed));
        prop_assert!(mismatch_msg.contains(&bound_to));
        prop_assert!(mismatch_msg.contains(&fp));

        prop_assert_eq!(bad_sig.label(), "bad_signature");
        prop_assert!(!bad_sig.is_identity_failure());
        let bad_sig_msg = format!("{bad_sig}");
        prop_assert!(!bad_sig_msg.is_empty());
    }

    #[test]
    fn prop_legacy_preimage_v1_stability_and_after_omission(
        author in "[0-9a-f]{8,16}",
        seq in 1u64..10_000u64,
        prev in "[0-9a-f]{0,16}",
        kind in "[a-z_]{1,12}",
        val in any::<i64>(),
        after in prop::collection::vec("[0-9a-f]{4,12}", 0..4),
    ) {
        let body_val = json!({ "n": val });
        let input = LegacyBodyV1 {
            author: &author,
            seq,
            prev: &prev,
            kind: &kind,
            body: &body_val,
            after: &after,
        };

        let bytes_a = legacy_preimage_v1(&input);
        let bytes_b = legacy_preimage_v1(&input);
        let (Ok(bytes_a), Ok(bytes_b)) = (bytes_a, bytes_b) else {
            prop_assert!(false, "legacy_preimage_v1 failed to serialize");
            return Ok(());
        };
        prop_assert_eq!(&bytes_a, &bytes_b);

        let Ok(text) = String::from_utf8(bytes_a) else {
            prop_assert!(false, "legacy_preimage_v1 output was not valid UTF-8");
            return Ok(());
        };
        // Field order is fixed by the legacy SignedBody wire format.
        let pos_author = text.find("\"author\"");
        let pos_seq = text.find("\"seq\"");
        let pos_prev = text.find("\"prev\"");
        let pos_kind = text.find("\"kind\"");
        let pos_body = text.find("\"body\"");
        prop_assert!(pos_author < pos_seq);
        prop_assert!(pos_seq < pos_prev);
        prop_assert!(pos_prev < pos_kind);
        prop_assert!(pos_kind < pos_body);

        let pos_after = text.find("\"after\"");
        if after.is_empty() {
            prop_assert_eq!(pos_after, None);
        } else {
            prop_assert!(pos_body < pos_after);
        }
    }
}
