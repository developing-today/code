#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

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

use id::admission::{FileOperationLedger, FileOutboxJournal};

struct CntOut(HookId, Arc<AtomicUsize>);
impl OutboxHook for CntOut {
    fn id(&self) -> &HookId { &self.0 }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        self.1.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

#[test]
fn file_outbox_clean_delivery_stays_noop_after_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let ldir = tmp.path().join("ledger");
    let odir = tmp.path().join("outbox");
    let cnt = Arc::new(AtomicUsize::new(0));
    let env = carrier("alice", 11, TENANT_A, b"noop-restart".to_vec());

    {
        let mut p = AdmissionPipeline::new(
            gate(),
            Arc::new(AllowReauth),
            Arc::new(FileOperationLedger::new(&ldir)),
            Arc::new(FileOutboxJournal::new(&odir)),
        );
        p.add_outbox_hook(Arc::new(CntOut(HookId::new("o1").unwrap(), cnt.clone())));
        let _ = p.admit(op("st-fonr-1"), &env, &ctx("alice", TENANT_A), |_| Ok::<_, String>(())).unwrap();
        assert_eq!(cnt.load(Ordering::SeqCst), 1);
    }

    let mut p2 = AdmissionPipeline::new(
        gate(),
        Arc::new(AllowReauth),
        Arc::new(FileOperationLedger::new(&ldir)),
        Arc::new(FileOutboxJournal::new(&odir)),
    );
    p2.add_outbox_hook(Arc::new(CntOut(HookId::new("o1").unwrap(), cnt.clone())));
    let report = p2.retry_outbox(&op("st-fonr-1")).unwrap();
    assert!(report.delivered.is_empty());
    assert!(report.failed.is_empty());
    assert_eq!(cnt.load(Ordering::SeqCst), 1);
}
