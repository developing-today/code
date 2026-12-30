//! Three-item batch causal ordering oracle for `EventsAdmission::admit_batch_shared` (P-WR-02, issue #10192).
//!
//! ## ABI.md Boundary Note
//! Batch causal-ordering oracle tests for `EventsAdmission::admit_batch_shared` operate purely in Rust and do not define or invoke Roc host ABI shims.
//! Canonical Roc host ABI specifications and platform bindings live in:
//! - `pkgs/id/examples/roc-world/ABI.md` (`pkgs/id/examples/roc-world/platform.roc`)
//! - `pkgs/id/examples/roc-web-wasm/ABI.md` (`pkgs/id/examples/roc-web-wasm/platform.roc`)
//! - `pkgs/id/examples/roc-stdio/platform.roc`
//! Verified zero FFI/binding drift at commit `fcfa98158e66d48d5f28744afd0c94fceb97d2b8` (Refs #20792, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use common::ingest::MemStorage;
use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, Annotation, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    OperationLedger, OutboxEvent, OutboxHook, PrepareDecision, PrepareHook, PrepareInput,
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

#[test]
fn three_item_batch_commits_all_events_in_causal_order() {
    let ledger = Arc::new(MemoryOperationLedger::new());
    let pipeline = AdmissionPipeline::new(
        gate_alice(),
        Arc::new(AlwaysAllow),
        ledger.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    );
    let admission = EventsAdmission::new(pipeline);
    let alice = key(11);
    let c = ctx("alice");
    let ev1 = signed_event(11, 0, None);
    let ev2 = signed_event(11, 1, Some(ev1.id));
    let ev3 = signed_event(11, 2, Some(ev2.id));
    let e1 = carrier("alice", &alice, &ev1);
    let e2 = carrier("alice", &alice, &ev2);
    let e3 = carrier("alice", &alice, &ev3);
    let items = [
        BatchAdmissionItem::new(op("op-1"), &e1, &c),
        BatchAdmissionItem::new(op("op-2"), &e2, &c),
        BatchAdmissionItem::new(op("op-3"), &e3, &c),
    ];
    let storage = MemStorage::default();
    let store = EventStore::open_with(&storage, WaitingLimits::default(), 0).unwrap();
    let shared = SharedEventStore::new(store);
    let outcomes = admission.admit_batch_shared(&shared, &items, 1_000);
    assert_eq!(outcomes.len(), 3);
    for out in outcomes {
        assert!(matches!(
            out.unwrap(),
            EventsAdmissionOutcome::Committed {
                ingest: Ingest::Accepted { .. },
                ..
            }
        ));
    }
    assert!(ledger.entry(&op("op-1")).is_some());
    assert!(ledger.entry(&op("op-2")).is_some());
    assert!(ledger.entry(&op("op-3")).is_some());
}
