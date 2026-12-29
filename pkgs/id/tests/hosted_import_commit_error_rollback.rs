//! Commit-error rollback and clean retry oracle for HostedImportAdmission
//! (P-ING-05, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, HookId, MemoryOperationLedger, MemoryOutboxJournal, OpState, OperationId,
    OperationLedger, OutboxEvent, OutboxHook, Reauthorizer,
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
const SUB: &str = "google-subject-cerr";
const CREATED: &str = "2026-12-06T00:00:00Z";

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn sample_export(user_seed: u8, export_id: &str) -> HostedExport {
    let mut svc = HostedBindingService::with_seed("hosted.example", [9u8; 32]);
    let root = signing_key(user_seed);
    svc.signup_account(SUB, None, "free").unwrap();
    let binding = svc
        .complete_browser_ceremony(SUB, &root, Some(false))
        .unwrap();

    let content = format!("hosted commit-err payload {export_id}").into_bytes();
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
        Some(&root),
        export_id,
        CREATED,
    )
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

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", signing_key(21).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([HOSTED_IMPORT_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

struct AllowReauth;

impl Reauthorizer for AllowReauth {
    fn policy_epoch(&self) -> u64 {
        4
    }
    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

struct CountingOutbox {
    id: HookId,
    delivered: Arc<AtomicUsize>,
}

impl OutboxHook for CountingOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        self.delivered.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

#[test]
fn hosted_import_commit_error_skips_outbox_and_allows_retry() {
    let ledger = Arc::new(MemoryOperationLedger::new());
    let outbox_calls = Arc::new(AtomicUsize::new(0));
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        ledger.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_outbox(Arc::new(CountingOutbox {
        id: HookId::new("hosted-ob").unwrap(),
        delivered: outbox_calls.clone(),
    }));

    let admission = HostedImportAdmission::new(pipeline);
    let alice = signing_key(21);
    let env = carrier_envelope(
        "alice",
        &alice,
        serde_json::to_vec(&sample_export(21, "exp-cerr-1")).unwrap(),
    );
    let ctx = AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap();
    let op_id = OperationId::new("hosted-cerr-op-1").unwrap();

    let err = admission
        .admit_import::<()>(op_id.clone(), &env, false, &ctx, |_exp, _ver| {
            Err("disk-full".to_string())
        })
        .unwrap_err();
    assert_eq!(err.stage(), "commit");
    assert_eq!(err.class(), "commit_failed");
    assert_eq!(outbox_calls.load(Ordering::SeqCst), 0);
    // A commit failure keeps the ledger entry Admitted: the outcome is
    // unknown and the operation stays resumable (production contract in
    // id-store's admission pipeline and its commit-failure unit test).
    let entry = ledger
        .entry(&op_id)
        .expect("failed-commit operation is recorded in the ledger");
    assert_eq!(entry.state, OpState::Admitted);

    let outcome = admission
        .admit_import(op_id.clone(), &env, false, &ctx, |_exp, ver| {
            Ok(ver.object_count())
        })
        .unwrap();
    let HostedImportAdmissionOutcome::Committed { result, .. } = outcome else {
        panic!("expected Committed after transient import commit error");
    };
    assert_eq!(result, 1);
    assert_eq!(outbox_calls.load(Ordering::SeqCst), 1);
    assert!(ledger.entry(&op_id).is_some());
}
