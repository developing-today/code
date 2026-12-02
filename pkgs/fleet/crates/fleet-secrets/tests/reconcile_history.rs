//! REC-05a mirrored immutable history and one-sided backfill tests
//! (issue #18371, plan step 7).
//!
//! Oracles, per the plan: authenticated snapshot equality (each copy
//! read back against its separately protected receipt), the
//! deterministic history identity and operation key (pinned goldens
//! computed independently in Python), and the fake replica's call
//! trace with a create counter. A failed second replica must withhold
//! the verified-history authorization itself, not merely skip a
//! writer. History is never edited, overwritten or deleted; repair
//! is a new linked copy after review.
//!
//! Red state before this slice: `reconcile::history` was the inert
//! step-1 placeholder (only an `OWNING_STEP` constant), so the named
//! tests `second_history_failure_blocks_active_write`,
//! `existing_history_backfills_only_missing_replica` and
//! `tampered_history_requires_additive_repair` could not compile
//! against it — that was the recorded failing state.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use fleet_secrets::reconcile::contract::{
    EncryptedArtifactRef, EventKind, EventRecord, JournalPort, LogicalId, NativeBinding, NativeId,
    PortError, Revision,
};
use fleet_secrets::reconcile::guards::{HoldReason, LookupCapabilities, LookupKind};
use fleet_secrets::reconcile::history::{
    DestinationStatus, FakeHistoryReplica, HistoryDate, HistoryError, HistoryMirror, HistoryReason,
    HistoryRecord, HistoryState, IncidentKind, PendingReason, PriorValue, ReceiptKey, ReplicaCall,
    ReviewedRepair, history_copy_digest, history_operation_key, plan_additive_repair,
};
use fleet_secrets::reconcile::journal::{
    EncryptedJournal, JournalConfig, JournalKey, Keyring, MemFrameStore, OsNonceSource, SecrecyScan,
};

/// Golden history identity, computed independently in Python over
/// the closed canonical form.
const GOLDEN_ID: &str = "zz.delete.2026-12-02.retired-superseded.2a117c2683b458e0cfd37136a94ea66258be733f647da72b6f8939e2f8995640";
/// Golden copy digest for `GOLDEN_ID` at destination `op`.
const GOLDEN_OP_COPY: &str = "9b31651dcc40abee92949192ea35f6496630f304f9066324649c08f95b75abcd";

/// A journal fake with fail injection; duplicate event IDs are
/// refused like the real journal does.
#[derive(Default)]
struct VecJournal {
    events: Mutex<Vec<EventRecord>>,
    failing: Mutex<bool>,
}

impl VecJournal {
    fn set_failing(&self, failing: bool) {
        *self.failing.lock().unwrap() = failing;
    }
    fn kinds(&self) -> Vec<EventKind> {
        self.events.lock().unwrap().iter().map(|e| e.kind).collect()
    }
}

impl JournalPort for VecJournal {
    fn append(&self, event: &EventRecord) -> Result<u64, PortError> {
        if *self.failing.lock().unwrap() {
            return Err(PortError("fsync failed".to_string()));
        }
        let mut events = self.events.lock().unwrap();
        if events.iter().any(|e| e.event_id == event.event_id) {
            return Err(PortError("duplicate event id".to_string()));
        }
        events.push(event.clone());
        Ok(events.len() as u64)
    }
    fn prefix_len(&self) -> Result<u64, PortError> {
        Ok(self.events.lock().unwrap().len() as u64)
    }
}

fn snap(id: &str, byte: &str) -> EncryptedArtifactRef {
    EncryptedArtifactRef::new(id, byte.repeat(32))
}

fn date(s: &str) -> HistoryDate {
    HistoryDate::parse(s).unwrap()
}

fn binding(id: &str, rev: &str) -> NativeBinding {
    NativeBinding::new(NativeId::new(id), Revision::new(rev))
}

fn record() -> HistoryRecord {
    HistoryRecord::new(
        LogicalId::new("item-1"),
        HistoryReason::RetiredSuperseded,
        date("2026-12-02"),
        binding("op-native-1", "rev-7"),
        PriorValue::Recoverable(snap("snap-1", "ab")),
    )
    .unwrap()
}

fn rkey() -> ReceiptKey {
    ReceiptKey::new(1, [7u8; 32])
}

