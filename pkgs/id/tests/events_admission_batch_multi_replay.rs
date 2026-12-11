#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::sync::Arc;

use common::ingest::MemStorage;
use ed25519_dalek::SigningKey;
use id::admission::{
    AdmissionPipeline, MemoryOperationLedger, MemoryOutboxJournal, OperationId, OperationLedger,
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
use id::waiting::WaitingLimits;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use p2panda_core::{Hash, SeqNum, SigningKey as ChainSigningKey};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const TENANT_A: &str = "tenant-a";
const TENANT_B: &str = "tenant-b";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn chain_key(seed: u8) -> ChainSigningKey {
    ChainSigningKey::from_bytes(&[seed; 32])
}

fn make_event(k: &ChainSigningKey, seq: SeqNum, backlink: Option<Hash>, _payload: &[u8]) -> Event {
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
    sign(k, seq, backlink, None, ext).unwrap()
}

fn carrier(domain: &str, signer: &str, k: &SigningKey, tenant: &str, payload: Vec<u8>) -> Envelope {
    let body = Body {
        domain: domain.to_string(),
        context: tenant.to_string(),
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

fn ctx(principal: &str, tenant: &str) -> AdmissionContext {
    AdmissionContext::new(principal, tenant, "admission:write").unwrap()
}

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

fn gate_alice() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(41).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([EVENTS_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

struct AllowReauth;

impl Reauthorizer for AllowReauth {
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
fn events_admission_three_item_batch_commits_and_replays_idempotently() {
    let pipeline = AdmissionPipeline::new(
        gate_alice(),
        Arc::new(AllowReauth),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    let admission = EventsAdmission::new(pipeline);
    let storage = MemStorage::default();
    let mut store = EventStore::open_with(&storage, WaitingLimits::default(), 0).unwrap();

    let ck = chain_key(41);
    let e0 = make_event(&ck, 0, None, b"b0");
    let e1 = make_event(&ck, 1, Some(e0.id), b"b1");
    let e2 = make_event(&ck, 2, Some(e1.id), b"b2");
    let env0 = carrier(EVENTS_DOMAIN, "alice", &key(41), TENANT_A, e0.bytes.clone());
    let env1 = carrier(EVENTS_DOMAIN, "alice", &key(41), TENANT_A, e1.bytes.clone());
    let env2 = carrier(EVENTS_DOMAIN, "alice", &key(41), TENANT_A, e2.bytes.clone());
    let c = ctx("alice", TENANT_A);

    let items = vec![
        BatchAdmissionItem::new(op("eb-0"), &env0, &c),
        BatchAdmissionItem::new(op("eb-1"), &env1, &c),
        BatchAdmissionItem::new(op("eb-2"), &env2, &c),
    ];
    let first = admission.admit_batch(&mut store, &items, 0);
    assert_eq!(first.len(), 3);
    assert!(
        first
            .iter()
            .all(|o| matches!(o, Ok(EventsAdmissionOutcome::Committed { .. })))
    );

    let replay_items = vec![
        BatchAdmissionItem::new(op("eb-0"), &env0, &c),
        BatchAdmissionItem::new(op("eb-1"), &env1, &c),
        BatchAdmissionItem::new(op("eb-2"), &env2, &c),
    ];
    let replay = admission.admit_batch(&mut store, &replay_items, 0);
    assert_eq!(replay.len(), 3);
    assert!(
        replay
            .iter()
            .all(|o| matches!(o, Ok(EventsAdmissionOutcome::AlreadyCommitted { .. })))
    );
}
