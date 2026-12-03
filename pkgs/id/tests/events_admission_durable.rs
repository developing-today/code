//! id-events retained-data ingress over the durable admission
//! adapters (issue #17198, building on the durable adapters of
//! issue #17179).
//!
//! Oracle: **model** — the #10192 oracle extended per #17179 and
//! #17198: the same invariants hold across a process restart
//! with the durable adapters, on the local write path.
//! Concretely, against [`EventsAdmission::durable`]:
//!
//! - An operation committed before the restart resolves as
//!   `AlreadyCommitted` after it — the store is not re-ingested
//!   (replay does not double-apply) — and its operation ID
//!   cannot be rebound to a different envelope.
//! - Commit-time reauthorization reads the durable policy
//!   epoch: with no epoch record the commit refuses
//!   fail-closed; once the epoch is stamped, the same admission
//!   commits and reports that epoch.
//! - An event admitted with the body its header commits to
//!   lands with that body readable from the store; a body that
//!   is not the committed one is a decided store refusal and
//!   the event is not applied.
//!
//! [`EventsAdmission::durable`]: id::events_admission::EventsAdmission::durable

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use common::ingest::MemStorage;
use ed25519_dalek::SigningKey;
use id::admission::{
    DurableEpochReauthorizer, FilePolicyEpochSource, LifecycleRejection, OperationId,
    PolicyEpochSource, Reauthorizer,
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
const TENANT: &str = "tenant-a";

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn chain_key(seed: u8) -> ChainSigningKey {
    ChainSigningKey::from_bytes(&[seed; 32])
}

fn ext() -> ChainExt {
    ChainExt {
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
    }
}

fn signed_event(seed: u8, seq: SeqNum, backlink: Option<Hash>) -> Event {
    sign(&chain_key(seed), seq, backlink, None, ext()).unwrap()
}

fn signed_event_with_body(seed: u8, body: &[u8]) -> Event {
    sign(&chain_key(seed), 0, None, Some(body), ext()).unwrap()
}

fn alice_envelope(event: &Event) -> Envelope {
    let key = signing_key(11);
    let payload = event.bytes.clone();
    let body = Body {
        domain: EVENTS_DOMAIN.to_string(),
        context: TENANT.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "alice".to_string(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, &key).unwrap()
}

fn context() -> AdmissionContext {
    AdmissionContext::new("alice", TENANT, "admission:write").unwrap()
}

fn gate() -> AdmissionGate {
    let mut directory = StaticSignerDirectory::new();
    directory.register("alice", signing_key(11).verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([EVENTS_DOMAIN.to_string()]),
        directory,
        ScopeBindingAuthorizer,
    )
}

struct AlwaysOk;

impl Reauthorizer for AlwaysOk {
    fn policy_epoch(&self) -> u64 {
        3
    }

    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

fn admission_dir(tag: &str) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "id-events-admission-durable-it-{}-{tag}-{n}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn durable_admission(dir: &PathBuf) -> EventsAdmission {
    EventsAdmission::durable(dir, gate(), Arc::new(AlwaysOk))
}

fn fresh_store() -> (EventStore, MemStorage) {
    let storage = MemStorage::default();
    let store = EventStore::open_with(&storage, WaitingLimits::default(), 0).unwrap();
    (store, storage)
}

#[test]
fn committed_event_operation_replays_as_already_committed_after_restart() {
    let dir = admission_dir("replay");
    let event = signed_event(11, 0, None);
    let envelope = alice_envelope(&event);
    let op = OperationId::new("op-events-1").unwrap();

    // First "process": the carrier is admitted and ingested.
    let first_receipt = {
        let admission = durable_admission(&dir);
        let (mut store, _storage) = fresh_store();
        match admission
            .admit(&mut store, op.clone(), &envelope, &context(), 0)
            .unwrap()
        {
            EventsAdmissionOutcome::Committed { receipt, .. } => receipt,
            other => panic!("expected Committed, got {other:?}"),
        }
    };

    // Restart: a fresh adapter over the same directory and a
    // fresh store. The re-presented operation resolves by ledger
    // readback — AlreadyCommitted with the original receipt —
    // and the new store is never ingested into.
    let admission = durable_admission(&dir);
    let (mut store, _storage) = fresh_store();
    match admission
        .admit(&mut store, op.clone(), &envelope, &context(), 0)
        .unwrap()
    {
        EventsAdmissionOutcome::AlreadyCommitted { receipt } => {
            assert_eq!(receipt, first_receipt);
        }
        other => panic!("expected AlreadyCommitted after restart, got {other:?}"),
    }
    assert!(
        store.event_by_id(&event.id).unwrap().is_none(),
        "replay after restart must not re-ingest into the store"
    );

    // The committed operation ID stays bound to its envelope:
    // a different carrier under the same ID is a replay
    // rejection, even after the restart.
    let other_event = signed_event(11, 1, Some(event.id));
    let other_envelope = alice_envelope(&other_event);
    match admission.admit(&mut store, op, &other_envelope, &context(), 0) {
        Err(LifecycleRejection::Replay { .. }) => {}
        other => panic!("expected Replay rejection after restart, got {other:?}"),
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn durable_epoch_gates_commit_fail_closed_until_stamped() {
    let dir = admission_dir("epoch");
    let epoch_path = dir.join("policy-epoch");
    let event = signed_event(11, 0, None);
    let envelope = alice_envelope(&event);
    let op = OperationId::new("op-events-epoch").unwrap();

    let admission = EventsAdmission::durable(
        &dir,
        gate(),
        Arc::new(DurableEpochReauthorizer::new(
            FilePolicyEpochSource::new(epoch_path.clone()),
            AlwaysOk,
        )),
    );
    let (mut store, _storage) = fresh_store();

    // No epoch record exists: commit-time reauthorization reads
    // the durable epoch fail-closed and refuses the commit; the
    // event never reaches the store.
    match admission.admit(&mut store, op.clone(), &envelope, &context(), 0) {
        Err(LifecycleRejection::Reauthorization(_)) => {}
        other => panic!("expected Reauthorization refusal with no epoch record, got {other:?}"),
    }
    assert!(store.event_by_id(&event.id).unwrap().is_none());

    // Stamp the epoch: the same admission now commits and
    // reports the durable epoch as its policy epoch.
    FilePolicyEpochSource::new(epoch_path)
        .advance_to(5)
        .unwrap();
    match admission
        .admit(&mut store, op, &envelope, &context(), 0)
        .unwrap()
    {
        EventsAdmissionOutcome::Committed { policy_epoch, .. } => {
            assert_eq!(policy_epoch, 5);
        }
        other => panic!("expected Committed after the epoch stamp, got {other:?}"),
    }
    assert!(store.event_by_id(&event.id).unwrap().is_some());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn admitted_body_is_the_committed_body_and_a_wrong_body_is_refused() {
    let dir = admission_dir("body");
    let admission = durable_admission(&dir);
    let body = b"the talk post body".to_vec();
    let event = signed_event_with_body(11, &body);
    let envelope = alice_envelope(&event);
    let op = OperationId::new("op-events-body").unwrap();
    let (mut store, _storage) = fresh_store();

    // The event and the body its header commits to land
    // together: the store applies the event and the body reads
    // back byte for byte.
    match admission
        .admit_with_body(&mut store, op, &envelope, Some(&body), &context(), 0)
        .unwrap()
    {
        EventsAdmissionOutcome::Committed {
            ingest: Ingest::Accepted { .. },
            ..
        } => {}
        other => panic!("expected Committed with Accepted ingest, got {other:?}"),
    }
    assert!(store.event_applied(&event.id).unwrap());
    assert_eq!(store.event_body(&event.id).unwrap(), body);

    // A body that is not the one the header commits to is a
    // decided store refusal: the admission commits as refused
    // and the event is not applied.
    let forged = signed_event_with_body(11, b"the real body");
    let forged_envelope = alice_envelope(&forged);
    let forged_op = OperationId::new("op-events-body-forged").unwrap();
    let (mut store, _storage) = fresh_store();
    match admission
        .admit_with_body(
            &mut store,
            forged_op,
            &forged_envelope,
            Some(b"a different body"),
            &context(),
            0,
        )
        .unwrap()
    {
        EventsAdmissionOutcome::Committed {
            ingest: Ingest::Refused(_),
            ..
        } => {}
        other => panic!("expected Committed with Refused ingest, got {other:?}"),
    }
    assert!(!store.event_applied(&forged.id).unwrap());

    let _ = std::fs::remove_dir_all(&dir);
}
