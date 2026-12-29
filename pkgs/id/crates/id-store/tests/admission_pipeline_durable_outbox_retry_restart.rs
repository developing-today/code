//! Durable FileOutboxJournal retry-after-restart oracle for `AdmissionPipeline::run` (issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_store::admission::{
    AdmissionPipeline, Annotation, FileOperationLedger, FileOutboxJournal, HookId,
    MemoryOperationLedger, MemoryOutboxJournal, OperationId, OutboxEvent, OutboxHook,
    PipelineOutcome, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/pipeline/oracle";
const TENANT_A: &str = "tenant-a";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn carrier(signer: &str, k: &SigningKey, payload: &[u8]) -> Envelope {
    let body = Body {
        domain: DOMAIN.to_owned(),
        context: TENANT_A.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer.to_owned(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(RAW, payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload.to_vec(), k).unwrap()
}

fn ctx(principal: &str) -> AdmissionContext {
    AdmissionContext::new(principal, TENANT_A, "admission:write").unwrap()
}

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

fn gate_alice() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_owned()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

struct AlwaysAllow;
impl Reauthorizer for AlwaysAllow {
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

struct ControlledOutbox {
    id: HookId,
    fail: bool,
    calls: Arc<AtomicUsize>,
}

impl OutboxHook for ControlledOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fail {
            Err("down before restart".to_owned())
        } else {
            Ok(())
        }
    }
}

#[test]
fn durable_outbox_pending_entry_drains_cleanly_after_restart() {
    let durable_dir = tempfile::tempdir().unwrap();
    let ledger_dir = durable_dir.path().join("ledger");
    let outbox_dir = durable_dir.path().join("outbox");

    let calls_before = Arc::new(AtomicUsize::new(0));
    let mut pipeline = AdmissionPipeline::new(
        gate_alice(),
        Arc::new(AlwaysAllow),
        Arc::new(FileOperationLedger::new(&ledger_dir)),
        Arc::new(FileOutboxJournal::new(&outbox_dir)),
    );
    pipeline.register_outbox(Arc::new(ControlledOutbox {
        id: HookId::new("sink").unwrap(),
        fail: true,
        calls: calls_before.clone(),
    }));
    let alice = key(11);
    let c = ctx("alice");
    let env = carrier("alice", &alice, b"payload-1");
    let res = pipeline.run(op("op-dur-retry"), &env, &c, |_c| Ok(()));
    let PipelineOutcome::Committed { pending_outbox, .. } = res.unwrap() else {
        panic!("expected Committed outcome");
    };
    assert_eq!(pending_outbox, vec![HookId::new("sink").unwrap()]);
    assert_eq!(calls_before.load(Ordering::SeqCst), 1);
    drop(pipeline);

    let calls_after = Arc::new(AtomicUsize::new(0));
    let mut p2 = AdmissionPipeline::new(
        gate_alice(),
        Arc::new(AlwaysAllow),
        Arc::new(FileOperationLedger::new(&ledger_dir)),
        Arc::new(FileOutboxJournal::new(&outbox_dir)),
    );
    p2.register_outbox(Arc::new(ControlledOutbox {
        id: HookId::new("sink").unwrap(),
        fail: false,
        calls: calls_after.clone(),
    }));
    let remaining = p2.retry_outbox().unwrap();
    assert!(remaining.is_empty());
    assert_eq!(calls_after.load(Ordering::SeqCst), 1);
}
