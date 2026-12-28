//! Defensive offline-replay and signer-binding adversarial tests for
//! `id_sync::federation::slices::b05_signer_binding` (Refs #10208).
//!
//! Covers fail-closed unbound-key precedence over signature verification,
//! impersonation and silent key-rebinding rejection, overlapping key rotation
//! and retirement semantics, tampered/malformed bound signatures, and
//! byte-for-byte `legacy_preimage_v1` stability.

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, LegacyBodyV1, VerifiedIdentity, key_fingerprint,
    legacy_preimage_v1, verify_bound_signature, verify_signature_presence,
};
use serde_json::json;

fn make_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn empty_registry_and_unbound_key_fail_closed_before_signature_parsing() {
    let rogue_key = make_key(0x11);
    let rogue_pub = rogue_key.verifying_key().to_bytes();
    let preimage = b"id-sync/test-preimage/v1";
    let valid_sig = rogue_key.sign(preimage).to_bytes();

    // Signature presence alone passes for an unbound key (by design), proving
    // presence is not identity.
    assert_eq!(verify_signature_presence(&rogue_pub, preimage, &valid_sig), Ok(()));

    // Empty registry fails closed with UnboundKey even for a valid signature.
    let empty_registry = BindingRegistry::new();
    let err = verify_bound_signature(
        &empty_registry,
        "alice",
        &rogue_pub,
        preimage,
        &valid_sig,
    );
    assert_eq!(
        err,
        Err(BindingError::UnboundKey {
            key_fingerprint: key_fingerprint(&rogue_pub),
        })
    );
    if let Err(ref e) = err {
        assert!(e.is_identity_failure());
        assert_eq!(e.label(), "unbound_key");
    }

    // Even with garbage signature bytes, an unbound key must report UnboundKey
    // before signature parsing/verification runs.
    let garbage_sig = [0xFFu8; 64];
    assert_eq!(
        verify_bound_signature(&empty_registry, "alice", &rogue_pub, preimage, &garbage_sig),
        Err(BindingError::UnboundKey {
            key_fingerprint: key_fingerprint(&rogue_pub),
        })
    );
}

#[test]
fn impersonation_and_cross_identity_key_rebinding_are_refused() {
    let alice_key = make_key(0x21);
    let bob_key = make_key(0x22);
    let alice_pub = alice_key.verifying_key().to_bytes();
    let bob_pub = bob_key.verifying_key().to_bytes();

    let mut registry = BindingRegistry::new();
    assert_eq!(registry.bind("alice", alice_pub), Ok(()));
    assert_eq!(registry.bind("bob", bob_pub), Ok(()));

    // Re-binding the exact same (identity, key) pair is idempotent.
    assert_eq!(registry.bind("alice", alice_pub), Ok(()));
    assert_eq!(registry.len(), 2);

    // Binding Bob's key to Alice must be refused without overwriting Bob's binding.
    assert_eq!(
        registry.bind("alice", bob_pub),
        Err(BindingError::IdentityMismatch {
            claimed: "alice".to_owned(),
            bound_to: "bob".to_owned(),
            key_fingerprint: key_fingerprint(&bob_pub),
        })
    );
    assert_eq!(registry.identity_for(&bob_pub), Some("bob"));
    assert!(registry.is_bound("bob", &bob_pub));
    assert!(!registry.is_bound("alice", &bob_pub));

    // Bob signing validly while claiming to be Alice fails with IdentityMismatch,
    // never BadSignature.
    let preimage = b"claimed-by-alice-signed-by-bob";
    let bob_sig = bob_key.sign(preimage).to_bytes();
    let impersonation = verify_bound_signature(
        &registry,
        "alice",
        &bob_pub,
        preimage,
        &bob_sig,
    );
    assert_eq!(
        impersonation,
        Err(BindingError::IdentityMismatch {
            claimed: "alice".to_owned(),
            bound_to: "bob".to_owned(),
            key_fingerprint: key_fingerprint(&bob_pub),
        })
    );
    if let Err(ref e) = impersonation {
        assert!(e.is_identity_failure());
        assert_eq!(e.label(), "identity_mismatch");
    }

    // Even with a corrupted signature, IdentityMismatch still takes precedence.
    let corrupted_sig = [0x00u8; 64];
    assert_eq!(
        verify_bound_signature(&registry, "alice", &bob_pub, preimage, &corrupted_sig),
        Err(BindingError::IdentityMismatch {
            claimed: "alice".to_owned(),
            bound_to: "bob".to_owned(),
            key_fingerprint: key_fingerprint(&bob_pub),
        })
    );
}

