#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, FileOperationLedger, FileOutboxJournal, HookId,
    MemoryOperationLedger, MemoryOutboxJournal, OperationId, OperationLedger, OutboxEvent,
    OutboxHook, PipelineOutcome, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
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

fn signed_env(signer: &str, k: &SigningKey, payload: Vec<u8>) -> Envelope {
    let body = Body {
        domain: DOMAIN.to_string(),
        context: TENANT_A.to_string(),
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

fn ctx(principal: &str) -> AdmissionContext {
    AdmissionContext::new(principal, TENANT_A, "admission:write").unwrap()
}

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

fn gate_alice() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(31).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

struct AllowReauth(AtomicU64);

impl AllowReauth {
    fn new(epoch: u64) -> Arc<Self> {
        Arc::new(Self(AtomicU64::new(epoch)))
    }
}

impl Reauthorizer for AllowReauth {
    fn policy_epoch(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

struct ToggleOutbox {
    id: HookId,
    fail: Arc<AtomicBool>,
    delivered: Arc<AtomicUsize>,
}

impl OutboxHook for ToggleOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        if self.fail.load(Ordering::SeqCst) {
            Err("offline".to_string())
        } else {
            self.delivered.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }
}

#[test]
fn file_outbox_journal_recovers_only_undelivered_hook_after_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let ledger_dir = tmp.path().join("ledger");
    let outbox_dir = tmp.path().join("outbox");
    let ok_count = Arc::new(AtomicUsize::new(0));
    let flaky_count = Arc::new(AtomicUsize::new(0));
    let env = signed_env("alice", &key(31), b"partial-restart".to_vec());

    {
        let mut pipeline = AdmissionPipeline::new(
            gate_alice(),
            AllowReauth::new(1),
            Arc::new(FileOperationLedger::new(&ledger_dir)),
            Arc::new(FileOutboxJournal::new(&outbox_dir)),
        );
        pipeline.register_outbox(Arc::new(ToggleOutbox {
            id: HookId::new("ok-hook").unwrap(),
            fail: Arc::new(AtomicBool::new(false)),
            delivered: ok_count.clone(),
        }));
        pipeline.register_outbox(Arc::new(ToggleOutbox {
            id: HookId::new("flaky-hook").unwrap(),
            fail: Arc::new(AtomicBool::new(true)),
            delivered: flaky_count.clone(),
        }));
        let out = pipeline
            .run(op("fo-part-1"), &env, &ctx("alice"), |_| Ok(()))
            .unwrap();
        assert!(
            matches!(out, PipelineOutcome::Committed { pending_outbox, .. } if pending_outbox.len() == 1)
        );
    }

    let mut pipeline = AdmissionPipeline::new(
        gate_alice(),
        AllowReauth::new(1),
        Arc::new(FileOperationLedger::new(&ledger_dir)),
        Arc::new(FileOutboxJournal::new(&outbox_dir)),
    );
    pipeline.register_outbox(Arc::new(ToggleOutbox {
        id: HookId::new("ok-hook").unwrap(),
        fail: Arc::new(AtomicBool::new(false)),
        delivered: ok_count.clone(),
    }));
    pipeline.register_outbox(Arc::new(ToggleOutbox {
        id: HookId::new("flaky-hook").unwrap(),
        fail: Arc::new(AtomicBool::new(false)),
        delivered: flaky_count.clone(),
    }));

    assert!(pipeline.retry_outbox().unwrap().is_empty());
    assert_eq!(ok_count.load(Ordering::SeqCst), 1);
    assert_eq!(flaky_count.load(Ordering::SeqCst), 1);
}
