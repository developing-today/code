#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionRejection, GatePolicy, ScopeBindingAuthorizer,
    StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, LogicalGraphId, PayloadId, SUITE_ED25519};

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
fn distinct_graph_values_produce_distinct_envelope_ids() {
    let k = key(57);
    let payload = b"graph-sep".to_vec();
    let pid = PayloadId::of(RAW, &payload).unwrap();
    let mk = |g: &str| {
        Envelope::sign(
            Body {
                domain: DOMAIN.to_string(),
                context: TENANT_A.to_string(),
                subject: None,
                graph: Some(LogicalGraphId::new({
                    let mut b = [0u8; 32];
                    for (i, byte) in b.iter_mut().enumerate() {
                        *byte = g.as_bytes()[i % g.len()];
                    }
                    b
                })),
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
    assert_ne!(mk("g-1").id(RAW).unwrap(), mk("g-2").id(RAW).unwrap());
}
