//! Sequential multi-operation ledger independence oracle for `EventsAdmission` (P-WR-02, issue #10192).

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
use id::events_admission::{EVENTS_DOMAIN, EventsAdmission, EventsAdmissionOutcome};
use id::waiting::WaitingLimits;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use p2panda_core::{Hash, SeqNum, SigningKey as ChainSigningKey};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn signed_event(seed: u8, seq: SeqNum, backlink: Option<Hash>, body: Option<&[u8]>) -> Event {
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
    sign(&ck, seq, backlink, body, ext).unwrap()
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
fn three_sequential_operations_commit_independently() {
    let ledger = Arc::new(MemoryOperationLedger::new());
    let pipeline = AdmissionPipeline::new(
        gate_alice(),
        Arc::new(AlwaysAllow),
        ledger.clone(),
        Arc::new(MemoryOutboxJournal::new()),
    );
    let admission = EventsAdmission::new(pipeline);
    let alice = key(11);
    let b1: &[u8] = b"seq-body-1";
    let b2: &[u8] = b"seq-body-2";
    let b3: &[u8] = b"seq-body-3";
    let ev1 = signed_event(11, 0, None, Some(b1));
    let ev2 = signed_event(11, 1, Some(ev1.id), Some(b2));
    let ev3 = signed_event(11, 2, Some(ev2.id), Some(b3));
    let e1 = carrier("alice", &alice, &ev1);
    let e2 = carrier("alice", &alice, &ev2);
    let e3 = carrier("alice", &alice, &ev3);
    let storage = MemStorage::default();
    let mut store = EventStore::open_with(&storage, WaitingLimits::default(), 0).unwrap();
    assert!(matches!(
        admission
            .admit_with_body(&mut store, op("op-1"), &e1, Some(b1), &ctx("alice"), 1_000)
            .unwrap(),
        EventsAdmissionOutcome::Committed {
            ingest: Ingest::Accepted { .. },
            ..
        }
    ));
    assert!(matches!(
        admission
            .admit_with_body(&mut store, op("op-2"), &e2, Some(b2), &ctx("alice"), 1_001)
            .unwrap(),
        EventsAdmissionOutcome::Committed {
            ingest: Ingest::Accepted { .. },
            ..
        }
    ));
    assert!(matches!(
        admission
            .admit_with_body(&mut store, op("op-3"), &e3, Some(b3), &ctx("alice"), 1_002)
            .unwrap(),
        EventsAdmissionOutcome::Committed {
            ingest: Ingest::Accepted { .. },
            ..
        }
    ));
    assert!(ledger.entry(&op("op-1")).is_some());
    assert!(ledger.entry(&op("op-2")).is_some());
    assert!(ledger.entry(&op("op-3")).is_some());
}
