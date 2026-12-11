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
fn three_hop_predecessor_chain_preserves_distinct_ids_through_wire_roundtrip() {
    let alice = key(11);
    let e1 = signed_env(DOMAIN, "alice", &alice, TENANT_A, b"hop-1".to_vec());
    let id1 = e1.id(RAW).unwrap();

    let p2 = b"hop-2".to_vec();
    let e2 = Envelope::sign(
        Body {
            domain: DOMAIN.to_string(),
            context: TENANT_A.to_string(),
            subject: None,
            graph: None,
            predecessor: Some(id1.clone()),
            signer_id: "alice".to_string(),
            key: alice.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_string(),
            payload_id: PayloadId::of(RAW, &p2).unwrap(),
            payload_length: p2.len() as u64,
        },
        p2,
        &alice,
    )
    .unwrap();
    let id2 = e2.id(RAW).unwrap();

    let p3 = b"hop-3".to_vec();
    let e3 = Envelope::sign(
        Body {
            domain: DOMAIN.to_string(),
            context: TENANT_A.to_string(),
            subject: None,
            graph: None,
            predecessor: Some(id2.clone()),
            signer_id: "alice".to_string(),
            key: alice.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_string(),
            payload_id: PayloadId::of(RAW, &p3).unwrap(),
            payload_length: p3.len() as u64,
        },
        p3,
        &alice,
    )
    .unwrap();
    let id3 = e3.id(RAW).unwrap();

    assert_ne!(id1, id2);
    assert_ne!(id2, id3);
    assert_ne!(id1, id3);

    let decoded3 = Envelope::decode(&e3.canonical_bytes().unwrap()).unwrap();
    assert_eq!(decoded3.body.predecessor, Some(id2));
    assert_eq!(decoded3.id(RAW).unwrap(), id3);
}
