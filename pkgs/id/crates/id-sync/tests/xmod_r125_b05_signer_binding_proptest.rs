//! Property-based tests for `federation::slices::b05_signer_binding`
//! (Refs #10208, #4406).

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, ED25519_SIGNATURE_LEN, LegacyBodyV1, key_fingerprint,
    legacy_preimage_v1, verify_bound_signature, verify_signature_presence,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_key_fingerprint_is_64_lowercase_hex_and_injective(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
    ) {
        let fp1 = key_fingerprint(&k1);
        let fp2 = key_fingerprint(&k2);
        prop_assert_eq!(fp1.len(), 64);
        prop_assert!(fp1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(k1 == k2, fp1 == fp2);
    }

    #[test]
    fn prop_registry_bind_idempotence_mismatch_and_retire_invariants(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        id_a in "[a-z0-9_-]{1,12}",
        id_b in "[a-z0-9_-]{1,12}",
    ) {
        prop_assume!(k1 != k2);
        prop_assume!(id_a != id_b);

        let mut reg = BindingRegistry::new();
        prop_assert!(reg.is_empty());

        // Binding same (id, key) twice is idempotent.
        prop_assert!(reg.bind(&id_a, k1).is_ok());
        prop_assert!(reg.bind(&id_a, k1).is_ok());
        prop_assert_eq!(reg.len(), 1);
        prop_assert!(reg.is_bound(&id_a, &k1));
        prop_assert_eq!(reg.identity_for(&k1), Some(id_a.as_str()));

        // Re-binding same key to different identity fails with IdentityMismatch.
        let mismatch = reg.bind(&id_b, k1);
        prop_assert_eq!(
            mismatch,
            Err(BindingError::IdentityMismatch {
                claimed: id_b.clone(),
                bound_to: id_a.clone(),
                key_fingerprint: key_fingerprint(&k1),
            })
        );
        prop_assert_eq!(reg.len(), 1);

        // One identity may hold multiple keys (key rotation overlap).
        prop_assert!(reg.bind(&id_a, k2).is_ok());
        prop_assert_eq!(reg.len(), 2);
        prop_assert_eq!(reg.key_count_for(&id_a), 2);
        prop_assert_eq!(reg.distinct_identity_count(), 1);

        // Retiring identity removes all its keys.
        prop_assert_eq!(reg.retire_identity(&id_a), 2);
        prop_assert!(reg.is_empty());
        prop_assert!(!reg.has_identity(&id_a));
        prop_assert_eq!(reg.retire_identity(&id_a), 0);
    }

    #[test]
    fn prop_verify_bound_signature_order_and_legacy_preimage_v1_stability(
        seed in any::<[u8; 32]>(),
        preimage in prop::collection::vec(any::<u8>(), 0..=128),
        flip_idx in 0usize..ED25519_SIGNATURE_LEN,
        flip_mask in 1u8..=u8::MAX,
        seq in 1u64..10_000,
        after in prop::collection::vec("[a-f0-9]{4,12}", 0..=3),
    ) {
        let signing = SigningKey::from_bytes(&seed);
        let vk = signing.verifying_key().to_bytes();
        let sig = signing.sign(&preimage).to_bytes();

        // Signature presence succeeds on valid sig and fails on flipped byte.
        prop_assert!(verify_signature_presence(&vk, &preimage, &sig).is_ok());
        let mut bad_sig = sig;
        bad_sig[flip_idx] ^= flip_mask;
        prop_assert_eq!(
            verify_signature_presence(&vk, &preimage, &bad_sig),
            Err(BindingError::BadSignature)
        );

        // Unbound key fails with UnboundKey even with valid signature.
        let mut reg = BindingRegistry::new();
        let unbound_err = verify_bound_signature(&reg, "alice", &vk, &preimage, &sig);
        prop_assert_eq!(
            unbound_err,
            Err(BindingError::UnboundKey {
                key_fingerprint: key_fingerprint(&vk),
            })
        );
        if let Err(ref e) = unbound_err {
            prop_assert!(e.is_identity_failure());
            prop_assert_eq!(e.label(), "unbound_key");
        }

        // Key bound to bob fails with IdentityMismatch when alice is claimed.
        prop_assert!(reg.bind("bob", vk).is_ok());
        let mismatch_err = verify_bound_signature(&reg, "alice", &vk, &preimage, &sig);
        prop_assert_eq!(
            mismatch_err,
            Err(BindingError::IdentityMismatch {
                claimed: "alice".to_owned(),
                bound_to: "bob".to_owned(),
                key_fingerprint: key_fingerprint(&vk),
            })
        );

        // Bound to bob with valid signature succeeds; bad signature fails with BadSignature.
        let Ok(verified) = verify_bound_signature(&reg, "bob", &vk, &preimage, &sig) else {
            return Err(TestCaseError::fail("expected bound verification success"));
        };
        prop_assert_eq!(verified.identity, "bob");
        prop_assert_eq!(verified.key_fingerprint, key_fingerprint(&vk));
        prop_assert_eq!(
            verify_bound_signature(&reg, "bob", &vk, &preimage, &bad_sig),
            Err(BindingError::BadSignature)
        );

        // Legacy v1 preimage omits "after" iff empty and encodes deterministic JSON.
        let body_val = serde_json::json!({"ok": true});
        let legacy = LegacyBodyV1 {
            author: &verified.key_fingerprint,
            seq,
            prev: "",
            kind: "note",
            body: &body_val,
            after: &after,
        };
        let Ok(bytes) = legacy_preimage_v1(&legacy) else {
            return Err(TestCaseError::fail("legacy_preimage_v1 failed"));
        };
        let Ok(txt) = std::str::from_utf8(&bytes) else {
            return Err(TestCaseError::fail("non-utf8 json"));
        };
        prop_assert_eq!(txt.contains(""after""), !after.is_empty());
        prop_assert!(serde_json::from_str::<serde_json::Value>(txt).is_ok());
    }
}
