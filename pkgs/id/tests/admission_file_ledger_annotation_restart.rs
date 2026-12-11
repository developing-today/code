#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, FileOperationLedger, HookId, MemoryOperationLedger,
    MemoryOutboxJournal, OperationId, OperationLedger, OutboxEvent, OutboxHook, PipelineOutcome,
    PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
};
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/atlas";
const TENANT_A: &str = "tenant-a";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn signed_env(signer: &str, k: &SigningKey, tenant: &str, payload: Vec<u8>) -> Envelope {
    let body = Body {
        domain: DOMAIN.to_string(),
        context: tenant.to_string(),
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

fn ctx(principal: &str, tenant: &str) -> AdmissionContext {
    AdmissionContext::new(principal, tenant, "admission:write").unwrap()
}

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

fn gate_alice() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

struct FlexReauth {
    epoch: AtomicU64,
    revoked: AtomicBool,
    calls: AtomicUsize,
}

impl FlexReauth {
    fn new(epoch: u64) -> Arc<Self> {
        Arc::new(Self {
            epoch: AtomicU64::new(epoch),
            revoked: AtomicBool::new(false),
            calls: AtomicUsize::new(0),
        })
    }
}

impl Reauthorizer for FlexReauth {
    fn policy_epoch(&self) -> u64 {
        self.epoch.load(Ordering::SeqCst)
    }
    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.revoked.load(Ordering::SeqCst) {
            Err(AdmissionRejection::Policy {
                problem: "revoked".to_string(),
            })
        } else {
            Ok(())
        }
    }
}

struct AnnPrep(HookId);
impl PrepareHook for AnnPrep {
    fn id(&self) -> &HookId {
        &self.0
    }
    fn namespace(&self) -> &str {
        "persist"
    }
    fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
        PrepareDecision::Annotate(vec![
            Annotation::new("persist", "tag", b"batch8".to_vec()).unwrap(),
        ])
    }
}

#[test]
fn file_operation_ledger_preserves_annotations_across_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let ledger_dir = tmp.path().join("ledger");
    let env = signed_env("alice", &key(11), TENANT_A, b"ann-restart".to_vec());

    {
        let mut pipeline = AdmissionPipeline::new(
            gate_alice(),
            FlexReauth::new(1),
            Arc::new(FileOperationLedger::new(&ledger_dir)),
            Arc::new(MemoryOutboxJournal::new()),
        );
        pipeline.register_prepare(Arc::new(AnnPrep(HookId::new("ann-p").unwrap())));
        let _ = pipeline
            .run(
                op("st-ann-rst-1"),
                &env,
                &ctx("alice", TENANT_A),
                |_| Ok(()),
            )
            .unwrap();
    }

    let ledger = FileOperationLedger::new(&ledger_dir);
    let rec = ledger.entry(&op("st-ann-rst-1")).unwrap();
    assert_eq!(rec.annotations.len(), 1);
    assert_eq!(rec.annotations[0].value(), b"batch8");
}
