//! Offline-replay verification tests for `id_sync::federation::slices::b05_signer_binding`.
//!
//! Covers fail-closed signer identity binding, key rotation under one identity,
//! cross-identity impersonation rejection, retirement invalidation, deterministic
//! `legacy_preimage_v1` byte stability, and characterization of the unreachable
//! `UnknownIdentity` branch in `verify_bound_signature`.

#[path = "../src/federation/slices/b05_signer_binding.rs"]
mod b05_signer_binding;

use b05_signer_binding::{
    BindingError, BindingRegistry, LegacyBodyV1, key_fingerprint, legacy_preimage_v1,
    verify_bound_signature, verify_signature_presence,
};
use ed25519_dalek::{Signer as _, SigningKey};
use serde_json::json;

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(31).wrapping_add(11);
    bytes[1] = seed;
    bytes[31] = seed ^ 0x3C;
    SigningKey::from_bytes(&bytes)
}

#[test]
fn verify_bound_signature_rejects_unbound_and_impersonated_keys_before_crypto()
-> Result<(), Box<dyn std::error::Error>> {
    let alice_k1 = key_from_seed(1);
    let bob_k1 = key_from_seed(2);
    let unbound_k = key_from_seed(3);

    let mut reg = BindingRegistry::new();
    reg.bind("alice", alice_k1.verifying_key().to_bytes())?;
    reg.bind("bob", bob_k1.verifying_key().to_bytes())?;

    let preimage = b"id.sync.offline-replay.test-payload";

    // Valid signature under an unbound key fails as UnboundKey (identity failure).
    let unbound_sig = unbound_k.sign(preimage).to_bytes();
    assert!(
        verify_signature_presence(
            &unbound_k.verifying_key().to_bytes(),
            preimage,
            &unbound_sig
        )
        .is_ok()
    );
    let err = verify_bound_signature(
        &reg,
        "alice",
        &unbound_k.verifying_key().to_bytes(),
        preimage,
        &unbound_sig,
    );
    assert_eq!(
        err,
        Err(BindingError::UnboundKey {
            key_fingerprint: key_fingerprint(&unbound_k.verifying_key().to_bytes()),
        })
    );

    // Valid signature under Bob's key claiming Alice fails as IdentityMismatch.
    let bob_sig = bob_k1.sign(preimage).to_bytes();
    let mismatch = verify_bound_signature(
        &reg,
        "alice",
        &bob_k1.verifying_key().to_bytes(),
        preimage,
        &bob_sig,
    );
    assert_eq!(
        mismatch,
        Err(BindingError::IdentityMismatch {
            claimed: "alice".to_owned(),
            bound_to: "bob".to_owned(),
            key_fingerprint: key_fingerprint(&bob_k1.verifying_key().to_bytes()),
        })
    );

    // Bound key with tampered preimage fails as BadSignature (crypto failure).
    let alice_sig = alice_k1.sign(preimage).to_bytes();
    let bad_sig = verify_bound_signature(
        &reg,
        "alice",
        &alice_k1.verifying_key().to_bytes(),
        b"tampered-payload",
        &alice_sig,
    );
    assert_eq!(bad_sig, Err(BindingError::BadSignature));
    Ok(())
}

#[test]
fn registry_supports_key_rotation_blocks_rebinding_and_retires_cleanly()
-> Result<(), Box<dyn std::error::Error>> {
    let alice_k1 = key_from_seed(10);
    let alice_k2 = key_from_seed(11);
    let mut reg = BindingRegistry::new();

    reg.bind("alice", alice_k1.verifying_key().to_bytes())?;
    // Re-binding same (identity, key) is idempotent.
    reg.bind("alice", alice_k1.verifying_key().to_bytes())?;
    // Second key for rotation is permitted.
    reg.bind("alice", alice_k2.verifying_key().to_bytes())?;
    assert_eq!(reg.key_count_for("alice"), 2);

    // Binding Alice's key to Carol must be refused.
    assert!(matches!(
        reg.bind("carol", alice_k1.verifying_key().to_bytes()),
        Err(BindingError::IdentityMismatch { .. })
    ));

    let msg = b"rotation-message";
    let sig_k2 = alice_k2.sign(msg).to_bytes();
    let verified = verify_bound_signature(
        &reg,
        "alice",
        &alice_k2.verifying_key().to_bytes(),
        msg,
        &sig_k2,
    )?;
    assert_eq!(verified.identity, "alice");
    assert_eq!(
        verified.key_fingerprint,
        key_fingerprint(&alice_k2.verifying_key().to_bytes())
    );

    // Retiring Alice removes both keys and causes subsequent verification to fail closed.
    assert_eq!(reg.retire_identity("alice"), 2);
    assert!(
        verify_bound_signature(
            &reg,
            "alice",
            &alice_k2.verifying_key().to_bytes(),
            msg,
            &sig_k2,
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn legacy_preimage_v1_preserves_exact_field_order_and_omits_empty_after()
-> Result<(), Box<dyn std::error::Error>> {
    let payload = json!({"k": "v"});
    let no_after = LegacyBodyV1 {
        author: "deadbeef",
        seq: 1,
        prev: "",
        kind: "note",
        body: &payload,
        after: &[],
    };
    let bytes_no_after = legacy_preimage_v1(&no_after)?;
    assert_eq!(
        String::from_utf8(bytes_no_after)?,
        r#"{"author":"deadbeef","seq":1,"prev":"","kind":"note","body":{"k":"v"}}"#
    );

    let after_refs = vec!["h1".to_owned(), "h2".to_owned()];
    let with_after = LegacyBodyV1 {
        author: "deadbeef",
        seq: 2,
        prev: "h0",
        kind: "note",
        body: &payload,
        after: &after_refs,
    };
    let bytes_with_after = legacy_preimage_v1(&with_after)?;
    assert_eq!(
        String::from_utf8(bytes_with_after)?,
        r#"{"author":"deadbeef","seq":2,"prev":"h0","kind":"note","body":{"k":"v"},"after":["h1","h2"]}"#
    );
    Ok(())
}

#[test]
fn unknown_identity_with_unbound_key_currently_reports_unbound_key() {
    let reg = BindingRegistry::new();
    let k = key_from_seed(99);
    let msg = b"ghost";
    let sig = k.sign(msg).to_bytes();
    // Characterization: UnknownIdentity is currently unreachable because
    // identity_for(verifying_key) runs before checking claimed_identity membership.
    let err = verify_bound_signature(
        &reg,
        "never-registered",
        &k.verifying_key().to_bytes(),
        msg,
        &sig,
    );
    assert!(matches!(err, Err(BindingError::UnboundKey { .. })));
}
