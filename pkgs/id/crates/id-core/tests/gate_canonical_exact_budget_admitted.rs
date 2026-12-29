//! Exact payload budget boundary oracle for `AdmissionGate::admit_canonical` (#10192).
//!
//! ABI boundary note (Refs #20792, #20785): Host-side Rust integration test
//! exercising `id_core::admission_gate::AdmissionGate::admit_canonical`
//! payload budget boundaries. Exposes no `extern "C"` FFI symbols or Wasm32
//! guest ABI shims; operates strictly above
//! `pkgs/id/examples/roc-world/ABI.md` and
//! `pkgs/id/examples/roc-world/platform.roc`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionRejection, GatePolicy, ScopeBindingAuthorizer,
    StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/atlas";
const OTHER_DOMAIN: &str = "id/other";
const TENANT_A: &str = "tenant-a";
const TENANT_B: &str = "tenant-b";

#[allow(dead_code)]
fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[allow(dead_code)]
fn envelope(
    domain: &str,
    signer: &str,
    k: &SigningKey,
    tenant: &str,
    payload: Vec<u8>,
) -> Envelope {
    let body = Body {
        domain: domain.to_owned(),
        context: tenant.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer.to_owned(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, k).unwrap()
}

#[allow(dead_code)]
fn ctx(principal: &str, tenant: &str) -> AdmissionContext {
    AdmissionContext::new(principal, tenant, "admission:write").unwrap()
}

#[allow(dead_code)]
fn dir_alice() -> StaticSignerDirectory {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    dir
}

#[test]
fn payload_at_exact_budget_boundary_is_admitted() {
    let gate = AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_owned()]).with_max_payload_bytes(8),
        dir_alice(),
        ScopeBindingAuthorizer,
    );
    let env = envelope(DOMAIN, "alice", &key(11), TENANT_A, vec![b'x'; 8]);
    let wire = env.canonical_bytes().unwrap();

    let receipt = gate
        .admit_canonical(&wire, &ctx("alice", TENANT_A))
        .unwrap();
    assert_eq!(receipt.payload_length(), 8);
}
