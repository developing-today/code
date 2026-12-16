//! Altered payload wire refusal oracle for `AdmissionGate::admit_canonical` (#10192).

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

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn altered_payload_in_wire_bytes_refused_as_payload() {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    let gate = AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_owned()]),
        dir,
        ScopeBindingAuthorizer,
    );
    let payload = b"canonical-payload".to_vec();
    let k = key(11);
    let body = Body {
        domain: DOMAIN.to_owned(),
        context: TENANT_A.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "alice".to_owned(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    let mut env = Envelope::sign(body, payload, &k).unwrap();
    env.payload[0] ^= 0x80;
    let wire = env.canonical_bytes().unwrap();

    let ctx = AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap();
    let err = gate.admit_canonical(&wire, &ctx).unwrap_err();
    assert!(matches!(err, AdmissionRejection::Payload(_)));
    assert_eq!(err.class(), "payload");
}
