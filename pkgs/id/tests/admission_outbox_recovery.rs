//! Crash-recovery and partial-delivery outbox oracles for
//! `FileOutboxJournal` and `AdmissionPipeline::retry_outbox` (issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, FileOperationLedger, FileOutboxJournal, HookId, OperationId, OutboxEvent,
    OutboxHook, PipelineOutcome, Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/outbox-recovery/test";

struct AlwaysOk;
impl Reauthorizer for AlwaysOk {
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

struct CountingOutbox {
    id: HookId,
    fail: Arc<AtomicBool>,
    count: Arc<AtomicUsize>,
}

impl OutboxHook for CountingOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        if self.fail.load(Ordering::SeqCst) {
            Err("down".to_string())
        } else {
            self.count.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }
}

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

fn ctx() -> AdmissionContext {
    AdmissionContext::new("alice", "tenant-a", "admission:write").unwrap()
}

fn carrier(payload: &[u8]) -> Envelope {
    let k = key(11);
    let body = Body {
        domain: DOMAIN.to_string(),
        context: "tenant-a".to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "alice".to_string(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload.to_vec(), &k).unwrap()
}

#[test]
fn partial_outbox_failure_retries_only_failed_hook_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let ledger_path = dir.path().join("admission-ledger");
    let outbox_path = dir.path().join("admission-outbox");

    let count_a = Arc::new(AtomicUsize::new(0));
    let count_b = Arc::new(AtomicUsize::new(0));
    let fail_b = Arc::new(AtomicBool::new(true));

    {
        let mut p1 = AdmissionPipeline::new(
            gate(),
            Arc::new(AlwaysOk),
            Arc::new(FileOperationLedger::new(&ledger_path)),
            Arc::new(FileOutboxJournal::new(&outbox_path)),
        );
        p1.register_outbox(Arc::new(CountingOutbox {
            id: HookId::new("hook-a").unwrap(),
            fail: Arc::new(AtomicBool::new(false)),
            count: count_a.clone(),
        }));
        p1.register_outbox(Arc::new(CountingOutbox {
            id: HookId::new("hook-b").unwrap(),
            fail: fail_b.clone(),
            count: count_b.clone(),
        }));

        let env = carrier(b"payload-1");
        let out = p1
            .run(OperationId::new("op-ob-1").unwrap(), &env, &ctx(), |_| {
                Ok(())
            })
            .unwrap();
        let PipelineOutcome::Committed { pending_outbox, .. } = out else {
            panic!("expected Committed");
        };
        assert_eq!(count_a.load(Ordering::SeqCst), 1);
        assert_eq!(count_b.load(Ordering::SeqCst), 0);
        assert_eq!(pending_outbox.len(), 1);
        assert_eq!(pending_outbox[0].as_str(), "hook-b");
    }

    // Simulated restart: hook-b recovers; retry_outbox delivers hook-b
    // once and must NOT double-deliver hook-a.
    fail_b.store(false, Ordering::SeqCst);
    let mut p2 = AdmissionPipeline::new(
        gate(),
        Arc::new(AlwaysOk),
        Arc::new(FileOperationLedger::new(&ledger_path)),
        Arc::new(FileOutboxJournal::new(&outbox_path)),
    );
    p2.register_outbox(Arc::new(CountingOutbox {
        id: HookId::new("hook-a").unwrap(),
        fail: Arc::new(AtomicBool::new(false)),
        count: count_a.clone(),
    }));
    p2.register_outbox(Arc::new(CountingOutbox {
        id: HookId::new("hook-b").unwrap(),
        fail: fail_b,
        count: count_b.clone(),
    }));

    assert!(p2.retry_outbox().unwrap().is_empty());
    assert_eq!(
        count_a.load(Ordering::SeqCst),
        1,
        "hook-a must not redeliver"
    );
    assert_eq!(count_b.load(Ordering::SeqCst), 1, "hook-b delivered once");

    // Second retry is a clean no-op.
    assert!(p2.retry_outbox().unwrap().is_empty());
    assert_eq!(count_b.load(Ordering::SeqCst), 1);
}
