//! Body.subject ContentId separation oracle for MetaProtocolAdmission
//! (P-ING-03, issue #10192).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    dead_code,
    unused_imports
)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, HookId, MAX_ANNOTATION_BYTES_PER_HOOK, MAX_ANNOTATIONS_PER_HOOK,
    MemoryOperationLedger, MemoryOutboxJournal, OperationId, OperationLedger, OutboxEvent,
    OutboxHook, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_sync::protocol::{
    META_PROTOCOL_DOMAIN, MetaProtocolAdmission, MetaProtocolAdmissionOutcome, MetaRequest,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn carrier_full(
    domain: &str,
    signer: &str,
    k: &SigningKey,
    subject: Option<ContentId>,
    payload: Vec<u8>,
) -> Envelope {
    let body = Body {
        domain: domain.to_string(),
        context: TENANT_A.to_string(),
        subject,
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

fn carrier(signer: &str, k: &SigningKey, payload: Vec<u8>) -> Envelope {
    carrier_full(META_PROTOCOL_DOMAIN, signer, k, None, payload)
}

fn ctx() -> AdmissionContext {
    AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap()
}

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([META_PROTOCOL_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

fn gate_with_budget(max_bytes: u64) -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([META_PROTOCOL_DOMAIN.to_string()]).with_max_payload_bytes(max_bytes),
        dir,
        ScopeBindingAuthorizer,
    )
}

struct AllowReauth;
impl Reauthorizer for AllowReauth {
    fn policy_epoch(&self) -> u64 {
        1
    }
    fn reauthorize(
        &self,
        _r: &AdmissionReceipt,
        _c: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

#[test]
fn meta_distinct_body_subjects_produce_distinct_envelopes_and_refuse_rebind() {
    let admission = MetaProtocolAdmission::new(AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    ));
    let alice = key(11);
    let payload = postcard::to_allocvec(&MetaRequest::List).unwrap();
    let env_a = carrier_full(
        META_PROTOCOL_DOMAIN,
        "alice",
        &alice,
        Some(ContentId::of_bytes(RAW, b"meta-subject-a").unwrap()),
        payload.clone(),
    );
    let env_b = carrier_full(
        META_PROTOCOL_DOMAIN,
        "alice",
        &alice,
        Some(ContentId::of_bytes(RAW, b"meta-subject-b").unwrap()),
        payload,
    );

    let MetaProtocolAdmissionOutcome::Committed { receipt: r1, .. } = admission
        .admit_request(
            OperationId::new("mp-subj-1").unwrap(),
            &env_a,
            &ctx(),
            |_| Ok(()),
        )
        .unwrap()
    else {
        panic!("expected Committed");
    };

    let err = admission
        .admit_request(
            OperationId::new("mp-subj-1").unwrap(),
            &env_b,
            &ctx(),
            |_| Ok(()),
        )
        .unwrap_err();
    assert_eq!(err.stage(), "replay");
    assert_eq!(err.class(), "replay");

    let MetaProtocolAdmissionOutcome::Committed { receipt: r2, .. } = admission
        .admit_request(
            OperationId::new("mp-subj-2").unwrap(),
            &env_b,
            &ctx(),
            |_| Ok(()),
        )
        .unwrap()
    else {
        panic!("expected Committed");
    };
    assert_ne!(r1.envelope_id(), r2.envelope_id());
}