fn authoritative() -> LookupCapabilities {
    LookupCapabilities {
        lookup: LookupKind::Authoritative,
        ..LookupCapabilities::default()
    }
}

fn mirror<'a>(
    journal: &'a dyn JournalPort,
    key: &'a ReceiptKey,
    op: &'a FakeHistoryReplica,
    bws: &'a FakeHistoryReplica,
) -> HistoryMirror<'a> {
    HistoryMirror::new(journal, key, &OsNonceSource, "run-1")
        .unwrap()
        .with_replica("op", op, authoritative())
        .unwrap()
        .with_replica("bws", bws, authoritative())
        .unwrap()
}

fn creates_of(replica: &FakeHistoryReplica, history_id: &LogicalId) -> usize {
    replica
        .calls()
        .iter()
        .filter(
            |c| matches!(c, ReplicaCall::Create { history_id: h, .. } if h == history_id.as_str()),
        )
        .count()
}

#[test]
fn history_identity_is_deterministic_and_dated() {
    let r = record();
    assert_eq!(r.history_id().as_str(), GOLDEN_ID);
    assert_eq!(record().history_id(), r.history_id());
    assert_eq!(
        history_copy_digest(&r.history_id(), "op", &snap("snap-1", "ab")),
        GOLDEN_OP_COPY
    );

    // Reason, date and links are part of the identity.
    let deleted = HistoryRecord::new(
        LogicalId::new("item-1"),
        HistoryReason::DeletedOnSource,
        date("2026-12-02"),
        binding("op-native-1", "rev-7"),
        PriorValue::Recoverable(snap("snap-1", "ab")),
    )
    .unwrap();
    assert_ne!(deleted.history_id(), r.history_id());
    assert!(
        deleted
            .history_id()
            .as_str()
            .starts_with("zz.delete.2026-12-02.deleted-on-source.")
    );
    let later = HistoryRecord::new(
        LogicalId::new("item-1"),
        HistoryReason::RetiredSuperseded,
        date("2026-12-03"),
        binding("op-native-1", "rev-7"),
        PriorValue::Recoverable(snap("snap-1", "ab")),
    )
    .unwrap();
    assert_ne!(later.history_id(), r.history_id());
    let replaced = record()
        .with_replacement(binding("op-native-2", "rev-1"))
        .unwrap();
    assert_ne!(replaced.history_id(), r.history_id());

    // Operation keys are per destination and stable.
    let id = r.history_id();
    assert_eq!(
        history_operation_key(&id, "op"),
        history_operation_key(&id, "op")
    );
    assert_ne!(
        history_operation_key(&id, "op"),
        history_operation_key(&id, "bws")
    );

    // Malformed inputs are refused, not normalized.
    assert!(HistoryDate::parse("2026-02-30").is_err());
    assert!(HistoryDate::parse("2026-2-03").is_err());
    assert!(HistoryDate::parse("2024-02-29").is_ok());
    assert!(
        HistoryRecord::new(
            LogicalId::new("item-1"),
            HistoryReason::Moved,
            date("2026-12-02"),
            binding("op-native-1\nreason:forged", "rev-7"),
            PriorValue::Recoverable(snap("snap-1", "ab")),
        )
        .is_err()
    );
    assert!(
        HistoryRecord::new(
            LogicalId::new("item-1"),
            HistoryReason::Moved,
            date("2026-12-02"),
            binding("op-native-1", "rev-7"),
            PriorValue::Recoverable(EncryptedArtifactRef::new("snap-1", "not-a-digest")),
        )
        .is_err()
    );
}

