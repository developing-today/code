//! Multi-operation durable outbox queuing and restart drain oracle
//! (issue #10192).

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
const DOMAIN: &str = "id/outbox-multi/test";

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

struct FlakyOutbox {
    id: HookId,
    fail: Arc<AtomicBool>,
    delivered: Arc<AtomicUsize>,
}

impl OutboxHook for FlakyOutbox {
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
fn five_committed_ops_drain_all_pending_deliveries_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let ledger = dir.path().join("admission-ledger");
    let outbox = dir.path().join("admission-outbox");
    let fail = Arc::new(AtomicBool::new(true));
    let delivered = Arc::new(AtomicUsize::new(0));

    {
        let mut p1 = AdmissionPipeline::new(
            gate(),
            Arc::new(AlwaysOk),
            Arc::new(FileOperationLedger::new(&ledger)),
            Arc::new(FileOutboxJournal::new(&outbox)),
        );
        p1.register_outbox(Arc::new(FlakyOutbox {
            id: HookId::new("webhook").unwrap(),
            fail: fail.clone(),
            delivered: delivered.clone(),
        }));
        for i in 0..5 {
            let out = p1
                .run(
                    OperationId::new(format!("op-multi-{i}")).unwrap(),
                    &carrier(format!("msg-{i}").as_bytes()),
                    &ctx(),
                    |_| Ok(()),
                )
                .unwrap();
            let PipelineOutcome::Committed { pending_outbox, .. } = out else {
                panic!("expected Committed");
            };
            assert_eq!(pending_outbox.len(), 1);
        }
        assert_eq!(delivered.load(Ordering::SeqCst), 0);
    }

    fail.store(false, Ordering::SeqCst);
    let mut p2 = AdmissionPipeline::new(
        gate(),
        Arc::new(AlwaysOk),
        Arc::new(FileOperationLedger::new(&ledger)),
        Arc::new(FileOutboxJournal::new(&outbox)),
    );
    p2.register_outbox(Arc::new(FlakyOutbox {
        id: HookId::new("webhook").unwrap(),
        fail,
        delivered: delivered.clone(),
    }));
    assert!(p2.retry_outbox().unwrap().is_empty());
    assert_eq!(delivered.load(Ordering::SeqCst), 5);
    assert!(p2.retry_outbox().unwrap().is_empty());
    assert_eq!(delivered.load(Ordering::SeqCst), 5);
}
