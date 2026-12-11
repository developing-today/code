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
fn rotated_signer_key_refuses_envelope_signed_with_stale_key() {
    let old_key = key(11);
    let new_key = key(44);
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", new_key.verifying_key().to_bytes());
    let gate = AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    );

    let stale_env = signed_env(DOMAIN, "alice", &old_key, TENANT_A, b"hello".to_vec());
    let err = gate.admit(&stale_env, &ctx("alice", TENANT_A)).unwrap_err();
    assert!(matches!(err, AdmissionRejection::SignerBinding { .. }));

    let fresh_env = signed_env(DOMAIN, "alice", &new_key, TENANT_A, b"hello".to_vec());
    let receipt = gate.admit(&fresh_env, &ctx("alice", TENANT_A)).unwrap();
    assert_eq!(receipt.signer_id(), "alice");
}
