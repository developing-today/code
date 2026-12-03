//! The VFS reconciler (#18489, §4 slice; design H3 #14179 §4).
//!
//! Oracles:
//! - **Missed snapshots.** A scope whose projector folded only the
//!   genesis snapshot heals to the sidecar head by walking
//!   `parent_snapshot_id` back to the folded head, ending with the
//!   rows and outbox a notification-driven run produces.
//! - **Missed tombstones.** A tombstone present in the bucket but
//!   never notified folds from the `tombstones/` listing; an
//!   unfolded tombstone behind the cursor is reported for
//!   re-issue, not folded and not lost.
//! - **Seal + audit.** At the H2 §4.4 threshold the pass seals a
//!   generation and audits clean at it; a second pass is a no-op.
//! - **Divergence.** A record object deleted from the bucket after
//!   sealing makes the audit rebuild fail, reported as a
//!   divergence; a head chain with a missing link errors instead
//!   of folding a partial chain.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod vfs_fixture;

use std::collections::BTreeMap;

use id_core::hash_profile::ProfileDispatch;

use id_store::location_index::TombstoneKind;
use id_store::sidecar_snapshot::SidecarHeadV1;
use id_store::vfs_manifest::Layout;
use id_store::vfs_projector::{FoldRecord, MemoryStore, ScopeState, ScopeStore, publish, run};
use id_store::vfs_reconciler::{
    Divergence, ReconcileConfig, ReconcileError, reconcile,
};
use id_store::vfs_rebuild::RebuildError;

use vfs_fixture::{GENESIS, NAMESPACE, Producer, SIGNER, TENANT, key, vector, vectors};

fn dispatch() -> ProfileDispatch {
    ProfileDispatch::default()
}

struct Harness {
    bucket: BTreeMap<String, Vec<u8>>,
    layout: Layout,
    store: MemoryStore,
}

impl Harness {
    fn new() -> Self {
        Self {
            bucket: BTreeMap::new(),
            layout: Layout::new(NAMESPACE, TENANT),
            store: MemoryStore::new(),
        }
    }

    fn publish(&mut self, records: &[FoldRecord]) {
        for record in records {
            publish(&mut self.bucket, &self.layout, record).unwrap();
        }
    }

    fn run(&mut self, records: &[FoldRecord]) {
        self.publish(records);
        run(
            &mut self.store,
            NAMESPACE,
            TENANT,
            records,
            1_000,
            &dispatch(),
        )
        .unwrap();
    }

    fn reconcile(
        &mut self,
        head: Option<&SidecarHeadV1>,
        config: &ReconcileConfig,
    ) -> Result<id_store::vfs_reconciler::ReconcileOutcome, ReconcileError> {
        reconcile(
            &mut self.store,
            &mut self.bucket,
            NAMESPACE,
            TENANT,
            head,
            SIGNER,
            &key(),
            &dispatch(),
            config,
        )
    }

    fn state(&self) -> ScopeState {
        self.store.load().unwrap()
    }
}

fn envelope(record: &FoldRecord) -> id_store::sidecar_snapshot::SidecarEnvelopeV1 {
    let FoldRecord::Snapshot(envelope) = record.clone() else {
        panic!("not a snapshot");
    };
    envelope
}

/// Three snapshots over the genesis locations, and the sidecar
/// head at the third.
fn three_snapshots() -> (Vec<FoldRecord>, SidecarHeadV1) {
    let mut producer = Producer::new();
    let records: Vec<FoldRecord> = (0..3)
        .map(|_| producer.snapshot(&vectors(&GENESIS)))
        .collect();
    let (e0, e1, e2) = (
        envelope(&records[0]),
        envelope(&records[1]),
        envelope(&records[2]),
    );
    let head = SidecarHeadV1::genesis(&e0, &key())
        .unwrap()
        .advance(&e0, &e1, &key())
        .unwrap()
        .advance(&e1, &e2, &key())
        .unwrap();
    (records, head)
}

#[test]
fn missed_snapshots_heal_from_the_head_chain() {
    let (records, head) = three_snapshots();

    let mut healed = Harness::new();
    healed.run(&records[..1]);
    healed.publish(&records[1..]);

    let mut direct = Harness::new();
    direct.run(&records);

    let outcome = healed
        .reconcile(Some(&head), &ReconcileConfig::default())
        .unwrap();
    assert_eq!(outcome.snapshots_folded, 2);
    assert_eq!(outcome.tombstones_folded, 0);
    assert_eq!(outcome.rejected, None);
    assert_eq!(healed.state().rows(), direct.state().rows());
    assert_eq!(healed.state().cursor(), direct.state().cursor());
    assert_eq!(healed.state().outbox(), direct.state().outbox());

    // A second pass at the same head folds nothing again.
    let again = healed
        .reconcile(Some(&head), &ReconcileConfig::default())
        .unwrap();
    assert_eq!(again.snapshots_folded, 0);
    assert_eq!(healed.state().outbox(), direct.state().outbox());
}

