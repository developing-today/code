//! Property-based tests for `federation::slices::b05_signer_binding` key fingerprints,
//! registry invariants, identity-before-crypto verification order, and legacy v1 preimages.
//!
//! Run 169 audit batch (`id-sync-audit-053338-b05-signer-binding-v1`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, LegacyBodyV1, key_fingerprint, legacy_preimage_v1,
    verify_bound_signature, verify_signature_presence,
};
use proptest::prelude::*;

fn identity_strategy() -> impl Strategy<Value = String> {
    "id-[a-z0-9]{1,10}"
}

proptest! {
    #[test]
    fn prop_key_fingerprint_is_64_lowercase_hex_and_injective(
        a in any::<[u8; 32]>(),
        b in any::<[u8; 32]>(),
    ) {
        let fp_a = key_fingerprint(&a);
        prop_assert_eq!(fp_a.len(), 64);
        prop_assert!(fp_a.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(&fp_a, &key_fingerprint(&a));
        if a != b {
            prop_assert_ne!(fp_a, key_fingerprint(&b));
        }
    }

    #[test]
    fn prop_registry_bind_idempotent_for_same_identity_and_refuses_rebind(
        id_a in identity_strategy(),
        id_b in identity_strategy(),
        vk in any::<[u8; 32]>(),
    ) {
        prop_assume!(id_a != id_b);
        let mut reg = BindingRegistry::new();
        prop_assert!(reg.is_empty());

        prop_assert_eq!(reg.bind(&id_a, vk), Ok(()));
        prop_assert_eq!(reg.bind(&id_a, vk), Ok(()));
        prop_assert_eq!(reg.len(), 1);
        prop_assert_eq!(reg.key_count_for(&id_a), 1);
        prop_assert_eq!(reg.distinct_identity_count(), 1);
        prop_assert!(reg.has_identity(&id_a));
        prop_assert!(reg.is_bound(&id_a, &vk));
        prop_assert_eq!(reg.identity_for(&vk), Some(id_a.as_str()));

        let rebind = reg.bind(&id_b, vk);
        prop_assert_eq!(
            rebind,
            Err(BindingError::IdentityMismatch {
                claimed: id_b,
                bound_to: id_a.clone(),
                key_fingerprint: key_fingerprint(&vk),
            })
        );
        prop_assert_eq!(reg.len(), 1);

        prop_assert_eq!(reg.retire_identity(&id_a), 1);
        prop_assert!(reg.is_empty());
        prop_assert_eq!(reg.identity_for(&vk), None);
    }

    #[test]
    fn prop_verify_bound_signature_checks_identity_before_crypto(
        sk_bytes in any::<[u8; 32]>(),
        owner in identity_strategy(),
        other in identity_strategy(),
        preimage in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        prop_assume!(owner != other);
        let sk = SigningKey::from_bytes(&sk_bytes);
        let vk = sk.verifying_key().to_bytes();
        let sig = sk.sign(&preimage).to_bytes();

        // Raw signature presence succeeds even without any registry binding
        prop_assert_eq!(verify_signature_presence(&vk, &preimage, &sig), Ok(()));

        // Empty registry rejects as UnboundKey (identity failure)
        let mut reg = BindingRegistry::new();
        let unbound = verify_bound_signature(&reg, &owner, &vk, &preimage, &sig);
        match unbound {
            Err(err @ BindingError::UnboundKey { .. }) => {
                prop_assert!(err.is_identity_failure());
                prop_assert_eq!(err.label(), "unbound_key");
            }
            other_res => prop_assert!(false, "expected UnboundKey, got {other_res:?}"),
        }

        // Bound to owner, but claiming other -> IdentityMismatch even when signature is corrupted
        prop_assert_eq!(reg.bind(&owner, vk), Ok(()));
        let mut bad_sig = sig;
        bad_sig[0] ^= 0xff;
        let mismatch = verify_bound_signature(&reg, &other, &vk, &preimage, &bad_sig);
        match mismatch {
            Err(err @ BindingError::IdentityMismatch { .. }) => {
                prop_assert!(err.is_identity_failure());
                prop_assert_eq!(err.label(), "identity_mismatch");
            }
            other_res => prop_assert!(false, "expected IdentityMismatch, got {other_res:?}"),
        }
    }

    #[test]
    fn prop_verify_bound_signature_accepts_valid_and_rejects_tampered_sig(
        sk_bytes in any::<[u8; 32]>(),
        owner in identity_strategy(),
        preimage in prop::collection::vec(any::<u8>(), 0..64),
        flip_idx in 0usize..64,
    ) {
        let sk = SigningKey::from_bytes(&sk_bytes);
        let vk = sk.verifying_key().to_bytes();
        let sig = sk.sign(&preimage).to_bytes();

        let mut reg = BindingRegistry::new();
        prop_assert_eq!(reg.bind(&owner, vk), Ok(()));

        let verified = verify_bound_signature(&reg, &owner, &vk, &preimage, &sig);
        prop_assert!(verified.is_ok());
        if let Ok(v) = verified {
            prop_assert_eq!(v.identity, owner.clone());
            prop_assert_eq!(v.key_fingerprint, key_fingerprint(&vk));
        }

        let mut tampered = sig;
        tampered[flip_idx] ^= 0x01;
        let bad = verify_bound_signature(&reg, &owner, &vk, &preimage, &tampered);
        prop_assert_eq!(bad.as_ref().err(), Some(&BindingError::BadSignature));
        if let Err(err) = bad {
            prop_assert!(!err.is_identity_failure());
            prop_assert_eq!(err.label(), "bad_signature");
        }
    }

    #[test]
    fn prop_legacy_preimage_v1_omits_empty_after_and_preserves_field_order(
        author in "[a-f0-9]{8,16}",
        seq in 1u64..10_000,
        prev in "[a-f0-9]{0,16}",
        kind in "[a-z_]{1,12}",
        after_items in prop::collection::vec("[a-f0-9]{4,8}", 0..4),
    ) {
        let body_val = serde_json::json!({"ok": true});
        let legacy = LegacyBodyV1 {
            author: &author,
            seq,
            prev: &prev,
            kind: &kind,
            body: &body_val,
            after: &after_items,
        };
        let bytes = legacy_preimage_v1(&legacy);
        prop_assert!(bytes.is_ok());
        let text = String::from_utf8(bytes.unwrap()).unwrap();

        let p_author = text.find("\"author\":");
        let p_seq = text.find("\"seq\":");
        let p_prev = text.find("\"prev\":");
        let p_kind = text.find("\"kind\":");
        let p_body = text.find("\"body\":");
        prop_assert!(p_author < p_seq && p_seq < p_prev && p_prev < p_kind && p_kind < p_body);

        if after_items.is_empty() {
            prop_assert!(!text.contains("\"after\":"));
        } else {
            let p_after = text.find("\"after\":");
            prop_assert!(p_body < p_after);
        }
    }
}
