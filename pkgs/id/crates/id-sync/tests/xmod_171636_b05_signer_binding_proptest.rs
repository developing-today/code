//! Property-based invariant tests for `id_sync::federation::slices::b05_signer_binding`.
//!
//! Strictly additive suite exercising:
//! - `key_fingerprint` lowercase-hex format, length, and injectivity.
//! - `BindingRegistry` idempotent re-binding, cross-identity conflict refusal,
//!   multi-key rotation counts, insertion-order preservation, and `retire_identity`.
//! - `verify_bound_signature` fail-closed ordering (binding checks precede
//!   signature verification) vs. `verify_signature_presence`.
//! - Single-bit signature and preimage tamper rejection (`BindingError::BadSignature`).
//! - `BindingError` metric labels, `is_identity_failure`, and `Display` formatting.
//! - `legacy_preimage_v1` determinism, exact field ordering, and `after` omission.
//!
//! Refs #10208, #9114, #9110.

#![forbid(unsafe_code)]

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, ED25519_PUBLIC_KEY_LEN, ED25519_SIGNATURE_LEN, LegacyBodyV1,
    SignerBinding, VerifiedIdentity, key_fingerprint, legacy_preimage_v1, verify_bound_signature,
    verify_signature_presence,
};
use proptest::prelude::*;

