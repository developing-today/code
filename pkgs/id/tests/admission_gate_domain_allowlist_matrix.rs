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
fn admission_gate_domain_allowlist_matrix_enforced() {
    let k = key(11);
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", k.verifying_key().to_bytes());
    let gate = AdmissionGate::new(
        GatePolicy::admitting(["id.alpha.v1".to_string(), "id.beta.v1".to_string()]),
        dir,
        ScopeBindingAuthorizer,
    );
    let c = AdmissionContext::new("alice", "tenant-a", "admission:write").unwrap();

    for allowed in ["id.alpha.v1", "id.beta.v1"] {
        let env = signed_env(allowed, "alice", &k, "tenant-a", b"ok".to_vec());
        assert!(gate.admit(&env, &c).is_ok());
    }
    for denied in ["id.gamma.v1", "id.alpha.v2", ""] {
        // Envelope::sign rejects an empty domain at sign time, so the
        // empty-domain row is signed with a non-admitted domain and its
        // body domain is set to "" afterwards (integrator fix, lane
        // W3-1F; same construction as the wrong-suite oracle).
        let env = if denied.is_empty() {
            let mut e = signed_env("id.gamma.v1", "alice", &k, "tenant-a", b"no".to_vec());
            e.body.domain = String::new();
            e
        } else {
            signed_env(denied, "alice", &k, "tenant-a", b"no".to_vec())
        };
        assert!(gate.admit(&env, &c).is_err());
    }
}
