//! Property-based audit tests for `id_sync::federation::slices::b05_signer_binding`
//! (Crate Audit 1A `id-sync`, Run `20261231-1713`; `Refs #4406`, `Refs #25105`).
//!
//! Covers `key_fingerprint` lowercase-hex bijectivity, `BindingRegistry`
//! idempotence/conflict/multi-key rotation/retirement conservation, strict
//! identity-before-crypto precedence in `verify_bound_signature`, single-bit
//! tamper rejection, and `legacy_preimage_v1` wire parity with
//! `id_sync::artifact::signed_bytes`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::artifact::signed_bytes;
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, ED25519_PUBLIC_KEY_LEN, ED25519_SIGNATURE_LEN, LegacyBodyV1,
    VerifiedIdentity, key_fingerprint, legacy_preimage_v1, verify_bound_signature,
    verify_signature_presence,
};
use proptest::prelude::*;
use serde_json::json;

fn arb_identity() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{1,18}"
}

fn decode_hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn key_fingerprint_is_64_lowercase_hex_and_injective(
        k1 in any::<[u8; ED25519_PUBLIC_KEY_LEN]>(),
        k2 in any::<[u8; ED25519_PUBLIC_KEY_LEN]>(),
    ) {
        let fp1 = key_fingerprint(&k1);
        let fp2 = key_fingerprint(&k2);

        prop_assert_eq!(fp1.len(), ED25519_PUBLIC_KEY_LEN * 2);
        prop_assert!(fp1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(fp1 == fp2, k1 == k2);

        let raw = fp1.as_bytes();
        for (idx, &expected) in k1.iter().enumerate() {
            let hi = raw.get(idx * 2).copied().and_then(decode_hex_nibble);
            let lo = raw.get(idx * 2 + 1).copied().and_then(decode_hex_nibble);
            prop_assert_eq!(hi.zip(lo).map(|(h, l)| (h << 4) | l), Some(expected));
        }
    }

    #[test]
    fn registry_bind_idempotence_conflict_rotation_and_retirement(
        id_a in arb_identity(),
        id_b in arb_identity(),
        k1 in any::<[u8; ED25519_PUBLIC_KEY_LEN]>(),
        k2 in any::<[u8; ED25519_PUBLIC_KEY_LEN]>(),
        k3 in any::<[u8; ED25519_PUBLIC_KEY_LEN]>(),
    ) {
        prop_assume!(id_a != id_b);
        prop_assume!(k1 != k2 && k1 != k3 && k2 != k3);

        let mut reg = BindingRegistry::new();
        prop_assert!(reg.is_empty());
        prop_assert_eq!(reg.len(), 0);
        prop_assert_eq!(reg.distinct_identity_count(), 0);
        prop_assert!(!reg.has_identity(&id_a));
        prop_assert_eq!(reg.identity_for(&k1), None);

        // Initial bind and idempotent re-bind for identical (identity, key).
        prop_assert_eq!(reg.bind(&id_a, k1), Ok(()));
        prop_assert_eq!(reg.bind(&id_a, k1), Ok(()));
        prop_assert_eq!(reg.len(), 1);
        prop_assert!(!reg.is_empty());
        prop_assert_eq!(reg.key_count_for(&id_a), 1);
        prop_assert_eq!(reg.distinct_identity_count(), 1);
        prop_assert!(reg.has_identity(&id_a));
        prop_assert!(reg.is_bound(&id_a, &k1));
        prop_assert_eq!(reg.identity_for(&k1), Some(id_a.as_str()));

        // Multi-key overlap under id_a and distinct key under id_b.
        prop_assert_eq!(reg.bind(&id_a, k2), Ok(()));
        prop_assert_eq!(reg.bind(&id_b, k3), Ok(()));
        prop_assert_eq!(reg.len(), 3);
        prop_assert_eq!(reg.key_count_for(&id_a), 2);
        prop_assert_eq!(reg.key_count_for(&id_b), 1);
        prop_assert_eq!(reg.distinct_identity_count(), 2);

        // Cross-identity re-bind fails closed without mutating registry state.
        let conflict = reg.bind(&id_b, k1).unwrap_err();
        prop_assert!(conflict.is_identity_failure());
        prop_assert_eq!(conflict.label(), "identity_mismatch");
        prop_assert_eq!(
            conflict,
            BindingError::IdentityMismatch {
                claimed: id_b.clone(),
                bound_to: id_a.clone(),
                key_fingerprint: key_fingerprint(&k1),
            }
        );
        prop_assert_eq!(reg.len(), 3);
        prop_assert_eq!(reg.identity_for(&k1), Some(id_a.as_str()));

        // Retiring id_a removes only id_a's keys and frees k1 for re-binding.
        prop_assert_eq!(reg.retire_identity(&id_a), 2);
        prop_assert_eq!(reg.retire_identity(&id_a), 0);
        prop_assert!(!reg.has_identity(&id_a));
        prop_assert!(reg.has_identity(&id_b));
        prop_assert_eq!(reg.len(), 1);
        prop_assert_eq!(reg.distinct_identity_count(), 1);
        prop_assert_eq!(reg.identity_for(&k1), None);
        prop_assert_eq!(reg.bind(&id_b, k1), Ok(()));
        prop_assert_eq!(reg.identity_for(&k1), Some(id_b.as_str()));
    }

    #[test]
    fn verify_bound_signature_checks_identity_before_crypto(
        seed in any::<[u8; 32]>(),
        owner in arb_identity(),
        impostor in arb_identity(),
        preimage in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        prop_assume!(owner != impostor);

        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let valid_sig = sk.sign(&preimage).to_bytes();
        let bogus_sig = [0xFFu8; ED25519_SIGNATURE_LEN];
        let fp = key_fingerprint(&vk);

        // Signature presence succeeds independently of registry bindings.
        prop_assert_eq!(verify_signature_presence(&vk, &preimage, &valid_sig), Ok(()));

        // Empty registry fails closed with UnboundKey even for valid or bogus signatures.
        let mut reg = BindingRegistry::new();
        for sig in [&valid_sig, &bogus_sig] {
            let err = verify_bound_signature(&reg, &owner, &vk, &preimage, sig).unwrap_err();
            prop_assert!(err.is_identity_failure());
            prop_assert_eq!(err.label(), "unbound_key");
            prop_assert_eq!(
                err,
                BindingError::UnboundKey {
                    key_fingerprint: fp.clone(),
                }
            );
        }

        // Bound to owner: claiming impostor yields IdentityMismatch before crypto checks.
        reg.bind(&owner, vk).unwrap();
        for sig in [&valid_sig, &bogus_sig] {
            let err = verify_bound_signature(&reg, &impostor, &vk, &preimage, sig).unwrap_err();
            prop_assert!(err.is_identity_failure());
            prop_assert_eq!(err.label(), "identity_mismatch");
            prop_assert_eq!(
                err,
                BindingError::IdentityMismatch {
                    claimed: impostor.clone(),
                    bound_to: owner.clone(),
                    key_fingerprint: fp.clone(),
                }
            );
        }

        // Claiming owner with valid signature succeeds and returns attributed identity.
        let verified = verify_bound_signature(&reg, &owner, &vk, &preimage, &valid_sig).unwrap();
        prop_assert_eq!(
            verified,
            VerifiedIdentity {
                identity: owner,
                key_fingerprint: fp,
            }
        );
    }

    #[test]
    fn verify_bound_signature_rejects_tampered_signature_and_preimage(
        seed in any::<[u8; 32]>(),
        owner in arb_identity(),
        preimage in prop::collection::vec(any::<u8>(), 1..=128),
        sig_flip_idx in 0usize..ED25519_SIGNATURE_LEN,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let sig = sk.sign(&preimage).to_bytes();

        let mut reg = BindingRegistry::new();
        reg.bind(&owner, vk).unwrap();

        // Single-bit signature flip fails with BadSignature (crypto failure, not identity).
        let mut tampered_sig = sig;
        tampered_sig[sig_flip_idx] ^= flip_mask;
        let err_sig = verify_bound_signature(&reg, &owner, &vk, &preimage, &tampered_sig).unwrap_err();
        prop_assert!(!err_sig.is_identity_failure());
        prop_assert_eq!(err_sig.label(), "bad_signature");
        prop_assert_eq!(err_sig, BindingError::BadSignature);

        // Tampered preimage also fails with BadSignature.
        let mut tampered_msg = preimage;
        tampered_msg[0] ^= flip_mask;
        let err_msg = verify_bound_signature(&reg, &owner, &vk, &tampered_msg, &sig).unwrap_err();
        prop_assert_eq!(err_msg, BindingError::BadSignature);
    }

    #[test]
    fn legacy_preimage_v1_matches_production_signed_bytes_and_omits_empty_after(
        author in "[0-9a-f]{64}",
        seq in 1u64..100_000,
        prev in prop::option::of("[0-9a-f]{64}"),
        kind in "[a-z][a-z0-9_]{1,16}",
        text_val in "[a-zA-Z0-9 _-]{0,32}",
        num_val in any::<i64>(),
        after in prop::collection::vec("[0-9a-f]{16}", 0..=4),
    ) {
        let prev_str = prev.unwrap_or_default();
        let body = json!({
            "text": text_val,
            "count": num_val,
        });

        let legacy = legacy_preimage_v1(&LegacyBodyV1 {
            author: &author,
            seq,
            prev: &prev_str,
            kind: &kind,
            body: &body,
            after: &after,
        })
        .unwrap();

        let prod = signed_bytes(&author, seq, &prev_str, &kind, &body, &after).unwrap();
        prop_assert_eq!(&legacy, &prod);

        let text = String::from_utf8(legacy).unwrap();
        if after.is_empty() {
            prop_assert!(!text.contains(r#""after":"#));
        } else {
            prop_assert!(text.contains(r#""after":["#));
        }

        let unknown = BindingError::UnknownIdentity(author);
        prop_assert!(unknown.is_identity_failure());
        prop_assert_eq!(unknown.label(), "unknown_identity");
        prop_assert!(!unknown.to_string().is_empty());
    }
}
