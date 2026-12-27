//! Body-carrying `EventsAdmission` matrix over `admit_with_body`,
//! `admit_shared`, and `admit_batch_shared` (P-WR-02, issue #10192).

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
use id::store_traits::SharedEventStore;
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

fn carrier(event: &Event) -> Envelope {
    let k = key(11);
    let body = Body {
        domain: EVENTS_DOMAIN.to_string(),
        context: TENANT_A.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "alice".to_string(),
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

fn ctx() -> AdmissionContext {
    AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap()
}

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

#[test]
fn mixed_shared_batch_accepts_committed_bodies_and_refuses_mismatched_bodies() {
    let adm = admission();
    let storage = MemStorage::default();
    let store = EventStore::open_with(&storage, WaitingLimits::default(), 0).unwrap();
    let shared = SharedEventStore::new(store);

    let body0 = b"committed body zero";
    let ev0 = signed_event(11, 0, None, Some(body0));
    let ev1 = signed_event(11, 1, Some(ev0.id), Some(b"real body one"));
    let ev2 = signed_event(11, 1, Some(ev0.id), None);

    let env0 = carrier(&ev0);
    let env1 = carrier(&ev1);
    let env2 = carrier(&ev2);
    let c = ctx();

    let items = [
        BatchAdmissionItem::with_body(op("op-b0"), &env0, body0, &c),
        // Mismatched body is a decided store refusal, not a gate/commit crash.
        BatchAdmissionItem::with_body(op("op-b1-bad"), &env1, b"wrong body", &c),
        // Valid bodyless event at seq=1 still lands cleanly.
        BatchAdmissionItem::new(op("op-b2"), &env2, &c),
    ];

    let out = adm.admit_batch_shared(&shared, &items, 0);
    assert_eq!(out.len(), 3);
    assert!(matches!(
        &out[0],
        Ok(EventsAdmissionOutcome::Committed {
            ingest: Ingest::Accepted { id, .. },
            ..
        }) if *id == ev0.id
    ));
    assert!(matches!(
        &out[1],
        Ok(EventsAdmissionOutcome::Committed {
            ingest: Ingest::Refused(_),
            ..
        })
    ));
    assert!(matches!(
        &out[2],
        Ok(EventsAdmissionOutcome::Committed {
            ingest: Ingest::Accepted { id, .. },
            ..
        }) if *id == ev2.id
    ));

    assert_eq!(shared.read(|s| Ok(s.event_body(&ev0.id)?)).unwrap(), body0);
    assert!(!shared.read(|s| Ok(s.event_applied(&ev1.id)?)).unwrap());
    assert!(shared.read(|s| Ok(s.event_applied(&ev2.id)?)).unwrap());
}
