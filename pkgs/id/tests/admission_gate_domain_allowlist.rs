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
fn gate_policy_domain_allowlist_is_exact_and_case_sensitive() {
    // Production contract (id-core GatePolicy::admitting): an empty
    // domain set admits EVERY domain, so the non-admitting oracle is an
    // allowlist that excludes DOMAIN (integrator fix, W2-A precedent).
    let excluding = GatePolicy::admitting(["id/deny-all/no-domain-admitted".to_string()]);
    assert!(!excluding.admits_domain(DOMAIN));

    let multi = GatePolicy::admitting(["id/alpha".to_string(), "id/beta".to_string()]);
    assert!(multi.admits_domain("id/alpha"));
    assert!(multi.admits_domain("id/beta"));
    assert!(!multi.admits_domain("ID/ALPHA"));
    assert!(!multi.admits_domain("id/gamma"));

    let alice = key(11);
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", alice.verifying_key().to_bytes());
    let gate = AdmissionGate::new(multi, dir, ScopeBindingAuthorizer);

    let ok_env = signed_env("id/beta", "alice", &alice, TENANT_A, b"ok".to_vec());
    assert!(gate.admit(&ok_env, &ctx("alice", TENANT_A)).is_ok());

    let wrong_case = signed_env("ID/BETA", "alice", &alice, TENANT_A, b"no".to_vec());
    assert!(gate.admit(&wrong_case, &ctx("alice", TENANT_A)).is_err());
}
