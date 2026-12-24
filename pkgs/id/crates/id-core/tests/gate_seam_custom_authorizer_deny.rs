//! Custom `AdmissionAuthorizer` deny seam oracle (#10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionAuthorizer, AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection,
    GatePolicy, ScopeBindingAuthorizer, SignerDirectory, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/atlas";
const OTHER_DOMAIN: &str = "id/other";
const TENANT_A: &str = "tenant-a";
const TENANT_B: &str = "tenant-b";

#[allow(dead_code)]
fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[allow(dead_code)]
fn signed_env(
    domain: &str,
    signer: &str,
    k: &SigningKey,
    tenant: &str,
    payload: Vec<u8>,
) -> Envelope {
    let body = Body {
        domain: domain.to_owned(),
        context: tenant.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer.to_owned(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, k).unwrap()
}

#[allow(dead_code)]
fn ctx(principal: &str, tenant: &str) -> AdmissionContext {
    AdmissionContext::new(principal, tenant, "admission:write").unwrap()
}

#[allow(dead_code)]
fn dir_alice() -> StaticSignerDirectory {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    dir
}

struct AlwaysDenyAuthorizer;

impl AdmissionAuthorizer for AlwaysDenyAuthorizer {
    fn authorize(
        &self,
        _context: &AdmissionContext,
        _body: &Body,
    ) -> Result<(), AdmissionRejection> {
        Err(AdmissionRejection::Unauthorized {
            problem: "explicitly-denied".to_owned(),
        })
    }
}

#[test]
fn custom_authorizer_denial_blocks_matching_tenant() {
    let gate = AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_owned()]),
        dir_alice(),
        AlwaysDenyAuthorizer,
    );
    let env = signed_env(DOMAIN, "alice", &key(11), TENANT_A, b"blocked".to_vec());
    let err = gate.admit(&env, &ctx("alice", TENANT_A)).unwrap_err();
    assert!(matches!(err, AdmissionRejection::Unauthorized { .. }));
    assert_eq!(err.class(), "unauthorized");
}
