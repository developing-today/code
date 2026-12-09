//! Annotation namespace isolation and ordering oracle for HostedImportAdmission
//! (P-ING-05, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, HookId, MemoryOperationLedger, MemoryOutboxJournal,
    OpState, OperationId, OperationLedger, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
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
const SUB: &str = "google-subject-ann";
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

    let content = format!("hosted annotation payload {export_id}").into_bytes();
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
        1
    }
    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

struct AnnotatingPrepare {
    id: HookId,
    registered_ns: &'static str,
    emitted_ns: &'static str,
    key: &'static str,
    val: &'static [u8],
}

impl PrepareHook for AnnotatingPrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        self.registered_ns
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        PrepareDecision::Annotate(vec![
            Annotation::new(self.emitted_ns, self.key, self.val.to_vec()).unwrap(),
        ])
    }
}

#[test]
fn hosted_import_foreign_annotation_namespace_refused_before_commit() {
    let ledger = Arc::new(MemoryOperationLedger::new());
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        ledger.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(AnnotatingPrepare {
        id: HookId::new("imp-bad-ns").unwrap(),
        registered_ns: "ns/imp-own",
        emitted_ns: "ns/imp-foreign",
        key: "tag",
        val: b"spoofed",
    }));

    let admission = HostedImportAdmission::new(pipeline);
    let alice = signing_key(21);
    let env = carrier_envelope(
        "alice",
        &alice,
        serde_json::to_vec(&sample_export(21, "exp-ann-bad")).unwrap(),
    );
    let ctx = AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap();
    let op_id = OperationId::new("hosted-bad-ns-1").unwrap();
    let commits = AtomicUsize::new(0);

    let err = admission
        .admit_import(op_id.clone(), &env, false, &ctx, |_exp, _ver| {
            commits.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })
        .unwrap_err();
    assert_eq!(err.stage(), "prepare");
    assert_eq!(err.class(), "hook_contract");
    assert_eq!(commits.load(Ordering::SeqCst), 0);
    // The pipeline records the operation in the ledger before prepare
    // hooks run; a hook-contract refusal aborts before commit without
    // rejecting the operation, so the entry rests Admitted (resumable),
    // per the production contract in id-store's admission pipeline.
    let entry = ledger
        .entry(&op_id)
        .expect("refused operation is recorded in the ledger");
    assert_eq!(entry.state, OpState::Admitted);
}

#[test]
fn hosted_import_valid_annotations_preserved_in_hook_order() {
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_prepare(Arc::new(AnnotatingPrepare {
        id: HookId::new("z-hook").unwrap(),
        registered_ns: "ns/z",
        emitted_ns: "ns/z",
        key: "kz",
        val: b"vz",
    }));
    pipeline.register_prepare(Arc::new(AnnotatingPrepare {
        id: HookId::new("a-hook").unwrap(),
        registered_ns: "ns/a",
        emitted_ns: "ns/a",
        key: "ka",
        val: b"va",
    }));

    let admission = HostedImportAdmission::new(pipeline);
    let alice = signing_key(21);
    let env = carrier_envelope(
        "alice",
        &alice,
        serde_json::to_vec(&sample_export(21, "exp-ann-ok")).unwrap(),
    );
    let ctx = AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap();

    let outcome = admission
        .admit_import(
            OperationId::new("hosted-good-ns-1").unwrap(),
            &env,
            false,
            &ctx,
            |_exp, _ver| Ok(()),
        )
        .unwrap();
    let HostedImportAdmissionOutcome::Committed { annotations, .. } = outcome else {
        panic!("expected Committed");
    };
    assert_eq!(annotations.len(), 2);
    assert_eq!(annotations[0].namespace(), "ns/a");
    assert_eq!(annotations[0].key(), "ka");
    assert_eq!(annotations[0].value(), b"va");
    assert_eq!(annotations[1].namespace(), "ns/z");
    assert_eq!(annotations[1].key(), "kz");
    assert_eq!(annotations[1].value(), b"vz");
}
