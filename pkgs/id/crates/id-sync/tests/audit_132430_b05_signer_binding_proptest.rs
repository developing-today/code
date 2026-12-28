#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit suite for `id_sync::federation::slices::b05_signer_binding` (#10208).

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, key_fingerprint, verify_bound_signature,
    verify_signature_presence,
};
use proptest::prelude::*;

fn id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

proptest! {
    #[test]
    fn key_fingerprint_is_64_lowercase_hex_and_injective(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
    ) {
        let f1 = key_fingerprint(&k1);
        let f2 = key_fingerprint(&k2);
        prop_assert_eq!(f1.len(), 64);
        prop_assert!(f1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(&f1, &key_fingerprint(&k1));
        if k1 != k2 {
            prop_assert_ne!(f1, f2);
        } else {
            prop_assert_eq!(f1, f2);
        }
    }

    #[test]
    fn registry_bind_idempotent_rejects_cross_identity_and_retires(
        id_a in id_strategy(),
        id_b in id_strategy(),
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
    ) {
        prop_assume!(id_a != id_b);
        prop_assume!(k1 != k2);

        let mut reg = BindingRegistry::new();
        prop_assert!(reg.is_empty());

        prop_assert_eq!(reg.bind(&id_a, k1), Ok(()));
        prop_assert_eq!(reg.bind(&id_a, k1), Ok(()));
        prop_assert_eq!(reg.len(), 1);
        prop_assert!(reg.is_bound(&id_a, &k1));
        prop_assert_eq!(reg.identity_for(&k1), Some(id_a.as_str()));

        let err = reg.bind(&id_b, k1).unwrap_err();
        prop_assert!(err.is_identity_failure());
        prop_assert_eq!(err.label(), "identity_mismatch");
        prop_assert_eq!(
            err,
            BindingError::IdentityMismatch {
                claimed: id_b.clone(),
                bound_to: id_a.clone(),
                key_fingerprint: key_fingerprint(&k1),
            }
        );

        prop_assert_eq!(reg.bind(&id_a, k2), Ok(()));
        prop_assert_eq!(reg.key_count_for(&id_a), 2);
        prop_assert_eq!(reg.distinct_identity_count(), 1);

        let retired = reg.retire_identity(&id_a);
        prop_assert_eq!(retired, 2);
        prop_assert!(reg.is_empty());
        prop_assert!(!reg.has_identity(&id_a));
    }

    #[test]
    fn bound_signature_roundtrip_and_tamper_detection(
        id_a in id_strategy(),
        seed in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 0..128),
        flip_idx in 0usize..64,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let sig = sk.sign(&payload).to_bytes();

        let mut reg = BindingRegistry::new();
        reg.bind(&id_a, vk).unwrap();

        let verified = verify_bound_signature(&reg, &id_a, &vk, &payload, &sig).unwrap();
        prop_assert_eq!(&verified.identity, &id_a);
        prop_assert_eq!(verified.key_fingerprint, key_fingerprint(&vk));

        let mut bad_sig = sig;
        bad_sig[flip_idx] ^= flip_mask;
        let err = verify_bound_signature(&reg, &verified.identity, &vk, &payload, &bad_sig)
            .unwrap_err();
        prop_assert_eq!(&err, &BindingError::BadSignature);
        prop_assert!(!err.is_identity_failure());
        prop_assert_eq!(err.label(), "bad_signature");
    }

    #[test]
    fn identity_binding_fails_closed_before_signature_check(
        id_a in id_strategy(),
        id_b in id_strategy(),
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 0..64),
    ) {
        prop_assume!(id_a != id_b);
        prop_assume!(seed_a != seed_b);

        let sk_a = SigningKey::from_bytes(&seed_a);
        let vk_a = sk_a.verifying_key().to_bytes();
        let sk_b = SigningKey::from_bytes(&seed_b);
        let vk_b = sk_b.verifying_key().to_bytes();
        let sig_a = sk_a.sign(&payload).to_bytes();
        let sig_b = sk_b.sign(&payload).to_bytes();

        prop_assert!(verify_signature_presence(&vk_a, &payload, &sig_a).is_ok());
        prop_assert!(verify_signature_presence(&vk_b, &payload, &sig_b).is_ok());

        let mut reg = BindingRegistry::new();
        let unknown = verify_bound_signature(&reg, &id_a, &vk_a, &payload, &sig_a).unwrap_err();
        prop_assert_eq!(unknown.label(), "unknown_identity");
        prop_assert!(unknown.is_identity_failure());

        reg.bind(&id_a, vk_a).unwrap();

        let unbound = verify_bound_signature(&reg, &id_a, &vk_b, &payload, &sig_b).unwrap_err();
        prop_assert_eq!(unbound.label(), "unbound_key");
        prop_assert!(unbound.is_identity_failure());

        let garbage_sig = [0u8; 64];
        let mismatch = verify_bound_signature(&reg, &id_b, &vk_a, &payload, &garbage_sig)
            .unwrap_err();
        prop_assert_eq!(mismatch.label(), "identity_mismatch");
        prop_assert!(mismatch.is_identity_failure());
    }
}
