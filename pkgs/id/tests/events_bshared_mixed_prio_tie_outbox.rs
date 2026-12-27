//! Mixed priority and lexical tie-break OutboxHook oracle for `EventsAdmission::admit_batch_shared` (P-WR-02, issue #10192).
//!
//! ABI.md drift-audit note (Run 134, 2026-12-27T19:26:23Z, Refs #20792, Refs #20785).
//! Audited against pkgs/id/examples/roc-world/ABI.md, pkgs/id/examples/roc-web-wasm/ABI.md,
//! and Roc platform bindings (roc-world, roc-web-wasm, roc-stdio).
//! Scope: pure safe Rust EventsAdmission::admit_batch_shared OutboxHook oracle test;
//! zero unsafe, zero FFI exports, zero Roc host ABI shims, and zero drift at 785d2983.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use common::ingest::MemStorage;
use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    OutboxEvent, OutboxHook, PrepareDecision, PrepareHook, PrepareInput, Reauthorizer,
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

struct TieOutbox {
    id: HookId,
    prio: i32,
    order: Arc<Mutex<Vec<String>>>,
}

impl OutboxHook for TieOutbox {
    fn id(&self) -> &HookId {
        &self.id
    }
    fn priority(&self) -> i32 {
        self.prio
    }
    fn deliver(&self, _event: &OutboxEvent) -> Result<(), String> {
        self.order.lock().unwrap().push(self.id.as_str().to_owned());
        Ok(())
    }
}

#[test]
fn outbox_hooks_break_priority_ties_lexically_by_hook_id() {
    let order = Arc::new(Mutex::new(Vec::new()));
    let mut pipeline = AdmissionPipeline::new(
        gate_alice(),
        Arc::new(AlwaysAllow),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    for (name, prio) in [("tie-c", 5), ("first", -1), ("tie-a", 5), ("tie-b", 5)] {
        pipeline.register_outbox(Arc::new(TieOutbox {
            id: HookId::new(name).unwrap(),
            prio,
            order: order.clone(),
        }));
    }
    let admission = EventsAdmission::new(pipeline);
    let alice = key(11);
    let c = ctx("alice");
    let ev_env = signed_event(11, 0, None);
    let env = carrier("alice", &alice, &ev_env);
    let storage = MemStorage::default();
    let store = EventStore::open_with(&storage, WaitingLimits::default(), 0).unwrap();
    let shared = SharedEventStore::new(store);
    let items = [BatchAdmissionItem::new(op("op-tie-out"), &env, &c)];
    let mut outcomes = admission.admit_batch_shared(&shared, &items, 1_000);
    let res = outcomes.pop().unwrap();
    assert!(matches!(
        res.unwrap(),
        EventsAdmissionOutcome::Committed { .. }
    ));
    assert_eq!(
        *order.lock().unwrap(),
        vec!["first", "tie-a", "tie-b", "tie-c"]
    );
}
