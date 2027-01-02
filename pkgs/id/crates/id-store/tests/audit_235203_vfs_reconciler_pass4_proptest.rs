//! Pass-4 property-based audit tests for `id_store::vfs_reconciler`.
//!
//! Covers:
//! - Incremental vs catch-up reconciliation equivalence (#29406): interleaving
//!   snapshots and tombstones across multiple generations and reconciling either
//!   after each record or in one catch-up pass produces identical serving rows
//!   and `projection_digest`.
//! - Corrupt/unparseable objects placed under `snapshots/` and `tombstones/`
//!   prefixes are skipped gracefully without breaking valid chain reconciliation.
//! - Sealed-manifest bucket tampering is surfaced as `AuditOutcome::Divergence`
//!   without mutating serving rows.
//! - Default contract constants (`RECONCILE_INTERVAL == 300s`,
//!   `ReconcileConfig::default().seal_threshold == DEFAULT_SEAL_THRESHOLD == 1_000`).
//!
//! Refs #18489, #14179, #29406.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

mod vfs_fixture;

use std::collections::BTreeMap;
use std::time::Duration;

use id_core::hash_profile::ProfileDispatch;
use id_store::location_index::TombstoneKind;
use id_store::vfs_manifest::Layout;
use id_store::vfs_projector::{FoldRecord, MemoryStore, ScopeStore, publish};
use id_store::vfs_reconciler::{
    AuditOutcome, DEFAULT_SEAL_THRESHOLD, RECONCILE_INTERVAL, ReconcileConfig, reconcile,
};
use id_store::vfs_rows::projection_digest;
use proptest::prelude::*;
use vfs_fixture::{GENESIS, NAMESPACE, Producer, SIGNER, TENANT, key, vector, vectors};

fn dispatch() -> ProfileDispatch {
    ProfileDispatch::default()
}

#[test]
fn reconcile_defaults_match_h3_and_h2_contract_constants() {
    assert_eq!(RECONCILE_INTERVAL, Duration::from_secs(5 * 60));
    assert_eq!(DEFAULT_SEAL_THRESHOLD, 1_000);
    assert_eq!(
        ReconcileConfig::default().seal_threshold,
        DEFAULT_SEAL_THRESHOLD
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn incremental_and_catchup_reconcile_produce_identical_rows_and_digest(
        steps in prop::collection::vec(prop::bool::ANY, 1..=6),
    ) {
        let mut producer = Producer::new();
        let mut records: Vec<FoldRecord> = Vec::new();
        // Always start with a genesis snapshot so subsequent tombstones have an order anchor.
        records.push(producer.snapshot(&vectors(&GENESIS)));
        for (idx, is_snap) in steps.iter().enumerate() {
            if *is_snap {
                records.push(producer.snapshot(&vectors(&GENESIS)));
            } else {
                let name = GENESIS[idx % GENESIS.len()];
                records.push(producer.tombstone(TombstoneKind::Delete, &vector(name)));
            }
        }

        let layout = Layout::new(NAMESPACE, TENANT);
        let cfg = ReconcileConfig { seal_threshold: 100 };

        // Path A: reconcile incrementally after every published record.
        let mut bucket_inc: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let mut store_inc = MemoryStore::new();
        for rec in &records {
            publish(&mut bucket_inc, &layout, rec).unwrap();
            reconcile(
                &mut store_inc,
                &mut bucket_inc,
                NAMESPACE,
                TENANT,
                cfg,
                &dispatch(),
                SIGNER,
                &key(),
            )
            .unwrap();
        }

        // Path B: publish all records, then run a single catch-up reconcile pass.
        let mut bucket_batch: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for rec in &records {
            publish(&mut bucket_batch, &layout, rec).unwrap();
        }
        let mut store_batch = MemoryStore::new();
        let catchup = reconcile(
            &mut store_batch,
            &mut bucket_batch,
            NAMESPACE,
            TENANT,
            cfg,
            &dispatch(),
            SIGNER,
            &key(),
        )
        .unwrap();

        let state_inc = store_inc.load().unwrap();
        let state_batch = store_batch.load().unwrap();
        prop_assert_eq!(state_inc.rows(), state_batch.rows());
        prop_assert_eq!(
            projection_digest(&state_inc.rows()),
            projection_digest(&state_batch.rows())
        );
        prop_assert_eq!(
            catchup.snapshots_folded + catchup.tombstones_folded,
            records.len()
        );
    }

    #[test]
    fn corrupt_objects_under_prefixes_are_skipped_without_blocking_valid_chain(
        snap_count in 1usize..=4usize,
        junk_payload in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let mut producer = Producer::new();
        let layout = Layout::new(NAMESPACE, TENANT);
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for _ in 0..snap_count {
            let rec = producer.snapshot(&vectors(&GENESIS));
            publish(&mut bucket, &layout, &rec).unwrap();
        }
        // Inject unparseable blobs under both prefixes.
        bucket.insert(format!("{}corrupt-snap.bin", layout.snapshots_prefix()), junk_payload.clone());
        bucket.insert(format!("{}corrupt-tomb.bin", layout.tombstones_prefix()), junk_payload);

        let mut store = MemoryStore::new();
        let report = reconcile(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            ReconcileConfig { seal_threshold: snap_count },
            &dispatch(),
            SIGNER,
            &key(),
        )
        .unwrap();

        prop_assert_eq!(report.snapshots_folded, snap_count);
        prop_assert_eq!(report.tombstones_folded, 0);
        prop_assert!(report.behind_cursor.is_empty());
        prop_assert!(report.sealed.is_some());
        prop_assert_eq!(report.audit, AuditOutcome::Match);
    }

    #[test]
    fn deleting_sealed_snapshot_object_triggers_audit_divergence_without_editing_rows(
        snap_count in 1usize..=3usize,
    ) {
        let mut producer = Producer::new();
        let layout = Layout::new(NAMESPACE, TENANT);
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for _ in 0..snap_count {
            let rec = producer.snapshot(&vectors(&GENESIS));
            publish(&mut bucket, &layout, &rec).unwrap();
        }

        let mut store = MemoryStore::new();
        let cfg = ReconcileConfig { seal_threshold: snap_count };
        let first = reconcile(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            cfg,
            &dispatch(),
            SIGNER,
            &key(),
        )
        .unwrap();
        prop_assert_eq!(first.audit, AuditOutcome::Match);
        let rows_before = store.load().unwrap().rows();

        // Remove one snapshot object from the bucket to break rebuild reproducibility.
        let snap_key = bucket
            .keys()
            .find(|k| k.starts_with(&layout.snapshots_prefix()))
            .cloned()
            .unwrap();
        bucket.remove(&snap_key);

        let second = reconcile(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            cfg,
            &dispatch(),
            SIGNER,
            &key(),
        )
        .unwrap();

        prop_assert!(matches!(second.audit, AuditOutcome::Divergence { .. }), "assertion failed");
        // Divergence audit must never edit serving rows in place (§6).
        prop_assert_eq!(store.load().unwrap().rows(), rows_before);
    }
}
