#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, FileOutboxJournal, HookId, MemoryOperationLedger,
    MemoryOutboxJournal, OpState, OperationId, OperationLedger, OutboxEvent, OutboxHook,
    PipelineOutcome, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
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
}

impl FlexReauth {
    fn new(epoch: u64) -> Arc<Self> {
        Arc::new(Self {
            epoch: AtomicU64::new(epoch),
            revoked: AtomicBool::new(false),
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
        if self.revoked.load(Ordering::SeqCst) {
            Err(AdmissionRejection::Policy {
                problem: "revoked".to_string(),
            })
        } else {
            Ok(())
        }
    }
}

struct CountOutbox {
    id: HookId,
    n: Arc<AtomicUsize>,
}

impl OutboxHook for CountOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        self.n.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

#[test]
fn failed_commit_does_not_leak_ledger_or_outbox_and_can_retry() {
    let ledger = Arc::new(MemoryOperationLedger::new());
    let n = Arc::new(AtomicUsize::new(0));
    let mut pipeline = AdmissionPipeline::new(
        gate_alice(),
        FlexReauth::new(1),
        ledger.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_outbox(Arc::new(CountOutbox {
        id: HookId::new("ob").unwrap(),
        n: n.clone(),
    }));

    let env = signed_env("alice", &key(11), TENANT_A, b"commit-err".to_vec());
    let err = pipeline
        .run(op("op-ce"), &env, &ctx("alice", TENANT_A), |_| {
            Err("disk full".to_string())
        })
        .unwrap_err();
    assert_eq!(err.stage(), "commit");
    // A commit failure keeps the ledger entry Admitted: the outcome is
    // unknown and the operation stays resumable (production contract;
    // merged sibling friend_envelope_commit_error_rollback.rs asserts
    // exactly this). The retry below resumes from that entry.
    let entry = ledger
        .entry(&op("op-ce"))
        .expect("failed-commit operation is recorded in the ledger");
    assert_eq!(entry.state, OpState::Admitted);
    assert_eq!(n.load(Ordering::SeqCst), 0);

    let ok = pipeline
        .run(op("op-ce"), &env, &ctx("alice", TENANT_A), |_| Ok(()))
        .unwrap();
    assert!(matches!(ok, PipelineOutcome::Committed { .. }));
    assert!(ledger.entry(&op("op-ce")).is_some());
    assert_eq!(n.load(Ordering::SeqCst), 1);
}
