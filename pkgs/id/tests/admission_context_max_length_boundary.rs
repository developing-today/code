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

use id_core::admission_gate::MAX_CONTEXT_BYTES;

#[test]
fn admission_context_enforces_max_context_bytes_boundary() {
    let exact = "a".repeat(MAX_CONTEXT_BYTES);
    let over = "a".repeat(MAX_CONTEXT_BYTES + 1);

    assert!(AdmissionContext::new(&exact, TENANT_A, "write").is_ok());
    assert!(AdmissionContext::new("alice", &exact, "write").is_ok());
    assert!(AdmissionContext::new("alice", TENANT_A, &exact).is_ok());

    assert!(matches!(
        AdmissionContext::new(&over, TENANT_A, "write"),
        Err(AdmissionRejection::InvalidContext { .. })
    ));
    assert!(matches!(
        AdmissionContext::new("alice", &over, "write"),
        Err(AdmissionRejection::InvalidContext { .. })
    ));
    assert!(matches!(
        AdmissionContext::new("alice", TENANT_A, &over),
        Err(AdmissionRejection::InvalidContext { .. })
    ));
}
