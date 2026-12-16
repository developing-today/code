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
fn gate_policy_admits_all_listed_domains_and_refuses_unlisted() {
    let k = key(33);
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", k.verifying_key().to_bytes());
    let gate = AdmissionGate::new(
        GatePolicy::admitting([
            "id/alpha".to_string(),
            "id/beta".to_string(),
            "id/gamma".to_string(),
        ]),
        dir,
        ScopeBindingAuthorizer,
    );

    for allowed in ["id/alpha", "id/beta", "id/gamma"] {
        let env = signed_env(allowed, "alice", &k, TENANT_A, b"ok".to_vec());
        assert!(gate.admit(&env, &ctx("alice", TENANT_A)).is_ok());
    }
    let denied = signed_env("id/delta", "alice", &k, TENANT_A, b"no".to_vec());
    assert!(matches!(
        gate.admit(&denied, &ctx("alice", TENANT_A)),
        Err(AdmissionRejection::Policy { .. })
    ));
}
