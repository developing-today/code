//! Waiting-event admission, replay readback, and dependency release
//! oracle for `EventsAdmission` (P-WR-02, issue #10192).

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
use id::events_admission::{EVENTS_DOMAIN, EventsAdmission, EventsAdmissionOutcome};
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

#[test]
fn waiting_event_replays_as_already_committed_and_releases_when_parent_commits() {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    let gate = AdmissionGate::new(
        GatePolicy::admitting([EVENTS_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    );
    let adm = EventsAdmission::new(AdmissionPipeline::new(
        gate,
        Arc::new(AlwaysOk),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    ));
    let storage = MemStorage::default();
    let mut store = EventStore::open_with(&storage, WaitingLimits::default(), 0).unwrap();
    let ctx = AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap();

    let ev0 = signed_event(11, 0, None);
    let ev1 = signed_event(11, 1, Some(ev0.id));
    let env0 = carrier(&ev0);
    let env1 = carrier(&ev1);

    let op1 = OperationId::new("op-wait-1").unwrap();
    let first = adm
        .admit(&mut store, op1.clone(), &env1, &ctx, 100)
        .unwrap();
    assert!(matches!(
        first,
        EventsAdmissionOutcome::Committed {
            ingest: Ingest::Waiting { .. },
            ..
        }
    ));
    assert!(store.is_waiting(&ev1.id));
    assert_eq!(store.waiting_len(), 1);

    // Replaying the same op while waiting resolves as AlreadyCommitted.
    let replay = adm.admit(&mut store, op1, &env1, &ctx, 100).unwrap();
    assert!(matches!(
        replay,
        EventsAdmissionOutcome::AlreadyCommitted { .. }
    ));
    assert_eq!(store.waiting_len(), 1);

    // Committing ev0 releases ev1 from waiting.
    let parent = adm
        .admit(
            &mut store,
            OperationId::new("op-parent-0").unwrap(),
            &env0,
            &ctx,
            200,
        )
        .unwrap();
    assert!(matches!(
        parent,
        EventsAdmissionOutcome::Committed {
            ingest: Ingest::Accepted { .. },
            ..
        }
    ));
    assert_eq!(store.waiting_len(), 0);
    assert!(store.event_applied(&ev0.id).unwrap());
    assert!(store.event_applied(&ev1.id).unwrap());
}