#[test]
fn second_history_failure_blocks_active_write() {
    let journal = VecJournal::default();
    let key = rkey();
    let op = FakeHistoryReplica::new("op");
    let bws = FakeHistoryReplica::new("bws");
    let r = record();
    let id = r.history_id();
    let mut state = HistoryState::new();

    bws.set_down(true);
    let report = mirror(&journal, &key, &op, &bws)
        .mirror(&mut state, &r, &["op", "bws"])
        .unwrap();
    assert!(report.statuses["op"].is_verified());
    assert_eq!(
        report.statuses["bws"],
        DestinationStatus::Pending(PendingReason::Refused)
    );
    // The token itself is withheld.
    assert!(report.authorization().is_none());
    // The first replica's history is kept, not compensated away.
    assert_eq!(op.copy_count(), 1);
    // Destinations run in sorted order: bws's intent, then op's.
    assert_eq!(
        journal.kinds(),
        vec![
            EventKind::HistoryIntent,
            EventKind::HistoryIntent,
            EventKind::HistoryCreated,
            EventKind::HistoryVerified,
        ]
    );

    // Restart from the persisted state with the second replica back.
    let restored = state.clone();
    let mut state = restored;
    bws.set_down(false);
    let report = mirror(&journal, &key, &op, &bws)
        .mirror(&mut state, &r, &["op", "bws"])
        .unwrap();
    let auth = report.authorization().expect("both replicas verified");
    assert!(auth.covers(&["op", "bws"]));
    assert_eq!(auth.history_id(), &id);
    assert_eq!(auth.subject().as_str(), "item-1");
    // The first replica is re-checked, never re-created.
    assert_eq!(creates_of(&op, &id), 1);
    assert_eq!(creates_of(&bws, &id), 2);
    assert_eq!(bws.copy_count(), 1);
    // Every receipt authenticates under the receipt key.
    for receipt in auth.receipts() {
        receipt.authenticate(&key).unwrap();
    }
}

#[test]
fn existing_history_backfills_only_missing_replica() {
    let journal = VecJournal::default();
    let key = rkey();
    let op = FakeHistoryReplica::new("op");
    let bws = FakeHistoryReplica::new("bws");
    let r = record();
    let id = r.history_id();
    let mut state = HistoryState::new();

    // An earlier run created the history on one side only.
    let first = mirror(&journal, &key, &op, &bws)
        .mirror(&mut state, &r, &["op"])
        .unwrap();
    assert!(first.authorization().unwrap().covers(&["op"]));
    let op_snapshot = op.stored_snapshot(&id).unwrap();

    // Backfill without an authenticated receipt is refused.
    assert_eq!(
        mirror(&journal, &key, &op, &bws).backfill(&mut HistoryState::new(), &r, "op", &["bws"]),
        Err(HistoryError::NoAuthenticatedSource {
            destination: "op".to_string()
        })
    );

    let report = mirror(&journal, &key, &op, &bws)
        .backfill(&mut state, &r, "op", &["bws"])
        .unwrap();
    assert!(report.authorization().unwrap().covers(&["op", "bws"]));
    // Only the missing replica was created, under the same identity.
    assert_eq!(creates_of(&op, &id), 1);
    assert_eq!(creates_of(&bws, &id), 1);
    assert!(bws.calls().iter().all(|c| match c {
        ReplicaCall::Create { history_id, .. } | ReplicaCall::Verify { history_id, .. } =>
            history_id == id.as_str(),
    }));
    // The existing copy is unchanged.
    assert_eq!(op.stored_snapshot(&id).unwrap(), op_snapshot);

    // A suspect source is never replicated.
    let journal = VecJournal::default();
    let op2 = FakeHistoryReplica::new("op");
    let bws2 = FakeHistoryReplica::new("bws");
    let mut state2 = HistoryState::new();
    mirror(&journal, &key, &op2, &bws2)
        .mirror(&mut state2, &r, &["op"])
        .unwrap();
    op2.tamper(&id, snap("snap-evil", "cd"));
    let report = mirror(&journal, &key, &op2, &bws2)
        .backfill(&mut state2, &r, "op", &["bws"])
        .unwrap();
    assert!(report.authorization().is_none());
    assert_eq!(report.incidents()[0].kind, IncidentKind::Tampered);
    assert_eq!(bws2.create_count(), 0);
}

