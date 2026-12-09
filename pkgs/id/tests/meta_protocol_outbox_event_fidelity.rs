//! OutboxEvent metadata fidelity oracle for MetaProtocolAdmission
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
    AdmissionPipeline, Annotation, HookId, MAX_ANNOTATIONS_PER_HOOK, MAX_ANNOTATIONS_TOTAL,
    MemoryOperationLedger, MemoryOutboxJournal, OperationId, OperationLedger, OutboxEvent,
    OutboxHook, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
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

fn ctx() -> AdmissionContext {
    AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap()
}

fn gate_for_key(k: &SigningKey) -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", k.verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([META_PROTOCOL_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

fn gate() -> AdmissionGate {
    gate_for_key(&key(11))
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

struct TagPrepare(HookId);
impl PrepareHook for TagPrepare {
    fn id(&self) -> &HookId {
        &self.0
    }
    fn namespace(&self) -> &str {
        "ns/tag"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        PrepareDecision::Annotate(vec![
            Annotation::new("ns/tag", "k", b"val".to_vec()).unwrap(),
        ])
    }
}

struct CaptureOutbox {
    id: HookId,
    captured: Arc<Mutex<Option<OutboxEvent>>>,
}
impl OutboxHook for CaptureOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, event: &OutboxEvent) -> Result<(), String> {
        *self.captured.lock().unwrap() = Some(event.clone());
        Ok(())
    }
}

#[test]
fn meta_outbox_event_carries_exact_operation_envelope_and_annotations() {
    let captured = Arc::new(Mutex::new(None));
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(TagPrepare(HookId::new("tagger").unwrap())));
    pipeline.register_outbox(Arc::new(CaptureOutbox {
        id: HookId::new("cap-ob").unwrap(),
        captured: captured.clone(),
    }));
    let admission = MetaProtocolAdmission::new(pipeline);

    let alice = key(11);
    let env = carrier(
        "alice",
        &alice,
        postcard::to_allocvec(&MetaRequest::List).unwrap(),
    );
    let op_id = OperationId::new("mp-ob-fid").unwrap();
    let MetaProtocolAdmissionOutcome::Committed { receipt, .. } = admission
        .admit_request(op_id.clone(), &env, &ctx(), |_| Ok(()))
        .unwrap()
    else {
        panic!("expected Committed");
    };
    let ev = captured
        .lock()
        .unwrap()
        .clone()
        .expect("outbox event delivered");
    assert_eq!(ev.operation_id, op_id);
    assert_eq!(ev.envelope_id, *receipt.envelope_id());
    assert_eq!(*ev.receipt.envelope_id(), *receipt.envelope_id());
    assert!(ev.event_id.ends_with(":cap-ob"));
    assert_eq!(ev.annotations.len(), 1);
    assert_eq!(ev.annotations[0].key(), "k");
}