fn signing_key_from_seed(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,15}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn key_fingerprint_is_64_char_lowercase_hex_and_injective(
        k1 in any::<[u8; ED25519_PUBLIC_KEY_LEN]>(),
        k2 in any::<[u8; ED25519_PUBLIC_KEY_LEN]>(),
    ) {
        let fp1 = key_fingerprint(&k1);
        let fp2 = key_fingerprint(&k2);

        prop_assert_eq!(fp1.len(), ED25519_PUBLIC_KEY_LEN * 2);
        prop_assert!(fp1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        let mut expected = String::with_capacity(64);
        for byte in k1 {
            const HEX: &[u8; 16] = b"0123456789abcdef";
            expected.push(HEX[(byte >> 4) as usize] as char);
            expected.push(HEX[(byte & 0x0f) as usize] as char);
        }
        prop_assert_eq!(&fp1, &expected);
        prop_assert_eq!(k1 == k2, fp1 == fp2);
    }

    #[test]
    fn registry_bind_idempotence_conflict_and_multi_key_rotation(
        id_a in arb_ident(),
        id_b in arb_ident(),
        k1 in any::<[u8; ED25519_PUBLIC_KEY_LEN]>(),
        k2 in any::<[u8; ED25519_PUBLIC_KEY_LEN]>(),
    ) {
        prop_assume!(id_a != id_b);
        prop_assume!(k1 != k2);

        let mut reg = BindingRegistry::new();
        prop_assert!(reg.is_empty());
        prop_assert_eq!(reg.len(), 0);
        prop_assert_eq!(reg.distinct_identity_count(), 0);
        prop_assert!(!reg.has_identity(&id_a));
        prop_assert_eq!(reg.identity_for(&k1), None);

        // Bind two keys to id_a (rotation overlap).
        prop_assert_eq!(reg.bind(&id_a, k1), Ok(()));
        prop_assert_eq!(reg.bind(&id_a, k2), Ok(()));
        prop_assert_eq!(reg.len(), 2);
        prop_assert!(!reg.is_empty());
        prop_assert_eq!(reg.key_count_for(&id_a), 2);
        prop_assert_eq!(reg.distinct_identity_count(), 1);
        prop_assert!(reg.has_identity(&id_a));
        prop_assert!(reg.is_bound(&id_a, &k1));
        prop_assert!(reg.is_bound(&id_a, &k2));
        prop_assert!(!reg.is_bound(&id_b, &k1));
        prop_assert_eq!(reg.identity_for(&k1), Some(id_a.as_str()));
        prop_assert_eq!(
            reg.bindings(),
            &[
                SignerBinding { identity: id_a.clone(), verifying_key: k1 },
                SignerBinding { identity: id_a.clone(), verifying_key: k2 },
            ]
        );

        // Re-binding the same (identity, key) pair is idempotent.
        prop_assert_eq!(reg.bind(&id_a, k1), Ok(()));
        prop_assert_eq!(reg.len(), 2);

        // Binding an already-bound key to a different identity fails without mutation.
        let before = reg.clone();
        prop_assert_eq!(
            reg.bind(&id_b, k1),
            Err(BindingError::IdentityMismatch {
                claimed: id_b.clone(),
                bound_to: id_a.clone(),
                key_fingerprint: key_fingerprint(&k1),
            })
        );
        prop_assert_eq!(&reg, &before);

        // Retiring id_a removes both keys and allows k1 to be re-bound to id_b.
        prop_assert_eq!(reg.retire_identity(&id_a), 2);
        prop_assert_eq!(reg.retire_identity(&id_a), 0);
        prop_assert!(reg.is_empty());
        prop_assert!(!reg.has_identity(&id_a));
        prop_assert_eq!(reg.bind(&id_b, k1), Ok(()));
        prop_assert_eq!(reg.identity_for(&k1), Some(id_b.as_str()));
        prop_assert_eq!(reg.distinct_identity_count(), 1);
    }

    #[test]
    fn verify_bound_signature_enforces_binding_before_crypto_and_rejects_impersonation(
        seed_a in any::<[u8; 32]>(),
        id_a in arb_ident(),
        id_b in arb_ident(),
        preimage in prop::collection::vec(any::<u8>(), 0..=128),
        corrupt_sig in any::<[u8; ED25519_SIGNATURE_LEN]>(),
    ) {
        prop_assume!(id_a != id_b);

        let sk = signing_key_from_seed(seed_a);
        let vk_bytes = sk.verifying_key().to_bytes();
        let sig_bytes = sk.sign(&preimage).to_bytes();
        let fp = key_fingerprint(&vk_bytes);

        // Cryptographic presence alone succeeds for a valid signature.
        prop_assert_eq!(verify_signature_presence(&vk_bytes, &preimage, &sig_bytes), Ok(()));

        // Empty registry fails closed with UnboundKey even for a valid signature.
        let mut reg = BindingRegistry::new();
        prop_assert_eq!(
            verify_bound_signature(&reg, &id_a, &vk_bytes, &preimage, &sig_bytes),
            Err(BindingError::UnboundKey { key_fingerprint: fp.clone() })
        );

        // Once bound to id_a, claiming id_b fails with IdentityMismatch for both
        // valid and arbitrary/corrupt signatures (binding checked before crypto).
        prop_assert_eq!(reg.bind(&id_a, vk_bytes), Ok(()));
        let expected_mismatch = Err(BindingError::IdentityMismatch {
            claimed: id_b.clone(),
            bound_to: id_a.clone(),
            key_fingerprint: fp.clone(),
        });
        prop_assert_eq!(
            verify_bound_signature(&reg, &id_b, &vk_bytes, &preimage, &sig_bytes),
            expected_mismatch.clone()
        );
        prop_assert_eq!(
            verify_bound_signature(&reg, &id_b, &vk_bytes, &preimage, &corrupt_sig),
            expected_mismatch
        );

        // Bound identity + valid signature succeeds with VerifiedIdentity.
        prop_assert_eq!(
            verify_bound_signature(&reg, &id_a, &vk_bytes, &preimage, &sig_bytes),
            Ok(VerifiedIdentity {
                identity: id_a,
                key_fingerprint: fp,
            })
        );
    }

    #[test]
    fn verify_bound_signature_and_presence_reject_tampered_message_or_signature(
        seed in any::<[u8; 32]>(),
        id in arb_ident(),
        preimage in prop::collection::vec(any::<u8>(), 1..=96),
        sig_byte_idx in 0_usize..ED25519_SIGNATURE_LEN,
        bit_shift in 0_u8..8_u8,
        msg_xor in 1_u8..=255_u8,
    ) {
        let sk = signing_key_from_seed(seed);
        let vk_bytes = sk.verifying_key().to_bytes();
        let sig_bytes = sk.sign(&preimage).to_bytes();

        let mut reg = BindingRegistry::new();
        prop_assert_eq!(reg.bind(&id, vk_bytes), Ok(()));

        // Flip 1 bit in signature.
        let mut bad_sig = sig_bytes;
        bad_sig[sig_byte_idx] ^= 1_u8 << bit_shift;
        prop_assert_eq!(
            verify_signature_presence(&vk_bytes, &preimage, &bad_sig),
            Err(BindingError::BadSignature)
        );
        prop_assert_eq!(
            verify_bound_signature(&reg, &id, &vk_bytes, &preimage, &bad_sig),
            Err(BindingError::BadSignature)
        );

        // Flip at least 1 bit in preimage.
        let mut bad_msg = preimage;
        bad_msg[0] ^= msg_xor;
        prop_assert_eq!(
            verify_signature_presence(&vk_bytes, &bad_msg, &sig_bytes),
            Err(BindingError::BadSignature)
        );
        prop_assert_eq!(
            verify_bound_signature(&reg, &id, &vk_bytes, &bad_msg, &sig_bytes),
            Err(BindingError::BadSignature)
        );
    }

    #[test]
    fn binding_error_labels_identity_failure_flag_and_display(
        id_a in arb_ident(),
        id_b in arb_ident(),
        key in any::<[u8; ED25519_PUBLIC_KEY_LEN]>(),
    ) {
        let fp = key_fingerprint(&key);

        let e_unknown = BindingError::UnknownIdentity(id_a.clone());
        prop_assert_eq!(e_unknown.label(), "unknown_identity");
        prop_assert!(e_unknown.is_identity_failure());
        prop_assert!(e_unknown.to_string().contains(&id_a));

        let e_unbound = BindingError::UnboundKey { key_fingerprint: fp.clone() };
        prop_assert_eq!(e_unbound.label(), "unbound_key");
        prop_assert!(e_unbound.is_identity_failure());
        prop_assert!(e_unbound.to_string().contains(&fp));

        let e_mismatch = BindingError::IdentityMismatch {
            claimed: id_a.clone(),
            bound_to: id_b.clone(),
            key_fingerprint: fp.clone(),
        };
        prop_assert_eq!(e_mismatch.label(), "identity_mismatch");
        prop_assert!(e_mismatch.is_identity_failure());
        let mismatch_msg = e_mismatch.to_string();
        prop_assert!(mismatch_msg.contains(&id_a));
        prop_assert!(mismatch_msg.contains(&id_b));
        prop_assert!(mismatch_msg.contains(&fp));

        let e_bad = BindingError::BadSignature;
        prop_assert_eq!(e_bad.label(), "bad_signature");
        prop_assert!(!e_bad.is_identity_failure());
        prop_assert!(!e_bad.to_string().is_empty());
    }

    #[test]
    fn legacy_preimage_v1_determinism_field_order_and_after_omission(
        author in arb_ident(),
        seq in any::<u64>(),
        prev in "[a-f0-9]{0,16}",
        kind in arb_ident(),
        body_num in any::<i64>(),
        after in prop::collection::vec("[a-f0-9]{1,12}", 0..=4),
    ) {
        let body_val = serde_json::json!({ "n": body_num });
        let legacy = LegacyBodyV1 {
            author: &author,
            seq,
            prev: &prev,
            kind: &kind,
            body: &body_val,
            after: &after,
        };

        let bytes_1 = match legacy_preimage_v1(&legacy) {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("legacy_preimage_v1 failed: {err}"))),
        };
        let bytes_2 = match legacy_preimage_v1(&legacy) {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("second call failed: {err}"))),
        };
        prop_assert_eq!(&bytes_1, &bytes_2);

        let text = match std::str::from_utf8(&bytes_1) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("non-utf8 json: {err}"))),
        };

        // Fixed field order: author -> seq -> prev -> kind -> body -> optional after.
        let pos_author = text.find("\"author\":");
        let pos_seq = text.find("\"seq\":");
        let pos_prev = text.find("\"prev\":");
        let pos_kind = text.find("\"kind\":");
        let pos_body = text.find("\"body\":");
        let pos_after = text.find("\"after\":");

        prop_assert!(pos_author < pos_seq);
        prop_assert!(pos_seq < pos_prev);
        prop_assert!(pos_prev < pos_kind);
        prop_assert!(pos_kind < pos_body);

        if after.is_empty() {
            prop_assert_eq!(pos_after, None);
        } else {
            prop_assert!(pos_body < pos_after);
        }

        let parsed: serde_json::Value = match serde_json::from_slice(&bytes_1) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("invalid json: {err}"))),
        };
        prop_assert_eq!(parsed.get("author").and_then(serde_json::Value::as_str), Some(author.as_str()));
        prop_assert_eq!(parsed.get("seq").and_then(serde_json::Value::as_u64), Some(seq));
        prop_assert_eq!(parsed.get("prev").and_then(serde_json::Value::as_str), Some(prev.as_str()));
        prop_assert_eq!(parsed.get("kind").and_then(serde_json::Value::as_str), Some(kind.as_str()));
        prop_assert_eq!(parsed.get("body"), Some(&body_val));
        if after.is_empty() {
            prop_assert_eq!(parsed.get("after"), None);
        } else {
            let expected_after: Vec<serde_json::Value> =
                after.iter().cloned().map(serde_json::Value::String).collect();
            prop_assert_eq!(
                parsed.get("after").and_then(serde_json::Value::as_array),
                Some(&expected_after)
            );
        }
    }
}
