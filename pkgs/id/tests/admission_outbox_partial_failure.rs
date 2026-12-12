#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, FileOutboxJournal, HookId, MemoryOperationLedger,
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

struct SelectiveOutbox {
    id: HookId,
    fail: Arc<AtomicBool>,
    calls: Arc<AtomicUsize>,
}

impl OutboxHook for SelectiveOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        if self.fail.load(Ordering::SeqCst) {
            Err("middle hook failed".to_string())
        } else {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }
}

#[test]
fn partial_outbox_failure_retries_only_failed_hook() {
    let ok1 = Arc::new(AtomicUsize::new(0));
    let ok2 = Arc::new(AtomicUsize::new(0));
    let ok3 = Arc::new(AtomicUsize::new(0));
    let fail2 = Arc::new(AtomicBool::new(true));

    let mut pipeline = AdmissionPipeline::new(
        gate_alice(),
        FlexReauth::new(1),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_outbox(Arc::new(SelectiveOutbox {
        id: HookId::new("h1").unwrap(),
        fail: Arc::new(AtomicBool::new(false)),
        calls: ok1.clone(),
    }));
    pipeline.register_outbox(Arc::new(SelectiveOutbox {
        id: HookId::new("h2").unwrap(),
        fail: fail2.clone(),
        calls: ok2.clone(),
    }));
    pipeline.register_outbox(Arc::new(SelectiveOutbox {
        id: HookId::new("h3").unwrap(),
        fail: Arc::new(AtomicBool::new(false)),
        calls: ok3.clone(),
    }));

    let env = signed_env("alice", &key(11), TENANT_A, b"partial-ob".to_vec());
    let out = pipeline
        .run(op("op-pob"), &env, &ctx("alice", TENANT_A), |_| Ok(()))
        .unwrap();
    match out {
        PipelineOutcome::Committed { pending_outbox, .. } => {
            assert_eq!(pending_outbox, vec![HookId::new("h2").unwrap()]);
        }
        PipelineOutcome::AlreadyCommitted { .. } => panic!("unexpected replay"),
    }
    assert_eq!(ok1.load(Ordering::SeqCst), 1);
    assert_eq!(ok2.load(Ordering::SeqCst), 0);
    assert_eq!(ok3.load(Ordering::SeqCst), 1);

    fail2.store(false, Ordering::SeqCst);
    assert!(pipeline.retry_outbox().unwrap().is_empty());
    assert_eq!(ok1.load(Ordering::SeqCst), 1);
    assert_eq!(ok2.load(Ordering::SeqCst), 1);
    assert_eq!(ok3.load(Ordering::SeqCst), 1);
}
