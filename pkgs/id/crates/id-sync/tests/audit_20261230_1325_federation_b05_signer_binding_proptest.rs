//! Property-based tests for `id_sync::federation::slices::b05_signer_binding`.
//!
//! Covers `BindingRegistry` key-to-identity uniqueness, rotation overlap,
//! retirement, `key_fingerprint` formatting, and `verify_bound_signature`
//! identity-before-crypto enforcement.

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, ED25519_PUBLIC_KEY_LEN, VerifiedIdentity, key_fingerprint,
    verify_bound_signature, verify_signature_presence,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #[test]
    fn key_fingerprint_is_64_lowercase_hex_and_injective(
        k1 in any::<[u8; ED25519_PUBLIC_KEY_LEN]>(),
        k2 in any::<[u8; ED25519_PUBLIC_KEY_LEN]>(),
    ) {
        let fp1 = key_fingerprint(&k1);
        prop_assert_eq!(fp1.len(), 64);
        prop_assert!(fp1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(fp1 == key_fingerprint(&k2), k1 == k2);
    }

    #[test]
    fn binding_registry_enforces_uniqueness_rotation_and_retirement(
        id_a in "[a-z][a-z0-9_-]{0,12}",
        id_b in "[a-z][a-z0-9_-]{0,12}",
        seed_1 in 1u8..100u8,
        seed_2 in 101u8..200u8,
    ) {
        prop_assume!(id_a != id_b);
        let k1 = signing_key(seed_1).verifying_key().to_bytes();
        let k2 = signing_key(seed_2).verifying_key().to_bytes();

        let mut reg = BindingRegistry::new();
        prop_assert!(reg.is_empty());
        prop_assert_eq!(reg.len(), 0);
        prop_assert_eq!(reg.distinct_identity_count(), 0);

        // Initial bind and idempotent re-bind.
        prop_assert_eq!(reg.bind(&id_a, k1), Ok(()));
        prop_assert_eq!(reg.bind(&id_a, k1), Ok(()));
        prop_assert_eq!(reg.len(), 1);
        prop_assert_eq!(reg.key_count_for(&id_a), 1);
        prop_assert_eq!(reg.distinct_identity_count(), 1);
        prop_assert!(reg.has_identity(&id_a));
        prop_assert!(reg.is_bound(&id_a, &k1));
        prop_assert_eq!(reg.identity_for(&k1), Some(id_a.as_str()));

        // Re-binding the same key to a different identity is refused.
        let err = reg.bind(&id_b, k1);
        prop_assert_eq!(
            err,
            Err(BindingError::IdentityMismatch {
                claimed: id_b.clone(),
                bound_to: id_a.clone(),
                key_fingerprint: key_fingerprint(&k1),
            })
        );
        prop_assert_eq!(reg.len(), 1);

        // Binding a second key to the same identity (rotation overlap) succeeds.
        prop_assert_eq!(reg.bind(&id_a, k2), Ok(()));
        prop_assert_eq!(reg.len(), 2);
        prop_assert_eq!(reg.key_count_for(&id_a), 2);
        prop_assert_eq!(reg.distinct_identity_count(), 1);

        // Retiring the identity removes all its bound keys.
        prop_assert_eq!(reg.retire_identity(&id_a), 2);
        prop_assert!(reg.is_empty());
        prop_assert!(!reg.has_identity(&id_a));
        prop_assert_eq!(reg.identity_for(&k1), None);
        prop_assert_eq!(reg.identity_for(&k2), None);
    }

    #[test]
    fn verify_bound_signature_checks_identity_before_crypto(
        bound_id in "[a-z][a-z0-9_-]{0,12}",
        impostor_id in "[a-z][a-z0-9_-]{0,12}",
        seed in 1u8..=250u8,
        preimage in prop::collection::vec(any::<u8>(), 0..=64),
        flip_byte in 0usize..64usize,
    ) {
        prop_assume!(bound_id != impostor_id);
        let sk = signing_key(seed);
        let vk = sk.verifying_key().to_bytes();
        let sig = sk.sign(&preimage).to_bytes();
        let fp = key_fingerprint(&vk);

        // Signature presence succeeds independently of any registry.
        prop_assert_eq!(verify_signature_presence(&vk, &preimage, &sig), Ok(()));

        // 1. Empty registry fails closed with UnboundKey even for a valid signature.
        let mut reg = BindingRegistry::new();
        let unbound = verify_bound_signature(&reg, &bound_id, &vk, &preimage, &sig);
        prop_assert_eq!(
            &unbound,
            &Err(BindingError::UnboundKey {
                key_fingerprint: fp.clone(),
            })
        );
        if let Err(ref e) = unbound {
            prop_assert!(e.is_identity_failure());
            prop_assert_eq!(e.label(), "unbound_key");
        }

        // 2. Bind key to bound_id; claiming impostor_id fails with IdentityMismatch.
        prop_assert_eq!(reg.bind(&bound_id, vk), Ok(()));
        let mismatch = verify_bound_signature(&reg, &impostor_id, &vk, &preimage, &sig);
        prop_assert_eq!(
            &mismatch,
            &Err(BindingError::IdentityMismatch {
                claimed: impostor_id,
                bound_to: bound_id.clone(),
                key_fingerprint: fp.clone(),
            })
        );
        if let Err(ref e) = mismatch {
            prop_assert!(e.is_identity_failure());
            prop_assert_eq!(e.label(), "identity_mismatch");
        }

        // 3. Matching identity + valid signature succeeds.
        prop_assert_eq!(
            verify_bound_signature(&reg, &bound_id, &vk, &preimage, &sig),
            Ok(VerifiedIdentity {
                identity: bound_id.clone(),
                key_fingerprint: fp,
            })
        );

        // 4. Corrupted signature fails with BadSignature (non-identity failure).
        let mut bad_sig = sig;
        bad_sig[flip_byte] ^= 0xFF;
        let bad = verify_bound_signature(&reg, &bound_id, &vk, &preimage, &bad_sig);
        prop_assert_eq!(&bad, &Err(BindingError::BadSignature));
        if let Err(ref e) = bad {
            prop_assert!(!e.is_identity_failure());
            prop_assert_eq!(e.label(), "bad_signature");
        }
    }
}
