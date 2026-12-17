//! Live `SignerDirectory` revocation seam oracle (#10192).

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

use std::sync::{Arc, Mutex};

struct RevocableDir {
    active: Arc<Mutex<bool>>,
    pk: [u8; 32],
}

impl SignerDirectory for RevocableDir {
    fn key_for(&self, signer_id: &str) -> Option<[u8; 32]> {
        if signer_id == "alice" && *self.active.lock().unwrap() {
            Some(self.pk)
        } else {
            None
        }
    }
}

#[test]
fn signer_directory_returning_none_revokes_admission() {
    let active = Arc::new(Mutex::new(true));
    let gate = AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_owned()]),
        RevocableDir {
            active: Arc::clone(&active),
            pk: key(11).verifying_key().to_bytes(),
        },
        ScopeBindingAuthorizer,
    );

    let env = signed_env(DOMAIN, "alice", &key(11), TENANT_A, b"live".to_vec());
    assert!(gate.admit(&env, &ctx("alice", TENANT_A)).is_ok());

    *active.lock().unwrap() = false;
    let err = gate.admit(&env, &ctx("alice", TENANT_A)).unwrap_err();
    assert!(matches!(err, AdmissionRejection::SignerBinding { .. }));
}
