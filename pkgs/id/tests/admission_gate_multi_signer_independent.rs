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
fn three_registered_signers_admit_own_and_refuse_cross_signer_spoofing() {
    let signers = [("alice", 11u8), ("bob", 22u8), ("carol", 33u8)];
    let mut dir = StaticSignerDirectory::new();
    for (name, seed) in signers {
        dir.register(name, key(seed).verifying_key().to_bytes());
    }
    let gate = AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    );

    for (name, seed) in signers {
        let env = signed_env(DOMAIN, name, &key(seed), "tenant-a", b"own".to_vec());
        let ok_ctx = AdmissionContext::new(name, "tenant-a", "admission:write").unwrap();
        assert!(gate.admit(&env, &ok_ctx).is_ok());

        for (other, _) in signers {
            if other != name {
                let bad_ctx = AdmissionContext::new(other, "tenant-a", "admission:write").unwrap();
                assert!(gate.admit(&env, &bad_ctx).is_err());
            }
        }
    }
}
