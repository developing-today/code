//! Signer key rotation replacement oracle for MetaProtocolAdmission
//! (P-ING-03, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, MemoryOperationLedger, MemoryOutboxJournal, OperationId, Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_sync::protocol::{
    META_PROTOCOL_DOMAIN, MetaProtocolAdmission, MetaProtocolAdmissionOutcome, MetaRequest,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn carrier(signer: &str, k: &SigningKey, payload: Vec<u8>) -> Envelope {
    let body = Body {
        domain: META_PROTOCOL_DOMAIN.to_string(),
        context: TENANT_A.to_string(),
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

struct AllowReauth;

impl Reauthorizer for AllowReauth {
    fn policy_epoch(&self) -> u64 {
        2
    }
    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

#[test]
fn meta_rotating_signer_key_invalidates_old_key_and_admits_new_key() {
    let alice_old = key(11);
    let alice_new = key(27);

    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", alice_old.verifying_key().to_bytes());
    dir.register("alice", alice_new.verifying_key().to_bytes());
    let gate = AdmissionGate::new(
        GatePolicy::admitting([META_PROTOCOL_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    );
    let pipeline = AdmissionPipeline::new(
        gate,
        Arc::new(AllowReauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    let admission = MetaProtocolAdmission::new(pipeline);
    let ctx = AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap();
    let payload = postcard::to_allocvec(&MetaRequest::List).unwrap();

    let old_env = carrier("alice", &alice_old, payload.clone());
    let new_env = carrier("alice", &alice_new, payload);

    let commits = AtomicUsize::new(0);
    let err = admission
        .admit_request(
            OperationId::new("meta-rot-old").unwrap(),
            &old_env,
            &ctx,
            |_| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(())
            },
        )
        .unwrap_err();
    assert_eq!(err.stage(), "gate");
    assert_eq!(err.class(), "signer_binding");
    assert_eq!(commits.load(Ordering::SeqCst), 0);

    let outcome = admission
        .admit_request(
            OperationId::new("meta-rot-new").unwrap(),
            &new_env,
            &ctx,
            |req| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(matches!(req, MetaRequest::List))
            },
        )
        .unwrap();
    assert!(matches!(
        outcome,
        MetaProtocolAdmissionOutcome::Committed { result: true, .. }
    ));
    assert_eq!(commits.load(Ordering::SeqCst), 1);
}
