//! Multi-attempt OutboxHook retry convergence oracle for `EventsAdmission::admit_batch_shared` (P-WR-02, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use common::ingest::MemStorage;
use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, HookId, MemoryOperationLedger, MemoryOutboxJournal,
    OperationId, OutboxEvent, OutboxHook, PrepareDecision, PrepareHook, PrepareInput,
    Reauthorizer,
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

struct FailTwiceOutbox {
    id: HookId,
    calls: Arc<AtomicUsize>,
}

impl OutboxHook for FailTwiceOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        if n < 2 {
            Err(format!("attempt {n} failed"))
        } else {
            Ok(())
        }
    }
}

#[test]
fn outbox_hook_converges_after_multiple_retry_attempts() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut pipeline = AdmissionPipeline::new(
        gate_alice(),
        Arc::new(AlwaysAllow),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    pipeline.register_outbox(Arc::new(FailTwiceOutbox {
        id: HookId::new("retry-hook").unwrap(),
        calls: calls.clone(),
    }));
    let admission = EventsAdmission::new(pipeline);
    let alice = key(11);
    let c = ctx("alice");
    let ev_env = signed_event(11, 0, None);
    let env = carrier("alice", &alice, &ev_env);
    let storage = MemStorage::default();
    let store = EventStore::open_with(&storage, WaitingLimits::default(), 0).unwrap();
    let shared = SharedEventStore::new(store);
    let items = [BatchAdmissionItem::new(op("op-mretry"), &env, &c)];
    let mut outcomes = admission.admit_batch_shared(&shared, &items, 1_000);
    let res = outcomes.pop().unwrap();
    let EventsAdmissionOutcome::Committed { pending_outbox, .. } = res.unwrap() else {
        panic!("expected Committed outcome");
    };
    assert_eq!(pending_outbox, vec![HookId::new("retry-hook").unwrap()]);
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    let still_pending = admission.pipeline().retry_outbox().unwrap();
    assert_eq!(still_pending, vec![HookId::new("retry-hook").unwrap()]);
    assert_eq!(calls.load(Ordering::SeqCst), 2);

    let done = admission.pipeline().retry_outbox().unwrap();
    assert!(done.is_empty());
    assert_eq!(calls.load(Ordering::SeqCst), 3);
}
