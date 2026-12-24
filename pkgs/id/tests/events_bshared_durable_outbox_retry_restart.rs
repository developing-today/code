//! Durable FileOutboxJournal retry-after-restart oracle for `EventsAdmission::admit_batch_shared` (P-WR-02, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use common::ingest::MemStorage;
use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, FileOperationLedger, FileOutboxJournal, HookId,
    MemoryOperationLedger, MemoryOutboxJournal, OperationId, OutboxEvent, OutboxHook,
    PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id::chain::{ChainExt, Event, sign};
use id::event_store::{EventStore, Ingest};
use id::events_admission::{
    BatchAdmissionItem, EVENTS_DOMAIN, EventsAdmission, EventsAdmissionOutcome,
};
use id::store_traits::SharedEventStore;
use id::waiting::WaitingLimits;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use p2panda_core::{Hash, SeqNum, SigningKey as ChainSigningKey};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn signed_event(seed: u8, seq: SeqNum, backlink: Option<Hash>) -> Event {
    let ck = ChainSigningKey::from_bytes(&[seed; 32]);
    let ext = ChainExt {
        kind: "message".to_owned(),
        group: None,
        after: Vec::new(),
        tag: None,
        document: None,
        removes: None,
        note: None,
        link: None,
        checkpoint: None,
        rotation: None,
        chat: None,
        anchor: None,
        thread: None,
    };
    sign(&ck, seq, backlink, None, ext).unwrap()
}

fn carrier(signer: &str, k: &SigningKey, event: &Event) -> Envelope {
    let body = Body {
        domain: EVENTS_DOMAIN.to_owned(),
        context: TENANT_A.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer.to_owned(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(RAW, &event.bytes).unwrap(),
        payload_length: event.bytes.len() as u64,
    };
    Envelope::sign(body, event.bytes.clone(), k).unwrap()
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
        GatePolicy::admitting([EVENTS_DOMAIN.to_owned()]),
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
    let admission = EventsAdmission::new(pipeline);
    let alice = key(11);
    let c = ctx("alice");
    let ev_env = signed_event(11, 0, None);
    let env = carrier("alice", &alice, &ev_env);
    let storage = MemStorage::default();
    let store = EventStore::open_with(&storage, WaitingLimits::default(), 0).unwrap();
    let shared = SharedEventStore::new(store);
    let items = [BatchAdmissionItem::new(op("op-dur-retry"), &env, &c)];
    let mut outcomes = admission.admit_batch_shared(&shared, &items, 1_000);
    let res = outcomes.pop().unwrap();
    let EventsAdmissionOutcome::Committed { pending_outbox, .. } = res.unwrap() else {
        panic!("expected Committed outcome");
    };
    assert_eq!(pending_outbox, vec![HookId::new("sink").unwrap()]);
    assert_eq!(calls_before.load(Ordering::SeqCst), 1);
    drop(admission);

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
    let restarted = EventsAdmission::new(p2);
    let remaining = restarted.pipeline().retry_outbox().unwrap();
    assert!(remaining.is_empty());
    assert_eq!(calls_after.load(Ordering::SeqCst), 1);
}
