//! Adversarial edge-case oracles for `id_core::admission_gate::AdmissionGate`
//! (issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id::admission_gate::{
    AdmissionContext, AdmissionGate, GatePolicy, ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN_A: &str = "id/gate-edge/a";
const DOMAIN_B: &str = "id/gate-edge/b";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn signed(domain: &str, signer: &str, k: &SigningKey, tenant: &str, payload: &[u8]) -> Envelope {
    let body = Body {
        domain: domain.to_string(),
        context: tenant.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer.to_string(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload.to_vec(), k).unwrap()
}

fn gate(max_bytes: u64) -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    dir.register("bob", key(22).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([DOMAIN_A.to_string(), DOMAIN_B.to_string()])
            .with_max_payload_bytes(max_bytes),
        dir,
        ScopeBindingAuthorizer,
    )
}

#[test]
fn context_rejects_empty_fields() {
    assert!(AdmissionContext::new("", "tenant-a", "write").is_err());
    assert!(AdmissionContext::new("alice", "", "write").is_err());
    assert!(AdmissionContext::new("alice", "tenant-a", "").is_err());
}

#[test]
fn payload_size_limit_and_domain_allowlist_are_enforced() {
    let g = gate(16);
    let alice = key(11);
    let ctx = AdmissionContext::new("alice", "tenant-a", "admission:write").unwrap();

    // Exact boundary (16 bytes) is admitted.
    let ok_env = signed(DOMAIN_A, "alice", &alice, "tenant-a", &[1u8; 16]);
    let receipt = g.admit(&ok_env, &ctx).unwrap();
    assert_eq!(receipt.payload_length(), 16);
    assert_eq!(receipt.signer_id(), "alice");
    assert_eq!(receipt.tenant_scope(), "tenant-a");

    // 17 bytes exceeds max_payload_bytes -> policy refusal.
    let big_env = signed(DOMAIN_A, "alice", &alice, "tenant-a", &[1u8; 17]);
    assert_eq!(g.admit(&big_env, &ctx).unwrap_err().class(), "policy");

    // Unlisted domain -> policy refusal.
    let foreign = signed("id/gate-edge/other", "alice", &alice, "tenant-a", b"ok");
    assert_eq!(g.admit(&foreign, &ctx).unwrap_err().class(), "policy");

    // Second allowlisted domain succeeds, and admit_canonical matches admit.
    let ok_b = signed(DOMAIN_B, "alice", &alice, "tenant-a", b"");
    let canonical = ok_b.canonical_bytes().unwrap();
    let r1 = g.admit(&ok_b, &ctx).unwrap();
    let r2 = g.admit_canonical(&canonical, &ctx).unwrap();
    assert_eq!(r1.envelope_id(), r2.envelope_id());
    assert_eq!(r1.payload_id(), r2.payload_id());
}

#[test]
fn signer_key_spoofing_and_principal_mismatch_are_refused() {
    let g = gate(64);
    let alice = key(11);
    let bob = key(22);
    let ctx_alice = AdmissionContext::new("alice", "tenant-a", "admission:write").unwrap();
    let ctx_bob = AdmissionContext::new("bob", "tenant-a", "admission:write").unwrap();

    // Envelope claims signer_id "alice" but is signed with bob's key.
    let spoofed = signed(DOMAIN_A, "alice", &bob, "tenant-a", b"hi");
    assert_eq!(
        g.admit(&spoofed, &ctx_alice).unwrap_err().class(),
        "signer_binding"
    );

    // Valid alice envelope presented under bob's authenticated context.
    let alice_env = signed(DOMAIN_A, "alice", &alice, "tenant-a", b"hi");
    assert_eq!(
        g.admit(&alice_env, &ctx_bob).unwrap_err().class(),
        "signer_binding"
    );
}
