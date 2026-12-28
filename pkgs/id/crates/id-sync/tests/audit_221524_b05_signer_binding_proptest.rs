//! Property-based tests for `id_sync::federation::slices::b05_signer_binding`.
//!
//! Covers key fingerprint hex encoding and injectivity, binding registry
//! idempotency, cross-identity conflict rejection, multi-key rotation and
//! retirement accounting, identity-before-crypto verification precedence,
//! and legacy v1 preimage determinism.
//!
//! Refs #10208, #9110.

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, ED25519_PUBLIC_KEY_LEN, ED25519_SIGNATURE_LEN, LegacyBodyV1,
    key_fingerprint, legacy_preimage_v1, verify_bound_signature, verify_signature_presence,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn key_fingerprint_is_64_lowercase_hex_and_injective(
        k1 in any::<[u8; ED25519_PUBLIC_KEY_LEN]>(),
        k2 in any::<[u8; ED25519_PUBLIC_KEY_LEN]>(),
    ) {
        let fp1 = key_fingerprint(&k1);
        let fp2 = key_fingerprint(&k2);
        prop_assert_eq!(fp1.len(), ED25519_PUBLIC_KEY_LEN * 2);
        prop_assert!(fp1.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        prop_assert_eq!(fp1 == fp2, k1 == k2);
    }

    #[test]
    fn binding_registry_idempotency_conflict_rotation_and_retirement(
        id_a in "[a-z]{1,10}",
        id_b in "[a-z]{1,10}",
        key1 in any::<[u8; ED25519_PUBLIC_KEY_LEN]>(),
        key2 in any::<[u8; ED25519_PUBLIC_KEY_LEN]>(),
    ) {
        prop_assume!(id_a != id_b);
        prop_assume!(key1 != key2);

        let mut reg = BindingRegistry::new();
        prop_assert!(reg.is_empty());
        prop_assert_eq!(reg.len(), 0);
        prop_assert_eq!(reg.distinct_identity_count(), 0);

        // Initial bind and idempotent re-bind.
        prop_assert_eq!(reg.bind(&id_a, key1), Ok(()));
        prop_assert_eq!(reg.bind(&id_a, key1), Ok(()));
        prop_assert_eq!(reg.len(), 1);
        prop_assert_eq!(reg.key_count_for(&id_a), 1);
        prop_assert_eq!(reg.distinct_identity_count(), 1);
        prop_assert!(reg.has_identity(&id_a));
        prop_assert!(reg.is_bound(&id_a, &key1));
        prop_assert_eq!(reg.identity_for(&key1), Some(id_a.as_str()));

        // Binding an already-bound key to a different identity must fail closed.
        let conflict = reg.bind(&id_b, key1);
        prop_assert_eq!(
            conflict,
            Err(BindingError::IdentityMismatch {
                claimed: id_b.clone(),
                bound_to: id_a.clone(),
                key_fingerprint: key_fingerprint(&key1),
            })
        );
        if let Err(e) = conflict {
            prop_assert!(e.is_identity_failure());
            prop_assert_eq!(e.label(), "identity_mismatch");
        }
        prop_assert_eq!(reg.len(), 1);

        // One identity may hold multiple keys (rotation overlap).
        prop_assert_eq!(reg.bind(&id_a, key2), Ok(()));
        prop_assert_eq!(reg.len(), 2);
        prop_assert_eq!(reg.key_count_for(&id_a), 2);
        prop_assert_eq!(reg.distinct_identity_count(), 1);

        // Retiring the identity removes all its keys and reports the exact count.
        prop_assert_eq!(reg.retire_identity(&id_a), 2);
        prop_assert!(reg.is_empty());
        prop_assert!(!reg.has_identity(&id_a));
        prop_assert_eq!(reg.identity_for(&key1), None);
        prop_assert_eq!(reg.identity_for(&key2), None);
        prop_assert_eq!(reg.retire_identity(&id_a), 0);
    }

    #[test]
    fn verify_bound_signature_enforces_identity_before_crypto(
        seed in any::<[u8; 32]>(),
        id_a in "[a-z0-9_-]{1,12}",
        id_b in "[a-z0-9_-]{1,12}",
        preimage in prop::collection::vec(any::<u8>(), 0..128),
        corrupt_idx in 0usize..ED25519_SIGNATURE_LEN,
    ) {
        prop_assume!(id_a != id_b);

        let sk = SigningKey::from_bytes(&seed);
        let pk = sk.verifying_key().to_bytes();
        let sig = sk.sign(&preimage).to_bytes();

        // Presence check succeeds even without any registry binding.
        prop_assert_eq!(verify_signature_presence(&pk, &preimage, &sig), Ok(()));

        // Empty registry rejects with UnboundKey even for a valid signature.
        let mut reg = BindingRegistry::new();
        let unbound = verify_bound_signature(&reg, &id_a, &pk, &preimage, &sig);
        prop_assert_eq!(
            unbound,
            Err(BindingError::UnboundKey {
                key_fingerprint: key_fingerprint(&pk),
            })
        );
        if let Err(e) = unbound {
            prop_assert!(e.is_identity_failure());
            prop_assert_eq!(e.label(), "unbound_key");
        }

        // Bind to id_a: valid signature for id_a succeeds.
        prop_assert_eq!(reg.bind(&id_a, pk), Ok(()));
        let ok = verify_bound_signature(&reg, &id_a, &pk, &preimage, &sig)
            .map_err(|e| TestCaseError::fail(format!("unexpected error: {e}")))?;
        prop_assert_eq!(ok.identity, id_a.clone());
        prop_assert_eq!(ok.key_fingerprint, key_fingerprint(&pk));

        // Claiming id_b with id_a's key fails with IdentityMismatch even for a valid signature.
        let mismatch = verify_bound_signature(&reg, &id_b, &pk, &preimage, &sig);
        prop_assert_eq!(
            mismatch,
            Err(BindingError::IdentityMismatch {
                claimed: id_b,
                bound_to: id_a.clone(),
                key_fingerprint: key_fingerprint(&pk),
            })
        );

        // Corrupting the signature for the bound identity fails with BadSignature.
        let mut bad_sig = sig;
        bad_sig[corrupt_idx] ^= 0x01;
        let bad = verify_bound_signature(&reg, &id_a, &pk, &preimage, &bad_sig);
        prop_assert_eq!(bad, Err(BindingError::BadSignature));
        if let Err(e) = bad {
            prop_assert!(!e.is_identity_failure());
            prop_assert_eq!(e.label(), "bad_signature");
        }
    }

    #[test]
    fn legacy_preimage_v1_determinism_and_after_omission(
        author in "[0-9a-f]{8,16}",
        seq in 1u64..10_000u64,
        prev in "[0-9a-f]{0,16}",
        kind in "[a-z._-]{1,16}",
        msg in "[a-zA-Z0-9 _-]{0,32}",
        after in prop::collection::vec("[0-9a-f]{4,12}", 0..4),
    ) {
        let body_val = serde_json::json!({ "msg": msg });
        let legacy = LegacyBodyV1 {
            author: &author,
            seq,
            prev: &prev,
            kind: &kind,
            body: &body_val,
            after: &after,
        };
        let b1 = legacy_preimage_v1(&legacy)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let b2 = legacy_preimage_v1(&legacy)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert_eq!(&b1, &b2);

        let text = String::from_utf8(b1)
            .map_err(|e| TestCaseError::fail(format!("invalid utf8: {e}")))?;
        prop_assert_eq!(text.contains("\"after\":"), !after.is_empty());

        // Verify fixed field ordering in serialized JSON.
        let idx_author = text.find("\"author\":");
        let idx_seq = text.find("\"seq\":");
        let idx_prev = text.find("\"prev\":");
        let idx_kind = text.find("\"kind\":");
        let idx_body = text.find("\"body\":");
        prop_assert!(idx_author < idx_seq);
        prop_assert!(idx_seq < idx_prev);
        prop_assert!(idx_prev < idx_kind);
        prop_assert!(idx_kind < idx_body);
    }
}
