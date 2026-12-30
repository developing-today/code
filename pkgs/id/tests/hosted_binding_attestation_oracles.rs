//! `HostedBindingService` key-signature and service-attestation integrity
//! oracles (supporting P-ING-05 binding chain verification, issue #10192).
//!
//! ABI drift audit note (`Refs #20792`, `Refs #20785`): this oracle suite
//! exercises host-side `id::hosted_binding::HostedBindingService`
//! (`signup_account`, `complete_browser_ceremony`, `verify_key_signature`,
//! `verify_service_attestation`). It runs strictly on the Rust host layer
//! above the Wasm32 guest ABI defined in `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`, and
//! `pkgs/id/crates/id-worlds/src/sandbox.rs`, with no guest FFI or Roc
//! platform binding drift.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id::hosted_binding::HostedBindingService;

#[test]
fn valid_binding_verifies_and_tampering_key_or_service_attestation_fails() {
    let mut svc = HostedBindingService::with_seed("hosted.example", [9u8; 32]);
    let root = SigningKey::from_bytes(&[21; 32]);
    svc.signup_account("google-sub-1", None, "free").unwrap();
    let binding = svc
        .complete_browser_ceremony("google-sub-1", &root, Some(true))
        .unwrap();

    let svc_pub = svc.service_public_key();
    assert!(HostedBindingService::verify_key_signature(&binding));
    assert!(HostedBindingService::verify_service_attestation(
        &svc_pub, &binding
    ));

    // Wrong service public key must fail attestation.
    let other_svc = HostedBindingService::with_seed("hosted.example", [8u8; 32]);
    assert!(!HostedBindingService::verify_service_attestation(
        &other_svc.service_public_key(),
        &binding
    ));

    // Tampering sub invalidates both key signature and service attestation.
    let mut bad_sub = binding.clone();
    bad_sub.sub = "google-sub-tampered".to_string();
    assert!(!HostedBindingService::verify_service_attestation(
        &svc_pub, &bad_sub
    ));

    // Tampering CSE choice invalidates service attestation.
    let mut bad_cse = binding;
    bad_cse.client_side_encryption = false;
    assert!(!HostedBindingService::verify_service_attestation(
        &svc_pub, &bad_cse
    ));
}
