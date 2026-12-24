//! Run 40 cross-module property-based tests for `federation::slices::b04_signature_suites`
//! and `federation::slices::b05_signer_binding` (Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b04_signature_suites::{
    ED25519_PUBLIC_KEY_LEN, ED25519_SIGNATURE_LEN, KNOWN_SUITES, SIGNATURE_DOMAIN_PREFIX,
    SUITE_ED25519_DET_CBOR_V1, SuiteRegistry, known_suite, signing_preimage,
};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, LegacyBodyV1, key_fingerprint, legacy_preimage_v1,
    verify_bound_signature, verify_signature_presence,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `SuiteRegistry` enforces allowlists, `known_suite` lookup, domain-prefixed
    /// injective `signing_preimage`, and fail-closed verification on arbitrary garbage.
    #[test]
    fn b04_suite_registry_allowlist_and_signing_preimage_invariants(
        other_suite in 2u16..=u16::MAX,
        body_a in prop::collection::vec(any::<u8>(), 0..64),
        body_b in prop::collection::vec(any::<u8>(), 0..64),
        garbage in prop::collection::vec(any::<u8>(), 0..48),
        pk in prop::array::uniform32(any::<u8>()),
    ) {
        prop_assert_eq!(ED25519_PUBLIC_KEY_LEN, 32);
        prop_assert_eq!(ED25519_SIGNATURE_LEN, 64);
        prop_assert!(!KNOWN_SUITES.is_empty());

        let v1 = SuiteRegistry::v1();
        prop_assert!(v1.allows(SUITE_ED25519_DET_CBOR_V1));
        prop_assert!(!v1.allows(0));
        prop_assert!(!v1.allows(other_suite));
        prop_assert_eq!(v1.allowed(), &[SUITE_ED25519_DET_CBOR_V1]);
        prop_assert!(known_suite(SUITE_ED25519_DET_CBOR_V1).is_some());
        prop_assert!(known_suite(other_suite).is_none());

        let empty = SuiteRegistry::with_allowlist(&[]);
        prop_assert!(!empty.allows(SUITE_ED25519_DET_CBOR_V1));

        let pre_a = signing_preimage(&body_a);
        let pre_b = signing_preimage(&body_b);
        prop_assert!(pre_a.starts_with(SIGNATURE_DOMAIN_PREFIX));
        prop_assert_eq!(pre_a == pre_b, body_a == body_b);

        // Random non-envelope bytes must fail closed without panicking.
        prop_assert!(v1.verify(&garbage, &pk).is_err());
    }

    /// `b05_signer_binding` distinguishes signature presence from bound identity,
    /// rejects unbound keys, impersonation, and tampered signatures, and handles
    /// identity retirement cleanly.
    #[test]
    fn b05_binding_registry_verify_bound_signature_and_retirement_invariants(
        seed_a in 1u8..=100,
        seed_b in 101u8..=200,
        preimage in prop::collection::vec(any::<u8>(), 1..64),
        seq in 1u64..1_000,
    ) {
        let sk_a = signing_key(seed_a);
        let vk_a = sk_a.verifying_key().to_bytes();
        let sk_b = signing_key(seed_b);
        let vk_b = sk_b.verifying_key().to_bytes();

        let fp_a = key_fingerprint(&vk_a);
        prop_assert_eq!(fp_a.len(), 64);
        prop_assert_eq!(fp_a.clone(), key_fingerprint(&vk_a));

        let sig_a: [u8; 64] = sk_a.sign(&preimage).to_bytes();
        let sig_b: [u8; 64] = sk_b.sign(&preimage).to_bytes();

        // Presence check succeeds for any valid keypair even before binding.
        prop_assert_eq!(verify_signature_presence(&vk_a, &preimage, &sig_a), Ok(()));

        // Unbound key fails closed under verify_bound_signature.
        // Production verify_bound_signature (b05:231) resolves the KEY's
        // binding first, so an unbound key yields UnboundKey (the
        // UnknownIdentity check only runs for a bound key).
        let mut reg = BindingRegistry::new();
        prop_assert_eq!(
            verify_bound_signature(&reg, "peer-a", &vk_a, &preimage, &sig_a),
            Err(BindingError::UnboundKey { key_fingerprint: fp_a.clone() })
        );

        // Bind peer-a -> vk_a (idempotent on repeat; refuses cross-binding to peer-b).
        prop_assert_eq!(reg.bind("peer-a", vk_a), Ok(()));
        prop_assert_eq!(reg.bind("peer-a", vk_a), Ok(()));
        prop_assert!(reg.is_bound("peer-a", &vk_a));
        prop_assert_eq!(reg.identity_for(&vk_a), Some("peer-a"));
        prop_assert_eq!(
            reg.bind("peer-b", vk_a),
            Err(BindingError::IdentityMismatch {
                claimed: "peer-b".to_owned(),
                bound_to: "peer-a".to_owned(),
                key_fingerprint: fp_a.clone(),
            })
        );

        // Valid bound signature succeeds.
        let verified = verify_bound_signature(&reg, "peer-a", &vk_a, &preimage, &sig_a)
            .expect("bound signature verifies");
        prop_assert_eq!(verified.identity, "peer-a");
        prop_assert_eq!(verified.key_fingerprint, fp_a.clone());

        // Valid signature under unbound vk_b fails with UnboundKey when peer-a is known.
        prop_assert_eq!(
            verify_bound_signature(&reg, "peer-a", &vk_b, &preimage, &sig_b),
            Err(BindingError::UnboundKey {
                key_fingerprint: key_fingerprint(&vk_b),
            })
        );

        // Tampered signature fails with BadSignature.
        let mut bad_sig = sig_a;
        bad_sig[0] ^= 0xFF;
        prop_assert_eq!(
            verify_bound_signature(&reg, "peer-a", &vk_a, &preimage, &bad_sig),
            Err(BindingError::BadSignature)
        );

        // Retirement removes the binding and causes subsequent verification to fail closed.
        prop_assert_eq!(reg.retire_identity("peer-a"), 1);
        prop_assert!(!reg.is_bound("peer-a", &vk_a));
        prop_assert!(verify_bound_signature(&reg, "peer-a", &vk_a, &preimage, &sig_a).is_err());

        // LegacyBodyV1 preimage encoding is deterministic.
        let val = serde_json::json!({ "seq": seq });
        let legacy = LegacyBodyV1 {
            author: &fp_a,
            seq,
            prev: "",
            kind: "claim",
            body: &val,
            after: &[],
        };
        let p1 = legacy_preimage_v1(&legacy).expect("legacy preimage encodes");
        let p2 = legacy_preimage_v1(&legacy).expect("legacy preimage deterministic");
        prop_assert_eq!(p1, p2);
    }
}
