//! Out-of-order causal-chain, multi-author, and duplicate-event batch
//! oracles for `EventsAdmission::admit_batch` (P-WR-02, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::sync::Arc;

use common::ingest::MemStorage;
use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, MemoryOperationLedger, MemoryOutboxJournal, OperationId, Reauthorizer,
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
use id::waiting::WaitingLimits;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use p2panda_core::{Hash, SeqNum, SigningKey as ChainSigningKey};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";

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

fn carrier(signer: &str, seed: u8, event: &Event) -> Envelope {
    let k = key(seed);
    let body = Body {
        domain: EVENTS_DOMAIN.to_string(),
        context: TENANT_A.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer.to_string(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &event.bytes).unwrap(),
        payload_length: event.bytes.len() as u64,
    };
    Envelope::sign(body, event.bytes.clone(), &k).unwrap()
}

fn admission() -> EventsAdmission {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    dir.register("bob", key(22).verifying_key().to_bytes());
    let gate = AdmissionGate::new(
        GatePolicy::admitting([EVENTS_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    );
    let pipeline = AdmissionPipeline::new(
        gate,
        Arc::new(AlwaysOk),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    EventsAdmission::new(pipeline)
}

fn ctx(principal: &str) -> AdmissionContext {
    AdmissionContext::new(principal, TENANT_A, "admission:write").unwrap()
}

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

#[test]
fn out_of_order_batch_releases_waiting_child_when_parent_arrives() {
    let adm = admission();
    let storage = MemStorage::default();
    let mut store = EventStore::open_with(&storage, WaitingLimits::default(), 0).unwrap();

    let a0 = signed_event(11, 0, None);
    let a1 = signed_event(11, 1, Some(a0.id));
    let b0 = signed_event(22, 0, None);

    let env_a0 = carrier("alice", 11, &a0);
    let env_a1 = carrier("alice", 11, &a1);
    let env_b0 = carrier("bob", 22, &b0);

    let ctx_a = ctx("alice");
    let ctx_b = ctx("bob");

    // Present a1 before a0, interleaved with bob's b0, plus duplicate a0 under fresh op.
    let items = [
        BatchAdmissionItem::new(op("op-a1"), &env_a1, &ctx_a),
        BatchAdmissionItem::new(op("op-b0"), &env_b0, &ctx_b),
        BatchAdmissionItem::new(op("op-a0"), &env_a0, &ctx_a),
        BatchAdmissionItem::new(op("op-a0-dup"), &env_a0, &ctx_a),
    ];

    let out = adm.admit_batch(&mut store, &items, 0);
    assert!(matches!(
        &out[0],
        Ok(EventsAdmissionOutcome::Committed {
            ingest: Ingest::Waiting { id, .. },
            ..
        }) if *id == a1.id
    ));
    assert!(matches!(
        &out[1],
        Ok(EventsAdmissionOutcome::Committed {
            ingest: Ingest::Accepted { id, .. },
            ..
        }) if *id == b0.id
    ));
    assert!(matches!(
        &out[2],
        Ok(EventsAdmissionOutcome::Committed {
            ingest: Ingest::Accepted { id, .. },
            ..
        }) if *id == a0.id
    ));
    assert!(matches!(
        &out[3],
        Ok(EventsAdmissionOutcome::Committed {
            ingest: Ingest::Duplicate { id, .. },
            ..
        }) if *id == a0.id
    ));

    // Both a0 and previously waiting a1 are now applied, alongside b0.
    assert!(store.event_applied(&a0.id).unwrap());
    assert!(store.event_applied(&a1.id).unwrap());
    assert!(store.event_applied(&b0.id).unwrap());
    assert_eq!(store.waiting_len(), 0);
}
