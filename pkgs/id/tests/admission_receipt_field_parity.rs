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
fn admit_and_admit_canonical_produce_identical_receipt_fields() {
    let alice = key(11);
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", alice.verifying_key().to_bytes());
    let gate = AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    );

    let env = signed_env(DOMAIN, "alice", &alice, TENANT_A, b"parity-check".to_vec());
    let wire = env.canonical_bytes().unwrap();

    let r_direct = gate.admit(&env, &ctx("alice", TENANT_A)).unwrap();
    let r_wire = gate
        .admit_canonical(&wire, &ctx("alice", TENANT_A))
        .unwrap();

    assert_eq!(r_direct.envelope_id(), r_wire.envelope_id());
    assert_eq!(r_direct.signer_id(), r_wire.signer_id());
    assert_eq!(r_direct.tenant_scope(), r_wire.tenant_scope());
    assert_eq!(r_direct.signer_id(), "alice");
    assert_eq!(r_direct.tenant_scope(), TENANT_A);
}
