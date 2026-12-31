//! Defensive offline-replay verification tests for `id_sync::federation::slices::b05_signer_binding` (#10208).
//!
//! Covers fail-closed empty registries, idempotent re-binding vs. cross-identity
//! key-hijack refusal, binding-before-signature precedence (`UnboundKey` and
//! `IdentityMismatch` even for cryptographically valid signatures), multi-key
//! rotation and `retire_identity` revocation, strict Ed25519 signature checks,
//! and byte-stable `legacy_preimage_v1` serialization.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, LegacyBodyV1, VerifiedIdentity, key_fingerprint,
    legacy_preimage_v1, verify_bound_signature, verify_signature_presence,
};

fn sk(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn empty_registry_fails_closed_even_for_valid_signature() {
    let key = sk(0x11);
    let vk = key.verifying_key().to_bytes();
    let msg = b"federation-artifact";
    let sig = key.sign(msg).to_bytes();

    // Presence alone succeeds, demonstrating why binding is required.
    assert_eq!(verify_signature_presence(&vk, msg, &sig), Ok(()));

    // Empty registry rejects with UnboundKey (an identity failure, not BadSignature).
    let reg = BindingRegistry::new();
    assert!(reg.is_empty());
    let err = verify_bound_signature(&reg, "alice", &vk, msg, &sig).expect_err("unbound key");
    assert_eq!(
        err,
        BindingError::UnboundKey {
            key_fingerprint: key_fingerprint(&vk),
        }
    );
    assert!(err.is_identity_failure());
    assert_eq!(err.label(), "unbound_key");
}

#[test]
fn bind_is_idempotent_for_same_identity_and_refuses_cross_identity_hijack() {
    let key = sk(0x22);
    let vk = key.verifying_key().to_bytes();
    let mut reg = BindingRegistry::new();

    assert_eq!(reg.bind("alice", vk), Ok(()));
    assert_eq!(reg.bind("alice", vk), Ok(()));
    assert_eq!(reg.len(), 1);
    assert_eq!(reg.identity_for(&vk), Some("alice"));
    assert!(reg.is_bound("alice", &vk));
    assert!(!reg.is_bound("bob", &vk));

    // Attempting to re-bind alice's key to bob fails with IdentityMismatch and leaves registry intact.
    assert_eq!(
        reg.bind("bob", vk),
        Err(BindingError::IdentityMismatch {
            claimed: "bob".to_owned(),
            bound_to: "alice".to_owned(),
            key_fingerprint: key_fingerprint(&vk),
        })
    );
    assert_eq!(reg.len(), 1);
    assert_eq!(reg.distinct_identity_count(), 1);
    assert_eq!(reg.identity_for(&vk), Some("alice"));
}

#[test]
fn impersonation_and_unbound_key_fail_before_signature_check() {
    let alice_key = sk(0x31);
    let alice_vk = alice_key.verifying_key().to_bytes();
    let msg = b"signed-payload";
    let valid_sig = alice_key.sign(msg).to_bytes();
    let bogus_sig = [0xFF; 64];

    let mut reg = BindingRegistry::new();
    reg.bind("alice", alice_vk).expect("bind alice");

    // Claiming bob with alice's key fails IdentityMismatch even with a bogus signature (binding-first).
    let err = verify_bound_signature(&reg, "bob", &alice_vk, msg, &bogus_sig)
        .expect_err("impersonation rejected");
    assert_eq!(
        err,
        BindingError::IdentityMismatch {
            claimed: "bob".to_owned(),
            bound_to: "alice".to_owned(),
            key_fingerprint: key_fingerprint(&alice_vk),
        }
    );
    assert!(err.is_identity_failure());
    assert_eq!(err.label(), "identity_mismatch");

    // Valid signature under alice's bound key succeeds with matching VerifiedIdentity.
    assert_eq!(
        verify_bound_signature(&reg, "alice", &alice_vk, msg, &valid_sig),
        Ok(VerifiedIdentity {
            identity: "alice".to_owned(),
            key_fingerprint: key_fingerprint(&alice_vk),
        })
    );
}

#[test]
fn multi_key_rotation_and_retire_identity_revocation() {
    let old_key = sk(0x41);
    let new_key = sk(0x42);
    let old_vk = old_key.verifying_key().to_bytes();
    let new_vk = new_key.verifying_key().to_bytes();
    let msg = b"rotated-event";

    let mut reg = BindingRegistry::new();
    reg.bind("alice", old_vk).expect("bind old key");
    reg.bind("alice", new_vk).expect("bind new key");
    assert_eq!(reg.key_count_for("alice"), 2);
    assert!(reg.has_identity("alice"));

    // Both overlapping keys verify and attribute to distinct key fingerprints.
    let v_old = verify_bound_signature(&reg, "alice", &old_vk, msg, &old_key.sign(msg).to_bytes())
        .expect("old key verifies");
    let v_new = verify_bound_signature(&reg, "alice", &new_vk, msg, &new_key.sign(msg).to_bytes())
        .expect("new key verifies");
    assert_ne!(v_old.key_fingerprint, v_new.key_fingerprint);

    // Retiring alice removes both keys and causes subsequent checks to fail closed.
    assert_eq!(reg.retire_identity("alice"), 2);
    assert_eq!(reg.key_count_for("alice"), 0);
    assert!(!reg.has_identity("alice"));
    assert_eq!(
        verify_bound_signature(&reg, "alice", &new_vk, msg, &new_key.sign(msg).to_bytes()),
        Err(BindingError::UnboundKey {
            key_fingerprint: key_fingerprint(&new_vk),
        })
    );
}

#[test]
fn tampered_preimage_or_signature_fails_with_bad_signature() {
    let key = sk(0x51);
    let vk = key.verifying_key().to_bytes();
    let sig = key.sign(b"original").to_bytes();

    let mut reg = BindingRegistry::new();
    reg.bind("alice", vk).expect("bind");

    let err = verify_bound_signature(&reg, "alice", &vk, b"tampered", &sig)
        .expect_err("tampered preimage rejected");
    assert_eq!(err, BindingError::BadSignature);
    assert!(!err.is_identity_failure());
    assert_eq!(err.label(), "bad_signature");
}

#[test]
fn legacy_preimage_v1_preserves_exact_field_order_and_omits_empty_after() {
    let body_json = serde_json::json!({"note": "hello"});
    let without_after = legacy_preimage_v1(&LegacyBodyV1 {
        author: "abcd",
        seq: 1,
        prev: "",
        kind: "note",
        body: &body_json,
        after: &[],
    })
    .expect("serialize legacy preimage without after");
    assert_eq!(
        String::from_utf8(without_after).expect("utf8"),
        r#"{"author":"abcd","seq":1,"prev":"","kind":"note","body":{"note":"hello"}}"#
    );

    let after = vec!["h1".to_owned(), "h2".to_owned()];
    let with_after = legacy_preimage_v1(&LegacyBodyV1 {
        author: "abcd",
        seq: 2,
        prev: "h0",
        kind: "note",
        body: &body_json,
        after: &after,
    })
    .expect("serialize legacy preimage with after");
    assert_eq!(
        String::from_utf8(with_after).expect("utf8"),
        r#"{"author":"abcd","seq":2,"prev":"h0","kind":"note","body":{"note":"hello"},"after":["h1","h2"]}"#
    );
}
