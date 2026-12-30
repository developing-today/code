//! ABI drift-audit boundary (`Refs #20792`, `Refs #20785`): this Rust
//! integration test exercises in-process `id-core` admission gate receipt
//! contracts (`pkgs/id/crates/id-core/src/admission_gate.rs`) with zero
//! `extern "C"`, `#[no_mangle]`, or `roc_fx_*` FFI exports; Roc host ABI
//! contracts remain governed by `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc`.
//!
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
const TENANT_A: &str = "tenant-a";
const TENANT_B: &str = "tenant-b";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn signed_env(
    domain: &str,
    signer: &str,
    k: &SigningKey,
    tenant: &str,
    payload: Vec<u8>,
) -> Envelope {
    let body = Body {
        domain: domain.to_string(),
        context: tenant.to_string(),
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

fn ctx(principal: &str, tenant: &str) -> AdmissionContext {
    AdmissionContext::new(principal, tenant, "admission:write").unwrap()
}

#[test]
fn admission_receipt_mirrors_envelope_and_context_fields_exactly() {
    let k = key(54);
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", k.verifying_key().to_bytes());
    let gate = AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    );

    let env = signed_env(DOMAIN, "alice", &k, TENANT_A, b"receipt-check".to_vec());
    let receipt = gate.admit(&env, &ctx("alice", TENANT_A)).unwrap();
    assert_eq!(receipt.envelope_id(), &env.id(RAW).unwrap());
    assert_eq!(receipt.payload_id(), &env.body.payload_id);
    assert_eq!(receipt.signer_id(), "alice");
    assert_eq!(receipt.tenant_scope(), TENANT_A);
    assert_eq!(receipt.payload_length(), env.body.payload_length);
}
