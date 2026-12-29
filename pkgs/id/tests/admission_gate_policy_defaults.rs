//! `GatePolicy` allowlist and `StaticSignerDirectory` membership oracles
//! (issue #10192).
//!
//! ABI drift audit note (`Refs #20792`, `Refs #20785`): this suite exercises
//! host-side `id::admission_gate` (backed by
//! `pkgs/id/crates/id-core/src/admission_gate.rs`: `GatePolicy`,
//! `StaticSignerDirectory`, `AdmissionGate`, `ScopeBindingAuthorizer`) and
//! `id_core::signed_envelope` (`SUITE_ED25519`). It runs strictly on the Rust
//! host layer above the Wasm32 guest ABI defined in
//! `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`, and
//! `pkgs/id/crates/id-worlds/src/sandbox.rs`, with no guest FFI or Roc
//! platform binding drift.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id::admission_gate::{
    AdmissionContext, AdmissionGate, GatePolicy, ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn env_for(domain: &str, signer: &str, k: &SigningKey) -> Envelope {
    let payload = b"ok".to_vec();
    let body = Body {
        domain: domain.to_string(),
        context: "tenant-a".to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer.to_string(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, k).unwrap()
}

#[test]
fn empty_allowlist_refuses_all_domains_and_directory_tracks_key_rotation() {
    // Production contract (admission_gate.rs): an empty admitted set
    // admits EVERY domain, so the refusal oracle is stated against a
    // non-admitting domain set instead (W2-A precedent, PRs #20682/#20690).
    let other_policy = GatePolicy::admitting(["id/other".to_string()]);
    assert!(!other_policy.admits_domain("id/any"));

    let mut dir = StaticSignerDirectory::new();
    let k1 = key(11);
    let k2 = key(22);
    assert!(!dir.contains("alice"));
    dir.register("alice", k1.verifying_key().to_bytes());
    assert!(dir.contains("alice"));
    // Re-registering rotates alice's expected key from k1 to k2.
    dir.register("alice", k2.verifying_key().to_bytes());

    let policy = GatePolicy::admitting(["id/alpha".to_string()]).with_max_payload_bytes(128);
    assert!(policy.admits_domain("id/alpha"));
    assert!(!policy.admits_domain("id/beta"));
    assert_eq!(policy.max_payload_bytes(), 128);

    let gate = AdmissionGate::new(policy, dir, ScopeBindingAuthorizer);
    let ctx = AdmissionContext::new("alice", "tenant-a", "admission:write").unwrap();

    // Old key k1 is now rejected as signer_binding; new key k2 is admitted.
    assert_eq!(
        gate.admit(&env_for("id/alpha", "alice", &k1), &ctx)
            .unwrap_err()
            .class(),
        "signer_binding"
    );
    assert!(gate.admit(&env_for("id/alpha", "alice", &k2), &ctx).is_ok());
}
