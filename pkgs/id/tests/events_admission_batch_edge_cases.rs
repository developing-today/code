//! Empty, singleton, and all-refused batch edge-case oracles for
//! `EventsAdmission::admit_batch` and `admit_batch_shared` (P-WR-02, issue #10192).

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
use p2panda_core::SigningKey as ChainSigningKey;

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

fn signed_event(seed: u8) -> Event {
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
    sign(&ck, 0, None, None, ext).unwrap()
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
    EventsAdmission::new(AdmissionPipeline::new(
        gate,
        Arc::new(AlwaysOk),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    ))
}

#[test]
fn empty_singleton_and_all_refused_batches_behave_cleanly() {
    let adm = admission();
    let storage = MemStorage::default();
    let mut store = EventStore::open_with(&storage, WaitingLimits::default(), 0).unwrap();

    // Empty batch returns empty Vec.
    assert!(adm.admit_batch(&mut store, &[], 0).is_empty());

    let ev = signed_event(11);
    let mut forged = carrier(&ev);
    forged.signature[0] ^= 0xff;
    let ctx = AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap();

    // All-refused batch leaves store empty.
    let refused = adm.admit_batch(
        &mut store,
        &[
            BatchAdmissionItem::new(OperationId::new("op-f1").unwrap(), &forged, &ctx),
            BatchAdmissionItem::new(OperationId::new("op-f2").unwrap(), &forged, &ctx),
        ],
        0,
    );
    assert_eq!(refused.len(), 2);
    assert!(refused.iter().all(|r| r.is_err()));
    assert!(store.event_by_id(&ev.id).unwrap().is_none());

    // Singleton valid batch over SharedEventStore commits cleanly, and empty shared batch is empty.
    let shared = SharedEventStore::new(store);
    assert!(adm.admit_batch_shared(&shared, &[], 0).is_empty());
    let env = carrier(&ev);
    let single = adm.admit_batch_shared(
        &shared,
        &[BatchAdmissionItem::new(
            OperationId::new("op-ok").unwrap(),
            &env,
            &ctx,
        )],
        0,
    );
    assert!(matches!(
        &single[0],
        Ok(EventsAdmissionOutcome::Committed {
            ingest: Ingest::Accepted { .. },
            ..
        })
    ));
}
