//! Durable restart and B02 revocation oracles for `SyncAdmission::durable`
//! and `SyncAdmission::admit_shared` (P-SY-01, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::sync::{Arc, Mutex};

use common::ingest::MemStorage;
use ed25519_dalek::SigningKey;
use id::admission::{OperationId, Reauthorizer};
use id::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id::chain::{ChainExt, Event, sign};
use id::event_store::{EventStore, Ingest};
use id::store_traits::SharedEventStore;
use id::sync_admission::{SYNC_DOMAIN, SyncAdmission, SyncAdmissionOutcome};
use id::waiting::WaitingLimits;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_sync::federation::slices::b02_key_revocation::{
    RevocationReason, RevocationRecord, RevocationRegistry, RevocationSubject,
};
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

fn carrier(peer_id: &str, peer_seed: u8, event: &Event) -> Envelope {
    let k = key(peer_seed);
    let body = Body {
        domain: SYNC_DOMAIN.to_string(),
        context: TENANT_A.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: peer_id.to_string(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &event.bytes).unwrap(),
        payload_length: event.bytes.len() as u64,
    };
    Envelope::sign(body, event.bytes.clone(), &k).unwrap()
}

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("peer-a", key(11).verifying_key().to_bytes());
    dir.register("peer-b", key(22).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([SYNC_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

fn ctx(peer: &str) -> AdmissionContext {
    AdmissionContext::new(peer, TENANT_A, "admission:write").unwrap()
}

#[test]
fn durable_sync_shared_survives_restart_as_already_committed() {
    let dir = tempfile::tempdir().unwrap();
    let storage = MemStorage::default();
    let store = EventStore::open_with(&storage, WaitingLimits::default(), 0).unwrap();
    let shared = SharedEventStore::new(store);
    let rev = Arc::new(Mutex::new(RevocationRegistry::new()));

    // peer-a relays an event authored by author 44.
    let ev = signed_event(44, 0, None);
    let env = carrier("peer-a", 11, &ev);
    let op = OperationId::new("op-sync-durable-1").unwrap();

    let first_receipt = {
        let adm = SyncAdmission::durable(dir.path(), gate(), Arc::new(AlwaysOk), rev.clone());
        match adm
            .admit_shared(&shared, op.clone(), &env, &ctx("peer-a"), 100)
            .unwrap()
        {
            SyncAdmissionOutcome::Committed {
                receipt,
                ingest: Ingest::Accepted { .. },
                ..
            } => receipt,
            other => panic!("expected Committed Accepted, got {other:?}"),
        }
    };

    let adm2 = SyncAdmission::durable(dir.path(), gate(), Arc::new(AlwaysOk), rev);
    match adm2
        .admit_shared(&shared, op, &env, &ctx("peer-a"), 200)
        .unwrap()
    {
        SyncAdmissionOutcome::AlreadyCommitted { receipt } => {
            assert_eq!(receipt.envelope_id(), first_receipt.envelope_id());
        }
        other => panic!("expected AlreadyCommitted after restart, got {other:?}"),
    }
}

#[test]
fn revoked_author_key_and_revoked_peer_are_refused_before_store() {
    let dir = tempfile::tempdir().unwrap();
    let storage = MemStorage::default();
    let store = EventStore::open_with(&storage, WaitingLimits::default(), 0).unwrap();
    let shared = SharedEventStore::new(store);

    let author_ev = signed_event(55, 0, None);
    let author_pub = *author_ev.header.verifying_key.as_bytes();
    let mut registry = RevocationRegistry::new();
    registry
        .apply_revocation(RevocationRecord {
            record_id: "rev-author".to_owned(),
            subject: RevocationSubject::Key(author_pub),
            effective_from: 0,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: 0,
        })
        .unwrap();
    registry
        .apply_revocation(RevocationRecord {
            record_id: "rev-peer".to_owned(),
            subject: RevocationSubject::Peer("peer-b".to_owned()),
            effective_from: 0,
            effective_until: None,
            reason: RevocationReason::PeerCompromise,
            recorded_at: 0,
        })
        .unwrap();

    let adm = SyncAdmission::durable(
        dir.path(),
        gate(),
        Arc::new(AlwaysOk),
        Arc::new(Mutex::new(registry)),
    );

    // Good peer relaying revoked author's event is refused at gate.
    let env_rev_author = carrier("peer-a", 11, &author_ev);
    let err1 = adm
        .admit_shared(
            &shared,
            OperationId::new("op-rev-author").unwrap(),
            &env_rev_author,
            &ctx("peer-a"),
            100,
        )
        .unwrap_err();
    assert_eq!(err1.stage(), "gate");
    assert!(
        shared
            .read(|s| Ok(s.event_by_id(&author_ev.id)?))
            .unwrap()
            .is_none()
    );

    // Revoked peer relaying a good author's event is refused at gate.
    let good_ev = signed_event(66, 0, None);
    let env_rev_peer = carrier("peer-b", 22, &good_ev);
    let err2 = adm
        .admit_shared(
            &shared,
            OperationId::new("op-rev-peer").unwrap(),
            &env_rev_peer,
            &ctx("peer-b"),
            100,
        )
        .unwrap_err();
    assert_eq!(err2.stage(), "gate");
    assert!(
        shared
            .read(|s| Ok(s.event_by_id(&good_ev.id)?))
            .unwrap()
            .is_none()
    );
}
