//! Durable partial outbox selective-retry and prepare-veto oracle for HostedImportAdmission
//! (P-ING-05, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, FileOperationLedger, FileOutboxJournal, HookId, OperationId, OutboxEvent,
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
const SUB: &str = "google-subject-ob";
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

    let content = format!("hosted export outbox payload {export_id}").into_bytes();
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

fn ctx(principal: &str) -> AdmissionContext {
    AdmissionContext::new(principal, TENANT_A, "admission:write").unwrap()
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
        8
    }
    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

struct TogglePrepare {
    id: HookId,
    veto: Arc<AtomicBool>,
}

impl PrepareHook for TogglePrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "ns/import-guard"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        if self.veto.load(Ordering::SeqCst) {
            PrepareDecision::Veto {
                reason: "import-frozen".to_string(),
            }
        } else {
            PrepareDecision::Proceed
        }
    }
}

struct CountingOutbox {
    id: HookId,
    fail: Arc<AtomicBool>,
    delivered: Arc<AtomicUsize>,
}

impl OutboxHook for CountingOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        if self.fail.load(Ordering::SeqCst) {
            Err("webhook-timeout".to_string())
        } else {
            self.delivered.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }
}

fn build_durable(
    dir: &Path,
    veto: Arc<AtomicBool>,
    h1_count: Arc<AtomicUsize>,
    h2_count: Arc<AtomicUsize>,
    h2_fail: Arc<AtomicBool>,
) -> HostedImportAdmission {
    let mut pipeline = AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        Arc::new(FileOperationLedger::new(dir.join("admission-ledger"))),
        Arc::new(FileOutboxJournal::new(dir.join("admission-outbox"))),
    );
    pipeline.register_prepare(Arc::new(TogglePrepare {
        id: HookId::new("import-guard").unwrap(),
        veto,
    }));
    pipeline.register_outbox(Arc::new(CountingOutbox {
        id: HookId::new("import-ob-1").unwrap(),
        fail: Arc::new(AtomicBool::new(false)),
        delivered: h1_count,
    }));
    pipeline.register_outbox(Arc::new(CountingOutbox {
        id: HookId::new("import-ob-2").unwrap(),
        fail: h2_fail,
        delivered: h2_count,
    }));
    HostedImportAdmission::new(pipeline)
}

#[test]
fn hosted_import_veto_then_durable_partial_outbox_selective_retry() {
    let dir = tempfile::tempdir().unwrap();
    let alice = signing_key(21);
    let env = carrier_envelope(
        "alice",
        &alice,
        serde_json::to_vec(&sample_export(21, "exp-ob-1")).unwrap(),
    );
    let op_id = OperationId::new("hosted-ob-op-1").unwrap();

    let veto = Arc::new(AtomicBool::new(true));
    let h1_count = Arc::new(AtomicUsize::new(0));
    let h2_count = Arc::new(AtomicUsize::new(0));
    let h2_fail = Arc::new(AtomicBool::new(true));
    let commits = AtomicUsize::new(0);

    {
        let admission = build_durable(
            dir.path(),
            veto.clone(),
            h1_count.clone(),
            h2_count.clone(),
            h2_fail.clone(),
        );
        // Prepare veto blocks commit and outbox hooks.
        let err = admission
            .admit_import(op_id.clone(), &env, false, &ctx("alice"), |_exp, _ver| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(())
            })
            .unwrap_err();
        assert_eq!(err.stage(), "prepare");
        assert_eq!(err.class(), "vetoed");
        assert_eq!(commits.load(Ordering::SeqCst), 0);
        assert_eq!(h1_count.load(Ordering::SeqCst), 0);
        assert_eq!(h2_count.load(Ordering::SeqCst), 0);

        // Clearing veto commits with ob-1 delivered and ob-2 pending.
        veto.store(false, Ordering::SeqCst);
        let outcome = admission
            .admit_import(op_id, &env, false, &ctx("alice"), |_exp, ver| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(ver.object_count())
            })
            .unwrap();
        let HostedImportAdmissionOutcome::Committed { pending_outbox, .. } = outcome else {
            panic!("expected Committed after veto cleared");
        };
        assert_eq!(pending_outbox, vec![HookId::new("import-ob-2").unwrap()]);
        assert_eq!(commits.load(Ordering::SeqCst), 1);
        assert_eq!(h1_count.load(Ordering::SeqCst), 1);
        assert_eq!(h2_count.load(Ordering::SeqCst), 0);
    }

    // Restart with ob-2 healthy: retry_outbox delivers only ob-2.
    h2_fail.store(false, Ordering::SeqCst);
    {
        let restarted = build_durable(
            dir.path(),
            veto,
            h1_count.clone(),
            h2_count.clone(),
            h2_fail,
        );
        assert!(restarted.pipeline().retry_outbox().unwrap().is_empty());
        assert_eq!(h1_count.load(Ordering::SeqCst), 1);
        assert_eq!(h2_count.load(Ordering::SeqCst), 1);
        assert!(restarted.pipeline().retry_outbox().unwrap().is_empty());
        assert_eq!(h1_count.load(Ordering::SeqCst), 1);
        assert_eq!(h2_count.load(Ordering::SeqCst), 1);
    }
}
