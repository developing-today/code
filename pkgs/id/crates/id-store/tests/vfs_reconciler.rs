//! The VFS reconciler (#18489, fourth slice; design H3 #14179 §4).
//!
//! Oracles:
//! - **Missed snapshots.** Records published to the bucket but
//!   never notified fold in chain order when the reconciler walks
//!   the head's parent chain, with the §7 signal totals.
//! - **Missed tombstones.** An unfolded tombstone past the cursor
//!   folds; one at or before the cursor is reported for re-issue
//!   and does not fold.
//! - **Catch-up.** One pass over several missed generations ends
//!   with the same rows as a pass after each of them (#29406), and
//!   a tombstone that is rejected does not hold back the snapshots
//!   after it.
//! - **Seal.** At the H2 §4.4 record threshold the pass seals a
//!   generation, and the step-4 audit then matches.
//! - **Divergence.** A bucket that no longer reproduces the sealed
//!   manifest is reported as a divergence, never repaired by hand.
//! - **Broken chain.** A head whose parent walk cannot reach the
//!   folded head stops the pass before anything folds.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod vfs_fixture;

use std::collections::BTreeMap;

use id_core::hash_profile::ProfileDispatch;

use id_store::location_index::TombstoneKind;
use id_store::vfs_manifest::Layout;
use id_store::vfs_projector::{FoldRecord, MemoryStore, ScopeStore, publish, run};
use id_store::vfs_reconciler::{
    AuditOutcome, ReconcileConfig, ReconcileError, ReconcileReport, reconcile,
};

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

    fn reconcile(&mut self, config: ReconcileConfig) -> ReconcileReport {
        reconcile(
            &mut self.store,
            &mut self.bucket,
            NAMESPACE,
            TENANT,
            config,
            &dispatch(),
            SIGNER,
            &key(),
        )
        .unwrap()
    }
}

/// The H3 §7 records: S0, S1, S2, T0, T1, T2.
fn golden_records() -> Vec<FoldRecord> {
    let mut producer = Producer::new();
    let s0 = producer.snapshot(&vectors(&GENESIS));
    let mut names = GENESIS;
    names[1] = "r2-upload-renamed";
    let s1 = producer.snapshot(&vectors(&names));
    names[3] = "laptop-incoming-moved";
    let s2 = producer.snapshot(&vectors(&names));
    let t0 = producer.tombstone(TombstoneKind::Delete, &vector("laptop-incoming"));
    let t1 = producer.tombstone(TombstoneKind::Delete, &vector("drive-shared"));
    let t2 = producer.tombstone(TombstoneKind::Stale, &vector("tar-member"));
    vec![s0, s1, s2, t0, t1, t2]
}

#[test]
fn empty_bucket_is_an_empty_pass() {
    let mut harness = Harness::new();
    let report = harness.reconcile(ReconcileConfig::default());
    assert_eq!(report.snapshots_folded, 0);
    assert_eq!(report.tombstones_folded, 0);
    assert_eq!(report.signals, 0);
    assert!(report.behind_cursor.is_empty());
    assert_eq!(report.sealed, None);
    assert_eq!(report.audit, AuditOutcome::NoSealedManifest);
    assert!(harness.store.load().is_none());
}

#[test]
fn missed_snapshots_and_tombstones_fold_from_the_bucket() {
    let records = golden_records();
    let mut harness = Harness::new();
    // Published but never notified: the projector saw nothing.
    harness.publish(&records);
    let report = harness.reconcile(ReconcileConfig::default());
    assert_eq!(report.snapshots_folded, 3);
    assert_eq!(report.tombstones_folded, 3);
    // §7 totals: seven asserts (S0 six, S2 one) and two releases.
    assert_eq!(report.signals, 9);
    assert!(report.behind_cursor.is_empty());
    assert_eq!(report.sealed, None);
    let state = harness.store.load().unwrap();
    assert_eq!(state.rows().len(), 7);
    assert_eq!(state.outbox().len(), 9);
    // A second pass finds nothing to do.
    let again = harness.reconcile(ReconcileConfig::default());
    assert_eq!(again.snapshots_folded, 0);
    assert_eq!(again.tombstones_folded, 0);
    assert_eq!(again.signals, 0);
}

#[test]
fn tombstone_behind_the_cursor_is_reported_not_folded() {
    let records = golden_records();
    let mut harness = Harness::new();
    harness.publish(&records);
    run(
        &mut harness.store,
        NAMESPACE,
        TENANT,
        &records,
        records.len(),
        &dispatch(),
    )
    .unwrap();
    // A tombstone issued against generation 0 that only reaches
    // the bucket now: its order is behind the cursor.
    let late = Producer::tombstone_at(0, 7, TombstoneKind::Delete, &vector("r2-upload"));
    harness.publish(&[late.clone()]);
    let report = harness.reconcile(ReconcileConfig::default());
    assert_eq!(report.tombstones_folded, 0);
    assert_eq!(report.behind_cursor.len(), 1);
    assert_eq!(report.behind_cursor[0].order, late.order());
    assert_eq!(report.behind_cursor[0].id, late.id().unwrap());
}

