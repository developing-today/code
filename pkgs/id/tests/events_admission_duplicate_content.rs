//! Duplicate-content admission across distinct `OperationId`s and restart
//! readback oracle for `EventsAdmission::durable` (P-WR-02, issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::sync::Arc;

use common::ingest::MemStorage;
use ed25519_dalek::SigningKey;
use id::admission::{OperationId, Reauthorizer};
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

fn gate() -> AdmissionGate {
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([EVENTS_DOMAIN.to_string()]),
        dir,
        ScopeBindingAuthorizer,
    )
}

#[test]
fn same_event_under_three_ops_records_accepted_then_duplicates_and_persists_restart() {
    let dir = tempfile::tempdir().unwrap();
    let storage = MemStorage::default();
    let mut store = EventStore::open_with(&storage, WaitingLimits::default(), 0).unwrap();
    let ctx = AdmissionContext::new("alice", TENANT_A, "admission:write").unwrap();
    let ev = signed_event(11);
    let env = carrier(&ev);

    {
        let adm = EventsAdmission::durable(dir.path(), gate(), Arc::new(AlwaysOk));
        assert!(matches!(
            adm.admit(
                &mut store,
                OperationId::new("op-dup-1").unwrap(),
                &env,
                &ctx,
                100
            )
            .unwrap(),
            EventsAdmissionOutcome::Committed {
                ingest: Ingest::Accepted { .. },
                ..
            }
        ));
        assert!(matches!(
            adm.admit(
                &mut store,
                OperationId::new("op-dup-2").unwrap(),
                &env,
                &ctx,
                100
            )
            .unwrap(),
            EventsAdmissionOutcome::Committed {
                ingest: Ingest::Duplicate { .. },
                ..
            }
        ));
        assert!(matches!(
            adm.admit(
                &mut store,
                OperationId::new("op-dup-3").unwrap(),
                &env,
                &ctx,
                100
            )
            .unwrap(),
            EventsAdmissionOutcome::Committed {
                ingest: Ingest::Duplicate { .. },
                ..
            }
        ));
    }

    let adm2 = EventsAdmission::durable(dir.path(), gate(), Arc::new(AlwaysOk));
    assert!(matches!(
        adm2.admit(
            &mut store,
            OperationId::new("op-dup-2").unwrap(),
            &env,
            &ctx,
            200
        )
        .unwrap(),
        EventsAdmissionOutcome::AlreadyCommitted { .. }
    ));
}
