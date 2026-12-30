#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod vfs_fixture;

use std::collections::BTreeMap;

use id_core::hash_profile::ProfileDispatch;
use id_store::location_index::TombstoneKind;
use id_store::vfs_manifest::Layout;
use id_store::vfs_projector::{FoldRecord, MemoryStore, ScopeStore, publish};
use id_store::vfs_reconciler::{AuditOutcome, ReconcileConfig, reconcile};
use proptest::prelude::*;

use vfs_fixture::{GENESIS, NAMESPACE, Producer, SIGNER, TENANT, key, vector, vectors};

fn build_records(snapshot_count: usize, tombstone_count: usize) -> Vec<FoldRecord> {
    let mut producer = Producer::new();
    let mut names = GENESIS;
    let mut out = Vec::with_capacity(snapshot_count + tombstone_count);
    for idx in 0..snapshot_count {
        if idx > 0 {
            let slot = idx % names.len();
            names[slot] = match idx {
                1 => "r2-upload-renamed",
                2 => "laptop-incoming-moved",
                // The shared H1 vectors have no `drive-shared-updated`
                // record; `drive-with-member` is the updated drive record.
                _ => "drive-with-member",
            };
        }
        out.push(producer.snapshot(&vectors(&names)));
    }
    let targets = ["laptop-incoming", "drive-shared", "tar-member"];
    for idx in 0..tombstone_count {
        let kind = if idx % 2 == 0 {
            TombstoneKind::Delete
        } else {
            TombstoneKind::Stale
        };
        out.push(producer.tombstone(kind, &vector(targets[idx % targets.len()])));
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn prop_catchup_pass_matches_incremental_reconcile_across_chain_lengths(
        snapshot_count in 1usize..=4,
        tombstone_count in 0usize..=3,
    ) {
        let records = build_records(snapshot_count, tombstone_count);
        let dispatch = ProfileDispatch::default();
        let layout = Layout::new(NAMESPACE, TENANT);
        let signing_key = key();

        let mut bucket_catchup: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let mut store_catchup = MemoryStore::new();
        for rec in &records {
            publish(&mut bucket_catchup, &layout, rec).unwrap();
        }
        let catchup_report = reconcile(
            &mut store_catchup,
            &mut bucket_catchup,
            NAMESPACE,
            TENANT,
            ReconcileConfig::default(),
            &dispatch,
            SIGNER,
            &signing_key,
        )
        .unwrap();
        prop_assert_eq!(catchup_report.snapshots_folded, snapshot_count);
        prop_assert_eq!(catchup_report.tombstones_folded, tombstone_count);
        prop_assert!(catchup_report.behind_cursor.is_empty());

        let second_pass = reconcile(
            &mut store_catchup,
            &mut bucket_catchup,
            NAMESPACE,
            TENANT,
            ReconcileConfig::default(),
            &dispatch,
            SIGNER,
            &signing_key,
        )
        .unwrap();
        prop_assert_eq!(second_pass.snapshots_folded, 0);
        prop_assert_eq!(second_pass.tombstones_folded, 0);
        prop_assert_eq!(second_pass.signals, 0);

        let mut bucket_inc: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let mut store_inc = MemoryStore::new();
        for rec in &records {
            publish(&mut bucket_inc, &layout, rec).unwrap();
            reconcile(
                &mut store_inc,
                &mut bucket_inc,
                NAMESPACE,
                TENANT,
                ReconcileConfig::default(),
                &dispatch,
                SIGNER,
                &signing_key,
            )
            .unwrap();
        }

        let rows_catchup = store_catchup.load().unwrap().rows();
        let rows_inc = store_inc.load().unwrap().rows();
        prop_assert_eq!(rows_catchup, rows_inc);
    }

    #[test]
    fn prop_seal_threshold_clamps_zero_and_audit_matches_after_seal(
        snapshot_count in 1usize..=4,
        tombstone_count in 0usize..=2,
        seal_threshold in 0usize..=7,
    ) {
        let records = build_records(snapshot_count, tombstone_count);
        let dispatch = ProfileDispatch::default();
        let layout = Layout::new(NAMESPACE, TENANT);
        let signing_key = key();

        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let mut store = MemoryStore::new();
        for rec in &records {
            publish(&mut bucket, &layout, rec).unwrap();
        }

        let report = reconcile(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            ReconcileConfig { seal_threshold },
            &dispatch,
            SIGNER,
            &signing_key,
        )
        .unwrap();

        let total_records = snapshot_count + tombstone_count;
        let effective_threshold = seal_threshold.max(1);
        if total_records >= effective_threshold {
            prop_assert!(report.sealed.is_some());
            prop_assert_eq!(report.audit, AuditOutcome::Match);
        } else {
            prop_assert!(report.sealed.is_none());
            prop_assert_eq!(report.audit, AuditOutcome::NoSealedManifest);
        }
    }

    #[test]
    fn prop_late_tombstones_behind_cursor_reported_without_folding(
        snapshot_count in 2usize..=4,
        late_count in 1usize..=3,
    ) {
        let records = build_records(snapshot_count, 0);
        let dispatch = ProfileDispatch::default();
        let layout = Layout::new(NAMESPACE, TENANT);
        let signing_key = key();

        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let mut store = MemoryStore::new();
        for rec in &records {
            publish(&mut bucket, &layout, rec).unwrap();
        }
        reconcile(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            ReconcileConfig::default(),
            &dispatch,
            SIGNER,
            &signing_key,
        )
        .unwrap();

        let late_targets = ["r2-upload", "drive-shared", "tar-member"];
        for idx in 0..late_count {
            let late = Producer::tombstone_at(
                0,
                u64::try_from(idx + 1).unwrap(),
                TombstoneKind::Delete,
                &vector(late_targets[idx]),
            );
            publish(&mut bucket, &layout, &late).unwrap();
        }

        let report = reconcile(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            ReconcileConfig::default(),
            &dispatch,
            SIGNER,
            &signing_key,
        )
        .unwrap();

        prop_assert_eq!(report.tombstones_folded, 0);
        prop_assert_eq!(report.behind_cursor.len(), late_count);
        for win in report.behind_cursor.windows(2) {
            prop_assert!(win[0].order <= win[1].order);
        }
    }
}