#[test]
fn overlapping_key_rotation_and_retirement_preserve_attribution_and_revoke_all_keys() {
    let alice_gen1 = make_key(0x31);
    let alice_gen2 = make_key(0x32);
    let bob_key = make_key(0x33);

    let pub1 = alice_gen1.verifying_key().to_bytes();
    let pub2 = alice_gen2.verifying_key().to_bytes();
    let bob_pub = bob_key.verifying_key().to_bytes();

    let mut registry = BindingRegistry::new();
    assert_eq!(registry.bind("alice", pub1), Ok(()));
    assert_eq!(registry.bind("alice", pub2), Ok(()));
    assert_eq!(registry.bind("bob", bob_pub), Ok(()));
    assert_eq!(registry.key_count_for("alice"), 2);
    assert_eq!(registry.distinct_identity_count(), 2);

    let preimage = b"rotation-overlap-payload";
    let sig1 = alice_gen1.sign(preimage).to_bytes();
    let sig2 = alice_gen2.sign(preimage).to_bytes();

    // Both overlapping keys verify and preserve distinct key fingerprints.
    assert_eq!(
        verify_bound_signature(&registry, "alice", &pub1, preimage, &sig1),
        Ok(VerifiedIdentity {
            identity: "alice".to_owned(),
            key_fingerprint: key_fingerprint(&pub1),
        })
    );
    assert_eq!(
        verify_bound_signature(&registry, "alice", &pub2, preimage, &sig2),
        Ok(VerifiedIdentity {
            identity: "alice".to_owned(),
            key_fingerprint: key_fingerprint(&pub2),
        })
    );

    // Retiring Alice removes both generations and immediately invalidates both keys,
    // without touching Bob's binding.
    assert_eq!(registry.retire_identity("alice"), 2);
    assert_eq!(registry.retire_identity("alice"), 0);
    assert!(!registry.has_identity("alice"));
    assert_eq!(registry.key_count_for("alice"), 0);
    assert!(registry.has_identity("bob"));

    assert_eq!(
        verify_bound_signature(&registry, "alice", &pub1, preimage, &sig1),
        Err(BindingError::UnboundKey {
            key_fingerprint: key_fingerprint(&pub1),
        })
    );
    assert_eq!(
        verify_bound_signature(&registry, "alice", &pub2, preimage, &sig2),
        Err(BindingError::UnboundKey {
            key_fingerprint: key_fingerprint(&pub2),
        })
    );

    let bob_sig = bob_key.sign(preimage).to_bytes();
    assert_eq!(
        verify_bound_signature(&registry, "bob", &bob_pub, preimage, &bob_sig),
        Ok(VerifiedIdentity {
            identity: "bob".to_owned(),
            key_fingerprint: key_fingerprint(&bob_pub),
        })
    );
}

#[test]
fn bound_signature_tampering_and_preimage_mutation_return_bad_signature() {
    let alice_key = make_key(0x41);
    let alice_pub = alice_key.verifying_key().to_bytes();

    let mut registry = BindingRegistry::new();
    assert_eq!(registry.bind("alice", alice_pub), Ok(()));

    let preimage = b"canonical-signed-bytes";
    let sig = alice_key.sign(preimage).to_bytes();

    // Flipping a single signature bit fails with BadSignature.
    let mut flipped_sig = sig;
    flipped_sig[0] ^= 0x01;
    let err_sig = verify_bound_signature(&registry, "alice", &alice_pub, preimage, &flipped_sig);
    assert_eq!(err_sig, Err(BindingError::BadSignature));
    if let Err(ref e) = err_sig {
        assert!(!e.is_identity_failure());
        assert_eq!(e.label(), "bad_signature");
    }

    // Mutating one byte of the preimage fails with BadSignature.
    let err_msg = verify_bound_signature(
        &registry,
        "alice",
        &alice_pub,
        b"canonical-signed-bytez",
        &sig,
    );
    assert_eq!(err_msg, Err(BindingError::BadSignature));
}

#[test]
fn legacy_preimage_v1_pins_exact_wire_bytes_and_detects_field_drift() {
    let alice_key = make_key(0x51);
    let alice_pub = alice_key.verifying_key().to_bytes();
    let author_hex = key_fingerprint(&alice_pub);

    let mut registry = BindingRegistry::new();
    assert_eq!(registry.bind(&author_hex, alice_pub), Ok(()));

    let body_val = json!({"text": "hello"});
    let empty_after: Vec<String> = Vec::new();
    let v1_no_after = LegacyBodyV1 {
        author: &author_hex,
        seq: 1,
        prev: "",
        kind: "note.create",
        body: &body_val,
        after: &empty_after,
    };
    let bytes_no_after = legacy_preimage_v1(&v1_no_after);
    assert!(bytes_no_after.is_ok());
    if let Ok(preimage) = bytes_no_after {
        let expected = format!(
            "{{\"author\":\"{author_hex}\",\"seq\":1,\"prev\":\"\",\"kind\":\"note.create\",\"body\":{{\"text\":\"hello\"}}}}"
        );
        assert_eq!(preimage, expected.as_bytes());

        // Signed legacy preimage verifies under bound identity.
        let sig = alice_key.sign(&preimage).to_bytes();
        assert_eq!(
            verify_bound_signature(&registry, &author_hex, &alice_pub, &preimage, &sig),
            Ok(VerifiedIdentity {
                identity: author_hex.clone(),
                key_fingerprint: author_hex.clone(),
            })
        );

        // Changing seq from 1 to 2 produces a different preimage that fails verification.
        let v1_seq2 = LegacyBodyV1 {
            author: &author_hex,
            seq: 2,
            prev: "",
            kind: "note.create",
            body: &body_val,
            after: &empty_after,
        };
        if let Ok(tampered_preimage) = legacy_preimage_v1(&v1_seq2) {
            assert_ne!(tampered_preimage, preimage);
            assert_eq!(
                verify_bound_signature(
                    &registry,
                    &author_hex,
                    &alice_pub,
                    &tampered_preimage,
                    &sig,
                ),
                Err(BindingError::BadSignature)
            );
        }
    }

    // Non-empty `after` frontier is serialized explicitly after `body`.
    let after_vec = vec!["abc123".to_owned()];
    let v1_with_after = LegacyBodyV1 {
        author: &author_hex,
        seq: 2,
        prev: "prevhash",
        kind: "note.edit",
        body: &body_val,
        after: &after_vec,
    };
    if let Ok(preimage_after) = legacy_preimage_v1(&v1_with_after) {
        let expected_after = format!(
            "{{\"author\":\"{author_hex}\",\"seq\":2,\"prev\":\"prevhash\",\"kind\":\"note.edit\",\"body\":{{\"text\":\"hello\"}},\"after\":[\"abc123\"]}}"
        );
        assert_eq!(preimage_after, expected_after.as_bytes());
    }
}