#[test]
fn seal_at_threshold_then_audit_matches() {
    let records = golden_records();
    let mut harness = Harness::new();
    harness.publish(&records);
    let config = ReconcileConfig { seal_threshold: 3 };
    let report = harness.reconcile(config);
    assert_eq!(report.sealed, Some(records.last().unwrap().order()));
    assert_eq!(report.audit, AuditOutcome::Match);
    // The next pass seals nothing new and still audits clean.
    let again = harness.reconcile(config);
    assert_eq!(again.sealed, None);
    assert_eq!(again.audit, AuditOutcome::Match);
}

#[test]
fn missing_sealed_record_is_a_divergence() {
    let records = golden_records();
    let mut harness = Harness::new();
    harness.publish(&records);
    let config = ReconcileConfig { seal_threshold: 3 };
    let report = harness.reconcile(config);
    assert_eq!(report.audit, AuditOutcome::Match);
    // Remove the last tombstone's object: the bucket no longer
    // reproduces the sealed manifest.
    let t2 = records.last().unwrap();
    let entry = t2.manifest_record(&harness.layout).unwrap();
    harness.bucket.remove(&entry.key);
    let report = harness.reconcile(config);
    assert!(
        matches!(report.audit, AuditOutcome::Divergence { .. }),
        "expected divergence, got {:?}",
        report.audit
    );
}

#[test]
fn broken_snapshot_chain_stops_the_pass() {
    let mut producer = Producer::new();
    let s0 = producer.snapshot(&vectors(&GENESIS));
    let _s1 = producer.snapshot(&vectors(&GENESIS));
    let s2 = producer.snapshot(&vectors(&GENESIS));
    let mut harness = Harness::new();
    // S1 never reached the bucket: the walk from S2 cannot reach
    // the folded head (genesis state: nothing folded).
    harness.publish(&[s0, s2]);
    let error = reconcile(
        &mut harness.store,
        &mut harness.bucket,
        NAMESPACE,
        TENANT,
        ReconcileConfig::default(),
        &dispatch(),
        SIGNER,
        &key(),
    )
    .unwrap_err();
    assert_eq!(error, ReconcileError::BrokenChain { head_generation: 2 });
    assert!(harness.store.load().is_none());
}

/// Deletes issued between snapshots: S0, T(0), S1, T(1), S2.
fn interleaved_records() -> Vec<FoldRecord> {
    let mut producer = Producer::new();
    let s0 = producer.snapshot(&vectors(&GENESIS));
    let t0 = producer.tombstone(TombstoneKind::Delete, &vector("drive-shared"));
    let s1 = producer.snapshot(&vectors(&["r2-upload"]));
    let t1 = producer.tombstone(TombstoneKind::Stale, &vector("tar-member"));
    let s2 = producer.snapshot(&vectors(&["r2-upload"]));
    vec![s0, t0, s1, t1, s2]
}

#[test]
fn one_catch_up_pass_matches_a_pass_after_each_record() {
    let records = interleaved_records();
    let mut stepwise = Harness::new();
    for record in &records {
        stepwise.publish(std::slice::from_ref(record));
        assert!(
            stepwise
                .reconcile(ReconcileConfig::default())
                .behind_cursor
                .is_empty()
        );
    }

    let mut catch_up = Harness::new();
    catch_up.publish(&records);
    let report = catch_up.reconcile(ReconcileConfig::default());
    assert_eq!(report.snapshots_folded, 3);
    assert_eq!(report.tombstones_folded, 2);
    assert!(report.behind_cursor.is_empty());

    let (once, each) = (
        catch_up.store.load().unwrap(),
        stepwise.store.load().unwrap(),
    );
    assert_eq!(once.rows(), each.rows());
    assert_eq!(once.epoch(), each.epoch());
    assert_eq!(once.outbox(), each.outbox());
}

#[test]
fn a_rejected_tombstone_does_not_hold_back_later_snapshots() {
    let mut producer = Producer::new();
    let s0 = producer.snapshot(&vectors(&GENESIS));
    // Two different deletes claim the same place in the order, so
    // whichever comes second is rejected.
    let first = Producer::tombstone_at(0, 0, TombstoneKind::Delete, &vector("drive-shared"));
    let second = Producer::tombstone_at(0, 0, TombstoneKind::Delete, &vector("tar-member"));
    let s1 = producer.snapshot(&vectors(&["r2-upload"]));
    let mut harness = Harness::new();
    harness.publish(&[s0, first, second, s1.clone()]);
    let report = harness.reconcile(ReconcileConfig::default());
    assert_eq!(report.snapshots_folded, 2);
    assert_eq!(report.tombstones_folded, 1);
    assert_eq!(harness.store.load().unwrap().epoch(), Some(s1.order()));
    // The next pass names the one that could not fold.
    let again = harness.reconcile(ReconcileConfig::default());
    assert_eq!(again.snapshots_folded + again.tombstones_folded, 0);
    assert_eq!(again.behind_cursor.len(), 1);
}