#[test]
fn missed_tombstone_folds_and_behind_cursor_is_reported() {
    let (records, _head) = three_snapshots();
    let mut harness = Harness::new();
    harness.run(&records);

    let mut producer = Producer::new();
    producer.next_generation = 3;
    producer.next_sequence = 0;
    let missed = producer.tombstone(TombstoneKind::Delete, &vector("laptop-incoming"));
    // An unfolded tombstone issued against generation 1: its order
    // is behind the cursor (head generation 2) and can never fold.
    let behind = Producer::tombstone_at(1, 7, TombstoneKind::Delete, &vector("tar-member"));
    harness.publish(&[missed, behind.clone()]);

    let outcome = harness
        .reconcile(None, &ReconcileConfig::default())
        .unwrap();
    assert_eq!(outcome.tombstones_folded, 1);
    assert_eq!(outcome.skipped, 0);
    assert_eq!(outcome.behind_cursor.len(), 1);
    assert_eq!(
        outcome.behind_cursor[0].id,
        behind.id().unwrap(),
        "the behind-cursor tombstone is reported for re-issue"
    );
    // The healed delete queued exactly one release.
    let state = harness.state();
    let releases = state
        .outbox()
        .iter()
        .filter(|signal| signal.kind == id_store::vfs_projector::SignalKind::Release)
        .count();
    assert_eq!(releases, 1);

    // The folded tombstone is now skipped as already folded; the
    // behind-cursor one is still reported, never folded.
    let again = harness
        .reconcile(None, &ReconcileConfig::default())
        .unwrap();
    assert_eq!(again.tombstones_folded, 0);
    assert_eq!(again.skipped, 1);
    assert_eq!(again.behind_cursor.len(), 1);
}

#[test]
fn seal_at_threshold_then_audit_clean_and_idempotent() {
    let (records, _head) = three_snapshots();
    let mut harness = Harness::new();
    harness.run(&records[..2]);

    let config = ReconcileConfig {
        seal_threshold_records: 2,
    };
    let outcome = harness.reconcile(None, &config).unwrap();
    let sealed = outcome.sealed.expect("threshold reached, sealed");
    assert_eq!(sealed.epoch, records[1].order());
    let audit = outcome.audit.expect("audited at the new seal");
    assert_eq!(audit.epoch, sealed.epoch);
    assert_eq!(audit.findings, 0);
    assert_eq!(outcome.divergence, None);
    assert!(harness.state().unsealed().is_empty());

    let again = harness.reconcile(None, &config).unwrap();
    assert_eq!(again.sealed, None);
    assert_eq!(again.audit.map(|audit| audit.findings), Some(0));
    assert_eq!(again.divergence, None);
}

#[test]
fn audit_reports_divergence_when_a_sealed_record_vanishes() {
    let (records, _head) = three_snapshots();
    let mut harness = Harness::new();
    harness.run(&records[..2]);
    let config = ReconcileConfig {
        seal_threshold_records: 2,
    };
    harness.reconcile(None, &config).unwrap();

    let key = records[0]
        .manifest_record(&harness.layout)
        .unwrap()
        .key;
    harness.bucket.remove(&key);

    let outcome = harness.reconcile(None, &config).unwrap();
    assert!(matches!(
        outcome.divergence,
        Some(Divergence::Rebuild(RebuildError::MissingRecord { .. }))
    ));
}

#[test]
fn head_chain_with_a_missing_link_errors() {
    let (records, head) = three_snapshots();
    let mut harness = Harness::new();
    harness.run(&records[..1]);
    harness.publish(&records[1..]);
    let key = records[1]
        .manifest_record(&harness.layout)
        .unwrap()
        .key;
    harness.bucket.remove(&key);

    let error = harness
        .reconcile(Some(&head), &ReconcileConfig::default())
        .unwrap_err();
    assert!(matches!(error, ReconcileError::MissingSnapshot { .. }));
    // Nothing of the partial chain folded.
    assert_eq!(harness.state().cursor().head_generation, Some(0));
}
