//! Direct single-item `EventsAdmission::admit_shared` parity oracle
//! (P-WR-02, issue #10192).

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

#[test]
fn admit_shared_handles_body_bodyless_replay_and_rebind() {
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
    let shared = SharedEventStore::new(
        EventStore::open_with(&storage, WaitingLimits::default(), 0).unwrap(),
    );
    let ctx = AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap();

    let body = b"shared single body";
    let ev0 = signed_event(11, 0, None, Some(body));
    let ev1 = signed_event(11, 1, Some(ev0.id), None);
    let env0 = carrier(&ev0);
    let env1 = carrier(&ev1);

    let op0 = OperationId::new("op-sh-0").unwrap();
    assert!(matches!(
        adm.admit_shared(&shared, op0.clone(), &env0, Some(body), &ctx, 100)
            .unwrap(),
        EventsAdmissionOutcome::Committed {
            ingest: Ingest::Accepted { .. },
            ..
        }
    ));
    assert_eq!(shared.read(|s| Ok(s.event_body(&ev0.id)?)).unwrap(), body);

    // Exact replay -> AlreadyCommitted; rebind -> replay error.
    assert!(matches!(
        adm.admit_shared(&shared, op0.clone(), &env0, Some(body), &ctx, 100)
            .unwrap(),
        EventsAdmissionOutcome::AlreadyCommitted { .. }
    ));
    assert_eq!(
        adm.admit_shared(&shared, op0, &env1, None, &ctx, 100)
            .unwrap_err()
            .class(),
        "replay"
    );

    // Bodyless second event commits cleanly.
    assert!(matches!(
        adm.admit_shared(
            &shared,
            OperationId::new("op-sh-1").unwrap(),
            &env1,
            None,
            &ctx,
            100
        )
        .unwrap(),
        EventsAdmissionOutcome::Committed {
            ingest: Ingest::Accepted { .. },
            ..
        }
    ));
    assert!(shared.read(|s| Ok(s.event_applied(&ev1.id)?)).unwrap());
}