#[test]
fn tampered_history_requires_additive_repair() {
    let journal = VecJournal::default();
    let key = rkey();
    let op = FakeHistoryReplica::new("op");
    let bws = FakeHistoryReplica::new("bws");
    let r = record();
    let id = r.history_id();
    let mut state = HistoryState::new();
    let m = mirror(&journal, &key, &op, &bws);
    assert!(
        m.mirror(&mut state, &r, &["op", "bws"])
            .unwrap()
            .authorization()
            .is_some()
    );

    // Someone other than Fleet edits the op copy.
    op.tamper(&id, snap("snap-evil", "cd"));
    let audit = m.audit(&state, &r, &["op", "bws"]).unwrap();
    assert!(audit.authorization().is_none());
    assert!(audit.statuses["bws"].is_verified());
    let incident = audit.incidents()[0].clone();
    assert_eq!(incident.kind, IncidentKind::Tampered);
    assert_eq!(incident.destination, "op");
    assert_eq!(incident.expected_digest, GOLDEN_OP_COPY);
    assert_ne!(
        incident.observed.as_ref().unwrap().field_catalog_digest,
        GOLDEN_OP_COPY
    );

    // Mirroring again neither re-creates nor overwrites the suspect.
    let again = m.mirror(&mut state, &r, &["op", "bws"]).unwrap();
    assert!(again.authorization().is_none());
    assert_eq!(op.create_count(), 1);

    // Repair requires a review naming this incident.
    let receipt = state.receipt(&id, "op").unwrap().clone();
    let repair_date = date("2026-12-04");
    assert_eq!(
        plan_additive_repair(&r, &incident, &receipt, &key, None, repair_date),
        Err(HistoryError::RepairNeedsReview)
    );
    let wrong = ReviewedRepair {
        reviewer: "reviewer-a".to_string(),
        history_id: id.clone(),
        destination: "bws".to_string(),
    };
    assert_eq!(
        plan_additive_repair(&r, &incident, &receipt, &key, Some(&wrong), repair_date),
        Err(HistoryError::RepairNeedsReview)
    );
    let review = ReviewedRepair {
        reviewer: "reviewer-a".to_string(),
        history_id: id.clone(),
        destination: "op".to_string(),
    };
    let repaired =
        plan_additive_repair(&r, &incident, &receipt, &key, Some(&review), repair_date).unwrap();
    assert_eq!(repaired.repairs(), Some(&id));
    assert_ne!(repaired.history_id(), id);
    assert_eq!(
        repaired.prior(),
        &PriorValue::Recoverable(snap("snap-1", "ab"))
    );

    // The repair is a new copy; the suspect copy stays as evidence.
    let fixed = m.mirror(&mut state, &repaired, &["op"]).unwrap();
    assert!(fixed.authorization().unwrap().covers(&["op"]));
    assert_eq!(op.copy_count(), 2);
    assert_eq!(op.stored_snapshot(&id).unwrap(), snap("snap-evil", "cd"));
    assert_eq!(creates_of(&op, &id), 1);
    assert_eq!(creates_of(&op, &repaired.history_id()), 1);
    // The suspect copy's receipt is retained.
    assert!(state.receipt(&id, "op").is_some());
}

#[test]
fn lost_create_reply_is_recovered_by_lookup_not_duplicated() {
    let journal = VecJournal::default();
    let key = rkey();
    let op = FakeHistoryReplica::new("op");
    let bws = FakeHistoryReplica::new("bws");
    let r = record();
    let mut state = HistoryState::new();
    op.lose_next_create_reply();
    let report = mirror(&journal, &key, &op, &bws)
        .mirror(&mut state, &r, &["op"])
        .unwrap();
    assert!(report.authorization().is_some());
    assert_eq!(op.create_count(), 1);
}

#[test]
fn unknown_outcome_without_lookup_is_held_without_retry() {
    let journal = VecJournal::default();
    let key = rkey();
    let op = FakeHistoryReplica::new("op");
    let bws = FakeHistoryReplica::new("bws");
    let r = record();
    let mut state = HistoryState::new();
    op.lose_next_create_reply();
    op.set_verify_unavailable(true);
    let m = mirror(&journal, &key, &op, &bws);
    for _ in 0..3 {
        let report = m.mirror(&mut state, &r, &["op"]).unwrap();
        assert_eq!(
            report.statuses["op"],
            DestinationStatus::Pending(PendingReason::Held(HoldReason::LookupUnavailable))
        );
        assert!(report.authorization().is_none());
        assert_eq!(op.create_count(), 1);
    }
    // Once the lookup answers, the accepted copy is recovered.
    op.set_verify_unavailable(false);
    let report = m.mirror(&mut state, &r, &["op"]).unwrap();
    assert!(report.authorization().is_some());
    assert_eq!(op.create_count(), 1);
}

#[test]
fn journal_failure_blocks_history_create() {
    let journal = VecJournal::default();
    let key = rkey();
    let op = FakeHistoryReplica::new("op");
    let bws = FakeHistoryReplica::new("bws");
    let r = record();
    let mut state = HistoryState::new();
    let m = mirror(&journal, &key, &op, &bws);
    journal.set_failing(true);
    assert!(matches!(
        m.mirror(&mut state, &r, &["op", "bws"]),
        Err(HistoryError::Journal(_))
    ));
    assert_eq!(op.create_count(), 0);
    assert_eq!(bws.create_count(), 0);
    journal.set_failing(false);
    let report = m.mirror(&mut state, &r, &["op", "bws"]).unwrap();
    assert!(report.authorization().is_some());
    assert_eq!(op.create_count(), 1);
    assert_eq!(bws.create_count(), 1);
}

