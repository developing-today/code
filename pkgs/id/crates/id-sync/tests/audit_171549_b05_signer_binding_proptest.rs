//! Property-based tests for `federation::slices::b05_signer_binding` (#10208).
//!
//! Covers key fingerprinting, `BindingRegistry` idempotence/conflict/retirement
//! invariants, `verify_signature_presence` vs `verify_bound_signature` identity
//! precedence and tamper rejection, and `legacy_preimage_v1` stability.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, ED25519_PUBLIC_KEY_LEN, LegacyBodyV1, key_fingerprint,
    legacy_preimage_v1, verify_bound_signature, verify_signature_presence,
};
use proptest::prelude::*;

fn arb_seed() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_identity() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn key_fingerprint_is_64_lowercase_hex_and_injective(
        k1 in arb_seed(),
        k2 in arb_seed(),
    ) {
        let fp1 = key_fingerprint(&k1);
        let fp2 = key_fingerprint(&k2);
        prop_assert_eq!(fp1.len(), ED25519_PUBLIC_KEY_LEN * 2);
        prop_assert!(fp1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(&fp1, &key_fingerprint(&k1));
        prop_assert_eq!(k1 == k2, fp1 == fp2);
    }

    #[test]
    fn binding_registry_idempotence_conflict_and_retirement(
        id1 in arb_identity(),
        id2 in arb_identity(),
        k1 in arb_seed(),
        k2 in arb_seed(),
    ) {
        prop_assume!(id1 != id2);
        prop_assume!(k1 != k2);

        let mut reg = BindingRegistry::new();
        prop_assert!(reg.is_empty());
        prop_assert_eq!(reg.len(), 0);
        prop_assert_eq!(reg.distinct_identity_count(), 0);
        prop_assert!(!reg.has_identity(&id1));

        // Initial bind and idempotent re-bind.
        prop_assert!(reg.bind(&id1, k1).is_ok());
        prop_assert!(reg.bind(&id1, k1).is_ok());
        prop_assert_eq!(reg.len(), 1);
        prop_assert!(!reg.is_empty());
        prop_assert!(reg.is_bound(&id1, &k1));
        prop_assert_eq!(reg.identity_for(&k1), Some(id1.as_str()));
        prop_assert_eq!(reg.key_count_for(&id1), 1);
        prop_assert_eq!(reg.distinct_identity_count(), 1);

        // Binding an already-bound key to a different identity must fail closed.
        let conflict = reg.bind(&id2, k1).unwrap_err();
        prop_assert!(conflict.is_identity_failure());
        prop_assert_eq!(conflict.label(), "identity_mismatch");
        prop_assert_eq!(
            conflict,
            BindingError::IdentityMismatch {
                claimed: id2.clone(),
                bound_to: id1.clone(),
                key_fingerprint: key_fingerprint(&k1),
            }
        );
        prop_assert_eq!(reg.len(), 1);

        // One identity may hold multiple keys (rotation overlap).
        prop_assert!(reg.bind(&id1, k2).is_ok());
        prop_assert_eq!(reg.len(), 2);
        prop_assert_eq!(reg.key_count_for(&id1), 2);
        prop_assert_eq!(reg.distinct_identity_count(), 1);

        // Retiring the identity removes all of its keys.
        let removed = reg.retire_identity(&id1);
        prop_assert_eq!(removed, 2);
        prop_assert!(reg.is_empty());
        prop_assert!(!reg.has_identity(&id1));
        prop_assert_eq!(reg.identity_for(&k1), None);
        prop_assert_eq!(reg.retire_identity(&id1), 0);
    }

    #[test]
    fn verify_bound_signature_precedence_roundtrip_and_tamper_rejection(
        id1 in arb_identity(),
        id2 in arb_identity(),
        seed in arb_seed(),
        preimage in prop::collection::vec(any::<u8>(), 1..=128),
        flip_idx in any::<usize>(),
    ) {
        prop_assume!(id1 != id2);

        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let sig = sk.sign(&preimage).to_bytes();

        // Presence check succeeds without any registry.
        prop_assert!(verify_signature_presence(&vk, &preimage, &sig).is_ok());

        // Empty registry rejects even a valid signature as UnboundKey.
        let mut reg = BindingRegistry::new();
        let unbound_err =
            verify_bound_signature(&reg, &id1, &vk, &preimage, &sig).unwrap_err();
        prop_assert!(unbound_err.is_identity_failure());
        prop_assert_eq!(unbound_err.label(), "unbound_key");
        prop_assert_eq!(
            unbound_err,
            BindingError::UnboundKey {
                key_fingerprint: key_fingerprint(&vk),
            }
        );

        // After binding, claiming the bound identity verifies cleanly.
        reg.bind(&id1, vk).unwrap();
        let verified = verify_bound_signature(&reg, &id1, &vk, &preimage, &sig).unwrap();
        prop_assert_eq!(verified.identity, id1.clone());
        prop_assert_eq!(verified.key_fingerprint, key_fingerprint(&vk));

        // Claiming a different identity fails with IdentityMismatch before crypto.
        let mut bad_sig = sig;
        bad_sig[flip_idx % bad_sig.len()] ^= 0x01;
        let mismatch_err =
            verify_bound_signature(&reg, &id2, &vk, &preimage, &bad_sig).unwrap_err();
        prop_assert!(mismatch_err.is_identity_failure());
        prop_assert_eq!(mismatch_err.label(), "identity_mismatch");

        // Tampered signature under the bound identity fails with BadSignature.
        let sig_err =
            verify_bound_signature(&reg, &id1, &vk, &preimage, &bad_sig).unwrap_err();
        prop_assert!(!sig_err.is_identity_failure());
        prop_assert_eq!(sig_err.label(), "bad_signature");
        prop_assert_eq!(sig_err, BindingError::BadSignature);

        // Tampered preimage under the bound identity fails with BadSignature.
        let mut bad_preimage = preimage;
        let p_idx = flip_idx % bad_preimage.len();
        bad_preimage[p_idx] ^= 0xff;
        let preimage_err =
            verify_bound_signature(&reg, &id1, &vk, &bad_preimage, &sig).unwrap_err();
        prop_assert_eq!(preimage_err, BindingError::BadSignature);
    }

    #[test]
    fn legacy_preimage_v1_is_deterministic_and_omits_empty_after(
        author in "[0-9a-f]{8,16}",
        seq in 1u64..10_000,
        prev in "[0-9a-f]{0,16}",
        kind in "[a-z_]{3,12}",
        after in prop::collection::vec("[0-9a-f]{8}", 0..=4),
    ) {
        let body_val = serde_json::json!({"ok": true, "n": seq});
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

        let text = String::from_utf8(bytes1).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&text).unwrap();
        prop_assert_eq!(parsed.get("author").and_then(|v| v.as_str()), Some(author.as_str()));
        prop_assert_eq!(parsed.get("seq").and_then(|v| v.as_u64()), Some(seq));
        if after.is_empty() {
            prop_assert!(parsed.get("after").is_none());
        } else {
            prop_assert_eq!(
                parsed.get("after").and_then(|v| v.as_array()).map(Vec::len),
                Some(after.len())
            );
        }
    }
}
