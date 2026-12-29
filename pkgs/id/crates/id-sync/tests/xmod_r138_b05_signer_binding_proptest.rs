//! Property-based audit suite for `id-sync` slice B05 (`b05_signer_binding`).
//!
//! Verifies `BindingRegistry` key exclusivity, idempotence, and identity retirement;
//! two-part `verify_bound_signature` ordering (identity/binding checked before
//! cryptography); and `legacy_preimage_v1` deterministic JSON serialization and
//! `after`-field omission (Refs #10208, #4406).

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, LegacyBodyV1, VerifiedIdentity, key_fingerprint,
    legacy_preimage_v1, verify_bound_signature, verify_signature_presence,
};
use proptest::prelude::*;

fn tagged_signing_key(tag: u8, mut seed: [u8; 32]) -> SigningKey {
    seed[0] = tag;
    SigningKey::from_bytes(&seed)
}

proptest! {
    #[test]
    fn prop_binding_registry_exclusivity_idempotence_and_retirement(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        seed_c in any::<[u8; 32]>(),
    ) {
        let mut k_a = seed_a;
        k_a[0] = 0x01;
        let mut k_b = seed_b;
        k_b[0] = 0x02;
        let mut k_c = seed_c;
        k_c[0] = 0x03;

        let mut reg = BindingRegistry::new();
        prop_assert!(reg.is_empty());
        prop_assert_eq!(reg.bind("alice", k_a), Ok(()));
        prop_assert_eq!(reg.bind("alice", k_b), Ok(()));
        prop_assert_eq!(reg.bind("bob", k_c), Ok(()));

        // Re-binding an existing pair is idempotent.
        prop_assert_eq!(reg.bind("alice", k_a), Ok(()));
        prop_assert_eq!(reg.len(), 3);
        prop_assert_eq!(reg.key_count_for("alice"), 2);
        prop_assert_eq!(reg.key_count_for("bob"), 1);
        prop_assert_eq!(reg.distinct_identity_count(), 2);
        prop_assert_eq!(reg.identity_for(&k_a), Some("alice"));
        prop_assert!(reg.is_bound("alice", &k_b));

        // Binding an already-bound key to a different identity is refused.
        prop_assert_eq!(
            reg.bind("bob", k_a),
            Err(BindingError::IdentityMismatch {
                claimed: "bob".to_owned(),
                bound_to: "alice".to_owned(),
                key_fingerprint: key_fingerprint(&k_a),
            })
        );

        // Retiring alice removes both of her keys and frees k_a for a new identity.
        prop_assert_eq!(reg.retire_identity("alice"), 2);
        prop_assert!(!reg.has_identity("alice"));
        prop_assert_eq!(reg.len(), 1);
        prop_assert_eq!(reg.distinct_identity_count(), 1);
        prop_assert_eq!(reg.bind("carol", k_a), Ok(()));
        prop_assert_eq!(reg.identity_for(&k_a), Some("carol"));
    }

    #[test]
    fn prop_verify_bound_signature_enforces_identity_before_crypto(
        seed_alice in any::<[u8; 32]>(),
        seed_bob in any::<[u8; 32]>(),
        seed_unbound in any::<[u8; 32]>(),
        preimage in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let sk_alice = tagged_signing_key(0x10, seed_alice);
        let sk_bob = tagged_signing_key(0x20, seed_bob);
        let sk_unbound = tagged_signing_key(0x30, seed_unbound);

        let pk_alice = sk_alice.verifying_key().to_bytes();
        let pk_bob = sk_bob.verifying_key().to_bytes();
        let pk_unbound = sk_unbound.verifying_key().to_bytes();

        let sig_alice = sk_alice.sign(&preimage).to_bytes();
        let sig_bob = sk_bob.sign(&preimage).to_bytes();
        let sig_unbound = sk_unbound.sign(&preimage).to_bytes();

        let mut reg = BindingRegistry::new();
        prop_assert_eq!(reg.bind("alice", pk_alice), Ok(()));
        prop_assert_eq!(reg.bind("bob", pk_bob), Ok(()));

        // Bound key + matching identity + valid signature succeeds.
        prop_assert_eq!(
            verify_bound_signature(&reg, "alice", &pk_alice, &preimage, &sig_alice),
            Ok(VerifiedIdentity {
                identity: "alice".to_owned(),
                key_fingerprint: key_fingerprint(&pk_alice),
            })
        );

        // Unbound key passes raw signature presence but fails identity binding.
        prop_assert_eq!(
            verify_signature_presence(&pk_unbound, &preimage, &sig_unbound),
            Ok(())
        );
        let unbound_err = verify_bound_signature(&reg, "alice", &pk_unbound, &preimage, &sig_unbound);
        prop_assert_eq!(
            unbound_err.as_ref().err(),
            Some(&BindingError::UnboundKey {
                key_fingerprint: key_fingerprint(&pk_unbound),
            })
        );
        if let Err(err) = unbound_err {
            prop_assert!(err.is_identity_failure());
        }

        // Bob's key claiming Alice fails with IdentityMismatch even with a corrupted signature.
        let mut corrupt_bob_sig = sig_bob;
        corrupt_bob_sig[0] ^= 0xFF;
        let mismatch = verify_bound_signature(&reg, "alice", &pk_bob, &preimage, &corrupt_bob_sig);
        prop_assert_eq!(
            mismatch.as_ref().err(),
            Some(&BindingError::IdentityMismatch {
                claimed: "alice".to_owned(),
                bound_to: "bob".to_owned(),
                key_fingerprint: key_fingerprint(&pk_bob),
            })
        );
        if let Err(err) = mismatch {
            prop_assert!(err.is_identity_failure());
        }

        // Bound key + matching identity + corrupted signature fails with BadSignature (non-identity).
        let mut bad_alice_sig = sig_alice;
        bad_alice_sig[0] ^= 0x01;
        let crypto_err = verify_bound_signature(&reg, "alice", &pk_alice, &preimage, &bad_alice_sig);
        prop_assert_eq!(crypto_err.as_ref().err(), Some(&BindingError::BadSignature));
        if let Err(err) = crypto_err {
            prop_assert!(!err.is_identity_failure());
        }
    }

    #[test]
    fn prop_legacy_preimage_v1_determinism_and_after_omission(
        author_key in any::<[u8; 32]>(),
        seq in 1u64..100_000,
        prev in "[0-9a-f]{0,16}",
        kind in "[a-z_]{1,12}",
        val in any::<i64>(),
        after in prop::collection::vec("[0-9a-f]{4,12}", 0..4),
    ) {
        let author = key_fingerprint(&author_key);
        let body_val = serde_json::json!({ "v": val });
        let legacy = LegacyBodyV1 {
            author: &author,
            seq,
            prev: &prev,
            kind: &kind,
            body: &body_val,
            after: &after,
        };

        let bytes_1 = legacy_preimage_v1(&legacy)
            .map_err(|e| TestCaseError::fail(format!("encode 1 failed: {e}")))?;
        let bytes_2 = legacy_preimage_v1(&legacy)
            .map_err(|e| TestCaseError::fail(format!("encode 2 failed: {e}")))?;
        prop_assert_eq!(bytes_1.clone(), bytes_2);

        let text = String::from_utf8(bytes_1)
            .map_err(|e| TestCaseError::fail(format!("non-utf8 json: {e}")))?;
        prop_assert!(text.starts_with("{\"author\":\""), "legacy preimage must start with the author field");
        prop_assert_eq!(text.contains("\"after\":"), !after.is_empty());
    }
}
