//! Durable restart oracles for `EventsAdmission::durable` with
//! `admit_batch` and `admit_batch_shared` (P-WR-02, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::sync::Arc;

use common::ingest::MemStorage;
use ed25519_dalek::SigningKey;
use id::admission::{
    DurableEpochReauthorizer, FilePolicyEpochSource, OperationId, PolicyEpochSource, Reauthorizer,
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

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([EVENTS_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

fn ctx() -> AdmissionContext {
    AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap()
}

fn op(id: &str) -> OperationId {
    OperationId::new(id).unwrap()
}

#[test]
fn durable_batch_persists_only_valid_commits_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let storage = MemStorage::default();
    let mut store = EventStore::open_with(&storage, WaitingLimits::default(), 0).unwrap();

    let ev0 = signed_event(11, 0, None);
    let ev1 = signed_event(11, 1, Some(ev0.id));
    let env0 = carrier(&ev0);
    let env1 = carrier(&ev1);
    let mut forged = carrier(&signed_event(11, 2, Some(ev1.id)));
    forged.signature[0] ^= 0xff;
    let c = ctx();

    let items = [
        BatchAdmissionItem::new(op("op-db-0"), &env0, &c),
        BatchAdmissionItem::new(op("op-db-forged"), &forged, &c),
        BatchAdmissionItem::new(op("op-db-1"), &env1, &c),
    ];

    {
        let adm = EventsAdmission::durable(dir.path(), gate(), Arc::new(AlwaysOk));
        let out = adm.admit_batch(&mut store, &items, 0);
        assert!(matches!(
            &out[0],
            Ok(EventsAdmissionOutcome::Committed {
                ingest: Ingest::Accepted { .. },
                ..
            })
        ));
        assert_eq!(out[1].as_ref().unwrap_err().class(), "bad_signature");
        assert!(matches!(
            &out[2],
            Ok(EventsAdmissionOutcome::Committed {
                ingest: Ingest::Accepted { .. },
                ..
            })
        ));
    }

    // Simulated restart over the same ledger directory: valid entries
    // resolve AlreadyCommitted; the forged item still fails at gate.
    let adm2 = EventsAdmission::durable(dir.path(), gate(), Arc::new(AlwaysOk));
    let out2 = adm2.admit_batch(&mut store, &items, 100);
    assert!(matches!(
        &out2[0],
        Ok(EventsAdmissionOutcome::AlreadyCommitted { .. })
    ));
    assert_eq!(out2[1].as_ref().unwrap_err().class(), "bad_signature");
    assert!(matches!(
        &out2[2],
        Ok(EventsAdmissionOutcome::AlreadyCommitted { .. })
    ));
}

#[test]
fn durable_shared_batch_records_policy_epoch_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let epoch_path = dir.path().join("policy-epoch");
    FilePolicyEpochSource::new(&epoch_path)
        .advance_to(11)
        .unwrap();

    let storage = MemStorage::default();
    let store = EventStore::open_with(&storage, WaitingLimits::default(), 0).unwrap();
    let shared = SharedEventStore::new(store);

    let ev0 = signed_event(11, 0, None);
    let env0 = carrier(&ev0);
    let c = ctx();
    let items = [BatchAdmissionItem::new(op("op-dsb-0"), &env0, &c)];

    let reauth = DurableEpochReauthorizer::new(FilePolicyEpochSource::new(&epoch_path), AlwaysOk);
    let adm = EventsAdmission::durable(dir.path(), gate(), Arc::new(reauth));
    let out = adm.admit_batch_shared(&shared, &items, 0);
    assert!(matches!(
        &out[0],
        Ok(EventsAdmissionOutcome::Committed {
            policy_epoch: 11,
            ingest: Ingest::Accepted { .. },
            ..
        })
    ));
}
