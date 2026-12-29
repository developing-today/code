//! Property-based tests for `b05_signer_binding` (slice B05, Refs #10208).
//!
//! Covers key fingerprint formatting, idempotent binding and cross-identity
//! collision refusal, multi-key rotation and retirement conservation,
//! identity-before-crypto verification precedence, and legacy v1 preimage
//! byte-for-byte parity with `id_sync::artifact::signed_bytes`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b05_signer_binding.rs"]
mod b05_signer_binding;

use b05_signer_binding::{
    BindingError, BindingRegistry, ED25519_PUBLIC_KEY_LEN, LegacyBodyV1, key_fingerprint,
    legacy_preimage_v1, verify_bound_signature, verify_signature_presence,
};
use ed25519_dalek::{Signer, SigningKey};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_key_fingerprint_is_64_lowercase_hex_and_injective(
        k1 in any::<[u8; ED25519_PUBLIC_KEY_LEN]>(),
        k2 in any::<[u8; ED25519_PUBLIC_KEY_LEN]>(),
    ) {
        let fp1 = key_fingerprint(&k1);
        let fp2 = key_fingerprint(&k2);

        prop_assert_eq!(fp1.len(), 64);
        prop_assert!(fp1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(k1 == k2, fp1 == fp2);
    }

    #[test]
    fn prop_bind_idempotent_and_rejects_cross_identity_rebind(
        id_a in "[a-z0-9:_-]{1,16}",
        id_b in "[a-z0-9:_-]{1,16}",
        vk in any::<[u8; ED25519_PUBLIC_KEY_LEN]>(),
    ) {
        prop_assume!(id_a != id_b);
        let mut reg = BindingRegistry::new();
        prop_assert!(reg.is_empty());

        reg.bind(&id_a, vk).expect("first bind succeeds");
        reg.bind(&id_a, vk).expect("idempotent re-bind succeeds");
        prop_assert_eq!(reg.len(), 1);
        prop_assert!(!reg.is_empty());
        prop_assert_eq!(reg.key_count_for(&id_a), 1);
        prop_assert!(reg.has_identity(&id_a));
        prop_assert!(reg.is_bound(&id_a, &vk));
        prop_assert_eq!(reg.identity_for(&vk), Some(id_a.as_str()));

        let err = reg
            .bind(&id_b, vk)
            .expect_err("binding same key to another identity must fail");
        prop_assert_eq!(
            err.clone(),
            BindingError::IdentityMismatch {
                claimed: id_b.clone(),
                bound_to: id_a.clone(),
                key_fingerprint: key_fingerprint(&vk),
            }
        );
        prop_assert!(err.is_identity_failure());
        prop_assert_eq!(err.label(), "identity_mismatch");
        // Registry unchanged after refused rebind
        prop_assert_eq!(reg.len(), 1);
        prop_assert_eq!(reg.identity_for(&vk), Some(id_a.as_str()));
    }

    #[test]
    fn prop_multi_key_rotation_and_retire_identity_conservation(
        seeds_a in prop::collection::vec(any::<[u8; 32]>(), 1..=4),
        seeds_b in prop::collection::vec(any::<[u8; 32]>(), 1..=4),
    ) {
        let mut reg = BindingRegistry::new();
        let mut bound_a = 0usize;
        let mut bound_b = 0usize;

        for s in &seeds_a {
            let vk = SigningKey::from_bytes(s).verifying_key().to_bytes();
            if reg.identity_for(&vk).is_none() {
                reg.bind("peer:alpha", vk).expect("bind alpha");
                bound_a += 1;
            }
        }
        for s in &seeds_b {
            let vk = SigningKey::from_bytes(s).verifying_key().to_bytes();
            if reg.identity_for(&vk).is_none() {
                reg.bind("peer:beta", vk).expect("bind beta");
                bound_b += 1;
            }
        }

        prop_assert_eq!(reg.len(), bound_a + bound_b);
        prop_assert_eq!(reg.key_count_for("peer:alpha"), bound_a);
        prop_assert_eq!(reg.key_count_for("peer:beta"), bound_b);
        let expected_distinct = usize::from(bound_a > 0) + usize::from(bound_b > 0);
        prop_assert_eq!(reg.distinct_identity_count(), expected_distinct);

        let removed = reg.retire_identity("peer:alpha");
        prop_assert_eq!(removed, bound_a);
        prop_assert_eq!(reg.key_count_for("peer:alpha"), 0);
        prop_assert!(!reg.has_identity("peer:alpha"));
        prop_assert_eq!(reg.len(), bound_b);
        prop_assert_eq!(reg.key_count_for("peer:beta"), bound_b);

        // Retiring again removes 0
        prop_assert_eq!(reg.retire_identity("peer:alpha"), 0);
    }

    #[test]
    fn prop_bound_verification_precedence_and_roundtrip(
        seed_bound in any::<[u8; 32]>(),
        seed_unbound in any::<[u8; 32]>(),
        preimage in prop::collection::vec(any::<u8>(), 0..=128),
        flip_idx in 0usize..64usize,
        flip_mask in 1u8..=255u8,
    ) {
        prop_assume!(seed_bound != seed_unbound);
        let sk_bound = SigningKey::from_bytes(&seed_bound);
        let vk_bound = sk_bound.verifying_key().to_bytes();
        let sk_unbound = SigningKey::from_bytes(&seed_unbound);
        let vk_unbound = sk_unbound.verifying_key().to_bytes();

        let mut reg = BindingRegistry::new();
        reg.bind("author:alice", vk_bound).expect("bind alice");

        // 1. Valid bound signature succeeds
        let sig_bound = sk_bound.sign(&preimage).to_bytes();
        let verified = verify_bound_signature(&reg, "author:alice", &vk_bound, &preimage, &sig_bound)
            .expect("bound signature must verify");
        prop_assert_eq!(verified.identity, "author:alice");
        prop_assert_eq!(verified.key_fingerprint, key_fingerprint(&vk_bound));

        // 2. Unbound key fails with UnboundKey even when signature is cryptographically valid
        let sig_unbound = sk_unbound.sign(&preimage).to_bytes();
        prop_assert!(verify_signature_presence(&vk_unbound, &preimage, &sig_unbound).is_ok());
        let err_unbound = verify_bound_signature(&reg, "author:alice", &vk_unbound, &preimage, &sig_unbound)
            .expect_err("unbound key must fail");
        prop_assert_eq!(
            err_unbound.clone(),
            BindingError::UnboundKey {
                key_fingerprint: key_fingerprint(&vk_unbound),
            }
        );
        prop_assert!(err_unbound.is_identity_failure());
        prop_assert_eq!(err_unbound.label(), "unbound_key");

        // 3. Impersonation fails with IdentityMismatch even before crypto check
        let err_mismatch = verify_bound_signature(&reg, "author:mallory", &vk_bound, &preimage, &sig_bound)
            .expect_err("wrong claimed identity must fail");
        prop_assert_eq!(
            err_mismatch.clone(),
            BindingError::IdentityMismatch {
                claimed: "author:mallory".to_owned(),
                bound_to: "author:alice".to_owned(),
                key_fingerprint: key_fingerprint(&vk_bound),
            }
        );
        prop_assert!(err_mismatch.is_identity_failure());

        // 4. Bit-flipped signature under bound key fails with BadSignature
        let mut bad_sig = sig_bound;
        bad_sig[flip_idx] ^= flip_mask;
        let err_bad_sig = verify_bound_signature(&reg, "author:alice", &vk_bound, &preimage, &bad_sig)
            .expect_err("corrupted signature must fail");
        prop_assert_eq!(err_bad_sig.clone(), BindingError::BadSignature);
        prop_assert!(!err_bad_sig.is_identity_failure());
        prop_assert_eq!(err_bad_sig.label(), "bad_signature");
    }

    #[test]
    fn prop_legacy_preimage_v1_matches_production_signed_bytes(
        author in "[0-9a-f]{8,64}",
        seq in 1u64..=10_000u64,
        prev in "[0-9a-f]{0,64}",
        kind in "[a-z_]{1,16}",
        text_val in "[a-zA-Z0-9 _-]{0,32}",
        after in prop::collection::vec("[0-9a-f]{8,16}", 0..=3),
    ) {
        let body_val = serde_json::json!({ "text": text_val });
        let legacy = legacy_preimage_v1(&LegacyBodyV1 {
            author: &author,
            seq,
            prev: &prev,
            kind: &kind,
            body: &body_val,
            after: &after,
        })
        .expect("legacy preimage encodes");

        let prod = id_sync::artifact::signed_bytes(
            &author,
            seq,
            &prev,
            &kind,
            &body_val,
            &after,
        )
        .expect("production signed_bytes encodes");

        prop_assert_eq!(legacy.clone(), prod);
        let as_str = String::from_utf8(legacy).expect("valid utf8 json");
        prop_assert_eq!(as_str.contains(r#""after":"#), !after.is_empty());
    }
}
