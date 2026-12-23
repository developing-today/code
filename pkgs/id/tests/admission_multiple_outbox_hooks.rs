//! Multi-outbox deterministic ordering and phased partial-recovery oracle
//! (issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    OutboxEvent, OutboxHook, PipelineOutcome, Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/multi-outbox/test";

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

struct PhasedOutbox {
    id: HookId,
    fail: Arc<AtomicBool>,
    log: Arc<Mutex<Vec<String>>>,
}

impl OutboxHook for PhasedOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        if self.fail.load(Ordering::SeqCst) {
            Err("down".to_string())
        } else {
            self.log.lock().unwrap().push(self.id.as_str().to_string());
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
fn three_outbox_hooks_recover_in_phases_without_duplicate_delivery() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let fail_a = Arc::new(AtomicBool::new(false));
    let fail_b = Arc::new(AtomicBool::new(true));
    let fail_c = Arc::new(AtomicBool::new(true));

    let mut p = AdmissionPipeline::new(
        gate(),
        Arc::new(AlwaysOk),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    // Register out of order: c, a, b.
    p.register_outbox(Arc::new(PhasedOutbox {
        id: HookId::new("c").unwrap(),
        fail: fail_c.clone(),
        log: log.clone(),
    }));
    p.register_outbox(Arc::new(PhasedOutbox {
        id: HookId::new("a").unwrap(),
        fail: fail_a,
        log: log.clone(),
    }));
    p.register_outbox(Arc::new(PhasedOutbox {
        id: HookId::new("b").unwrap(),
        fail: fail_b.clone(),
        log: log.clone(),
    }));

    let ctx = AdmissionContext::new("alice", "tenant-a", "admission:write").unwrap();
    let out = p
        .run(
            OperationId::new("op-phased").unwrap(),
            &carrier(b"p"),
            &ctx,
            |_| Ok(()),
        )
        .unwrap();
    let PipelineOutcome::Committed { pending_outbox, .. } = out else {
        panic!("expected Committed");
    };
    assert_eq!(*log.lock().unwrap(), ["a"]);
    assert_eq!(pending_outbox.len(), 2);

    // Phase 1: b recovers, c still failing.
    fail_b.store(false, Ordering::SeqCst);
    let rem1 = p.retry_outbox().unwrap();
    assert_eq!(rem1.len(), 1);
    assert_eq!(rem1[0].as_str(), "c");
    assert_eq!(*log.lock().unwrap(), ["a", "b"]);

    // Phase 2: c recovers; queue drains completely.
    fail_c.store(false, Ordering::SeqCst);
    assert!(p.retry_outbox().unwrap().is_empty());
    assert_eq!(*log.lock().unwrap(), ["a", "b", "c"]);
}
