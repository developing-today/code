//! 3-tenant isolation matrix oracle for HostedImportAdmission
//! (P-ING-05, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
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
const TENANTS: [&str; 3] = ["tenant-a", "tenant-b", "tenant-c"];
const SUB: &str = "google-subject-mt";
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

    let content = format!("hosted tenant payload {export_id}").into_bytes();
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

fn carrier_envelope(signer_id: &str, key: &SigningKey, tenant: &str, payload: Vec<u8>) -> Envelope {
    let body = Body {
        domain: HOSTED_IMPORT_DOMAIN.to_string(),
        context: tenant.to_string(),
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

struct CountingPrepare {
    id: HookId,
    calls: Arc<AtomicUsize>,
}

impl PrepareHook for CountingPrepare {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn namespace(&self) -> &str {
        "ns/hosted-tenant-probe"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        self.calls.fetch_add(1, Ordering::SeqCst);
        PrepareDecision::Proceed
    }
}

#[test]
fn hosted_import_three_tenant_matrix_admits_matching_and_refuses_cross_tenant() {
    let alice = signing_key(21);
    let payload = serde_json::to_vec(&sample_export(21, "exp-mt-1")).unwrap();

    let mut admitted = 0usize;
    let mut refused = 0usize;
    for (ei, env_tenant) in TENANTS.iter().enumerate() {
        let env = carrier_envelope("alice", &alice, env_tenant, payload.clone());
        for (ci, ctx_tenant) in TENANTS.iter().enumerate() {
            let prep_calls = Arc::new(AtomicUsize::new(0));
            let mut pipeline = AdmissionPipeline::new(
                gate(),
                Arc::new(AllowReauth),
                Arc::new(MemoryOperationLedger::new()),
                Arc::new(MemoryOutboxJournal::new()),
            );
            pipeline.register_prepare(Arc::new(CountingPrepare {
                id: HookId::new("htp").unwrap(),
                calls: prep_calls.clone(),
            }));
            let admission = HostedImportAdmission::new(pipeline);
            let ctx = AdmissionContext::new("alice", *ctx_tenant, "admission:write").unwrap();
            let op_id = OperationId::new(format!("hosted-mt-{ei}-{ci}")).unwrap();
            let commits = AtomicUsize::new(0);

            let res = admission.admit_import(op_id, &env, false, &ctx, |_exp, ver| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(ver.object_count())
            });
            if env_tenant == ctx_tenant {
                assert!(matches!(
                    res.unwrap(),
                    HostedImportAdmissionOutcome::Committed { result: 1, .. }
                ));
                assert_eq!(prep_calls.load(Ordering::SeqCst), 1);
                assert_eq!(commits.load(Ordering::SeqCst), 1);
                admitted += 1;
            } else {
                let err = res.unwrap_err();
                assert_eq!(err.stage(), "gate");
                assert_eq!(err.class(), "unauthorized");
                assert_eq!(prep_calls.load(Ordering::SeqCst), 0);
                assert_eq!(commits.load(Ordering::SeqCst), 0);
                refused += 1;
            }
        }
    }
    assert_eq!(admitted, 3);
    assert_eq!(refused, 6);
}
