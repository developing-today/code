//! Cross-hook total annotation budget oracle for HostedImportAdmission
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
    MemoryOperationLedger, MemoryOutboxJournal, OpState, OperationId, OperationLedger, OutboxEvent,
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

struct BatchAnnPrepare {
    id: HookId,
    ns: String,
    count: usize,
}

impl PrepareHook for BatchAnnPrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        &self.ns
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        let anns = (0..self.count)
            .map(|i| Annotation::new(self.ns.clone(), format!("k{i}"), vec![1u8]).unwrap())
            .collect();
        PrepareDecision::Annotate(anns)
    }
}

#[test]
fn hosted_total_annotation_budget_admits_exact_and_rejects_overflow() {
    let alice = signing_key(21);
    let env = carrier_envelope(
        "alice",
        &alice,
        serde_json::to_vec(&sample_export(21, "exp-tot")).unwrap(),
    );

    let hooks_needed = MAX_ANNOTATIONS_TOTAL / MAX_ANNOTATIONS_PER_HOOK;
    let mut exact_pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    for i in 0..hooks_needed {
        exact_pipeline.register_prepare(Arc::new(BatchAnnPrepare {
            id: HookId::new(format!("h{i:02}")).unwrap(),
            ns: format!("ns/h{i:02}"),
            count: MAX_ANNOTATIONS_PER_HOOK,
        }));
    }
    let exact = HostedImportAdmission::new(exact_pipeline);
    let HostedImportAdmissionOutcome::Committed { annotations, .. } = exact
        .admit_import(
            OperationId::new("hi-tot-ok").unwrap(),
            &env,
            false,
            &ctx(),
            |_e, _v| Ok(()),
        )
        .unwrap()
    else {
        panic!("expected Committed");
    };
    assert_eq!(annotations.len(), MAX_ANNOTATIONS_TOTAL);

    let ledger_over = Arc::new(MemoryOperationLedger::new());
    let mut over_pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        ledger_over.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    );
    for i in 0..hooks_needed {
        over_pipeline.register_prepare(Arc::new(BatchAnnPrepare {
            id: HookId::new(format!("h{i:02}")).unwrap(),
            ns: format!("ns/h{i:02}"),
            count: MAX_ANNOTATIONS_PER_HOOK,
        }));
    }
    over_pipeline.register_prepare(Arc::new(BatchAnnPrepare {
        id: HookId::new("h99").unwrap(),
        ns: "ns/h99".to_string(),
        count: 1,
    }));
    let over = HostedImportAdmission::new(over_pipeline);
    let op_over = OperationId::new("hi-tot-over").unwrap();
    let commits = AtomicUsize::new(0);
    let err = over
        .admit_import(op_over.clone(), &env, false, &ctx(), |_e, _v| {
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
    let entry = ledger_over
        .entry(&op_over)
        .expect("refused operation is recorded in the ledger");
    assert_eq!(entry.state, OpState::Admitted);
}