#[test]
fn unrecoverable_prior_value_is_held_not_fabricated() {
    let journal = VecJournal::default();
    let key = rkey();
    let op = FakeHistoryReplica::new("op");
    let bws = FakeHistoryReplica::new("bws");
    let r = HistoryRecord::new(
        LogicalId::new("item-1"),
        HistoryReason::DeletedOnSource,
        date("2026-12-02"),
        binding("op-native-1", "rev-7"),
        PriorValue::Unrecoverable,
    )
    .unwrap();
    assert_eq!(
        mirror(&journal, &key, &op, &bws).mirror(&mut HistoryState::new(), &r, &["op", "bws"]),
        Err(HistoryError::UnrecoverablePriorValue)
    );
    assert!(op.calls().is_empty());
    assert!(bws.calls().is_empty());
    assert!(journal.kinds().is_empty());
}

#[test]
fn forged_receipt_and_missing_copy_are_incidents() {
    let journal = VecJournal::default();
    let key = rkey();
    let op = FakeHistoryReplica::new("op");
    let bws = FakeHistoryReplica::new("bws");
    let r = record();
    let id = r.history_id();
    let mut state = HistoryState::new();
    let m = mirror(&journal, &key, &op, &bws);
    m.mirror(&mut state, &r, &["op", "bws"]).unwrap();

    // A receipt edited to match a swapped copy no longer
    // authenticates.
    let mut forged = state.receipt(&id, "op").unwrap().clone();
    forged.binding = binding("op-attacker", "r9");
    assert_eq!(
        forged.authenticate(&key),
        Err(HistoryError::ReceiptUnauthenticated)
    );
    assert!(
        state
            .receipt(&id, "op")
            .unwrap()
            .authenticate(&ReceiptKey::new(1, [8u8; 32]))
            .is_err()
    );
    let mut forged_state = state.clone();
    forged_state.load_receipt(forged);
    let audit = m.audit(&forged_state, &r, &["op", "bws"]).unwrap();
    assert_eq!(
        audit.incidents()[0].kind,
        IncidentKind::ReceiptUnauthenticated
    );
    assert!(audit.authorization().is_none());

    // A copy removed out of band is an incident, not a re-create.
    bws.remove_out_of_band(&id);
    let audit = m.audit(&state, &r, &["op", "bws"]).unwrap();
    assert_eq!(audit.incidents()[0].kind, IncidentKind::Disappeared);
    assert!(audit.authorization().is_none());
    let again = m.mirror(&mut state, &r, &["op", "bws"]).unwrap();
    assert!(again.authorization().is_none());
    assert_eq!(bws.create_count(), 1);
}

#[test]
fn history_events_journal_through_encrypted_journal() {
    let store = Arc::new(MemFrameStore::new());
    let journal = EncryptedJournal::open(JournalConfig {
        journal_id: "journal-history".to_string(),
        store: Box::new(Arc::clone(&store)),
        keyring: Keyring::new(JournalKey::new(1, [3u8; 32])),
        nonces: Box::new(OsNonceSource),
        anchor: None,
        secrecy: SecrecyScan::none(),
    })
    .unwrap();
    let key = rkey();
    let op = FakeHistoryReplica::new("op");
    let bws = FakeHistoryReplica::new("bws");
    let r = record();
    let mut state = HistoryState::new();
    let report = mirror(&journal, &key, &op, &bws)
        .mirror(&mut state, &r, &["op", "bws"])
        .unwrap();
    assert!(report.authorization().is_some());
    let events = journal.events().unwrap();
    assert_eq!(events.len(), 6);
    assert!(
        events
            .iter()
            .all(|e| e.record.item.as_ref() == Some(&r.history_id()))
    );
    // A second pass journals nothing new and creates nothing.
    mirror(&journal, &key, &op, &bws)
        .mirror(&mut state, &r, &["op", "bws"])
        .unwrap();
    assert_eq!(journal.events().unwrap().len(), 6);
    assert_eq!(op.create_count() + bws.create_count(), 2);
}
