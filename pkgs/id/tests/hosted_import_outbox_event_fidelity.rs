//! OutboxEvent metadata fidelity oracle for HostedImportAdmission
//! (P-ING-05, issue #10192).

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
use id::chain::{ChainExt, sign as chain_sign};
use id::documents::DocumentRef;
use id::hosted_binding::HostedBindingService;
use id::hosted_export::{
    ExportBlob, ExportObject, HOSTED_IMPORT_DOMAIN, HostedExport, HostedImportAdmission,
    HostedImportAdmissionOutcome, build_export,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use p2panda_core::SigningKey as ChainSigningKey;

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";
const SUB: &str = "google-subject-b18";
const CREATED: &str = "2026-12-07T00:00:00Z";

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn sample_export_signed(user_seed: u8, export_id: &str, sign_export: bool) -> HostedExport {
    let mut svc = HostedBindingService::with_seed("hosted.example", [9u8; 32]);
    let root = signing_key(user_seed);
    svc.signup_account(SUB, None, "free").unwrap();
    let binding = svc
        .complete_browser_ceremony(SUB, &root, Some(false))
        .unwrap();

    let content = format!("hosted b18 payload {export_id}").into_bytes();
    let blob = ExportBlob::new(content.clone());
    let doc = DocumentRef::for_bytes("text/plain", &content).unwrap();
    let ext = ChainExt {
        kind: "document.put".to_owned(),
        group: None,
        after: Vec::new(),
        tag: None,
        document: Some(doc),
        removes: None,
        note: None,
        link: None,
        checkpoint: None,
        rotation: None,
        chat: None,
        anchor: None,
        thread: None,
    };
    let chain_key = ChainSigningKey::from_bytes(&root.to_bytes());
    let event = chain_sign(&chain_key, 0, None, None, ext).unwrap();
    let object = ExportObject::from_envelope(event.bytes, vec![blob.hash.clone()]).unwrap();

    build_export(
        &svc,
        &binding,
        Vec::new(),
        vec![object],
        vec![blob],
        if sign_export { Some(&root) } else { None },
        export_id,
        CREATED,
    )
}

fn sample_export(user_seed: u8, export_id: &str) -> HostedExport {
    sample_export_signed(user_seed, export_id, true)
}

fn carrier_envelope(signer_id: &str, key: &SigningKey, payload: Vec<u8>) -> Envelope {
    let body = Body {
        domain: HOSTED_IMPORT_DOMAIN.to_string(),
        context: TENANT_A.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer_id.to_string(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, key).unwrap()
}

fn ctx() -> AdmissionContext {
    AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap()
}

fn gate_for_key(k: &SigningKey) -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", k.verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([HOSTED_IMPORT_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

fn gate() -> AdmissionGate {
    gate_for_key(&signing_key(21))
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
fn hosted_outbox_event_carries_exact_operation_envelope_and_annotations() {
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
    let admission = HostedImportAdmission::new(pipeline);

    let alice = signing_key(21);
    let env = carrier_envelope(
        "alice",
        &alice,
        serde_json::to_vec(&sample_export(21, "exp-ob")).unwrap(),
    );
    let op_id = OperationId::new("hi-ob-fid").unwrap();
    let HostedImportAdmissionOutcome::Committed { receipt, .. } = admission
        .admit_import(op_id.clone(), &env, false, &ctx(), |_e, _v| Ok(()))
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
    assert_eq!(ev.receipt.envelope_id(), receipt.envelope_id());
    assert!(ev.event_id.ends_with(":cap-ob"));
    assert_eq!(ev.annotations.len(), 1);
    assert_eq!(ev.annotations[0].key(), "k");
}
