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
fn five_signer_directory_admits_each_and_rejects_cross_key_impersonation() {
    let signers = [("s1", 11u8), ("s2", 22), ("s3", 33), ("s4", 44), ("s5", 55)];
    let mut dir = StaticSignerDirectory::new();
    for (name, seed) in signers {
        dir.register(name, key(seed).verifying_key().to_bytes());
        assert!(dir.contains(name));
    }
    assert!(!dir.contains("unknown"));

    let gate = AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    );

    for (name, seed) in signers {
        let env = signed_env(
            DOMAIN,
            name,
            &key(seed),
            TENANT_A,
            format!("msg-{name}").into_bytes(),
        );
        let r = gate.admit(&env, &ctx(name, TENANT_A)).unwrap();
        assert_eq!(r.signer_id(), name);
    }

    let impersonated = signed_env(DOMAIN, "s1", &key(22), TENANT_A, b"spoof".to_vec());
    let err = gate.admit(&impersonated, &ctx("s1", TENANT_A)).unwrap_err();
    assert!(matches!(err, AdmissionRejection::SignerBinding { .. }));
}
