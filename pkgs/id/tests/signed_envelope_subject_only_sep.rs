#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionRejection, GatePolicy, ScopeBindingAuthorizer,
    StaticSignerDirectory,
};
use id_core::id_shape::{ContentId, HashProfile};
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
fn distinct_subject_values_produce_distinct_envelope_ids() {
    let k = key(56);
    let payload = b"subj-sep".to_vec();
    let pid = PayloadId::of(RAW, &payload).unwrap();
    let mk = |s: &str| {
        Envelope::sign(
            Body {
                domain: DOMAIN.to_string(),
                context: TENANT_A.to_string(),
                subject: Some(ContentId::of_bytes(RAW, s.as_bytes()).unwrap()),
                graph: None,
                predecessor: None,
                signer_id: "alice".to_string(),
                key: k.verifying_key().to_bytes(),
                suite: SUITE_ED25519.to_string(),
                payload_id: pid.clone(),
                payload_length: payload.len() as u64,
            },
            payload.clone(),
            &k,
        )
        .unwrap()
    };
    assert_ne!(mk("s-1").id(RAW).unwrap(), mk("s-2").id(RAW).unwrap());
}
