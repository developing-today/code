//! Additive property-based tests for `id_store::vfs_reconciler` covering empty
//! bucket no-op & default config constants, `seal_threshold == 0` clamping and
//! resilience to corrupt bucket objects, incremental partial catch-up parity vs
//! single-pass reconcile, `ReconcileError::BrokenChain` on missing intermediate
//! snapshots, and sorted behind-cursor tombstone reporting (Refs #14179,
//! #18489, #29406, #4405, #20785).

mod vfs_fixture;

use std::collections::BTreeMap;
use std::time::Duration;

use id_core::hash_profile::ProfileDispatch;
use id_store::location_index::TombstoneKind;
use id_store::vfs_manifest::Layout;
use id_store::vfs_projector::{FoldRecord, MemoryStore, ScopeStore, publish};
use id_store::vfs_reconciler::{
    AuditOutcome, DEFAULT_SEAL_THRESHOLD, RECONCILE_INTERVAL, ReconcileConfig, ReconcileError,
    reconcile,
};
use proptest::prelude::*;

use vfs_fixture::{NAMESPACE, Producer, SIGNER, TENANT, key, located};

fn dispatch() -> ProfileDispatch {
    ProfileDispatch::default()
}

fn build_snapshot_chain(count: usize, seed_ts: u64) -> Vec<FoldRecord> {
    let mut producer = Producer::new();
    let mut out = Vec::with_capacity(count);
    for idx in 0..count {
        let entry = located(
            idx,
            idx % 3,
            seed_ts.saturating_add(idx as u64),
            idx % 2 == 0,
        );
        out.push(producer.snapshot(std::slice::from_ref(&entry)));
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// Empty bucket reconciliation is a pure no-op across arbitrary thresholds,
    /// and default constants match H2/H3 specification values.
    #[test]
    fn prop_empty_bucket_noop_and_config_constants(
        seal_threshold in 0usize..=2_000,
    ) {
        prop_assert_eq!(RECONCILE_INTERVAL, Duration::from_secs(5 * 60));
        prop_assert_eq!(DEFAULT_SEAL_THRESHOLD, 1_000);
        prop_assert_eq!(
            ReconcileConfig::default(),
            ReconcileConfig {
                seal_threshold: DEFAULT_SEAL_THRESHOLD,
            }
        );

        let mut store = MemoryStore::new();
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let report = reconcile(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            ReconcileConfig { seal_threshold },
            &dispatch(),
            SIGNER,
            &key(),
        )
        .map_err(|err| TestCaseError::fail(format!("empty reconcile failed: {err}")))?;

        prop_assert_eq!(report.snapshots_folded, 0);
        prop_assert_eq!(report.tombstones_folded, 0);
        prop_assert_eq!(report.signals, 0);
        prop_assert!(report.behind_cursor.is_empty());
        prop_assert!(report.sealed.is_none());
        prop_assert_eq!(report.audit, AuditOutcome::NoSealedManifest);
        prop_assert!(store.load().is_none());
        prop_assert!(bucket.is_empty());
    }

    /// `seal_threshold == 0` clamps to 1 (sealing immediately when >= 1 record
    /// folds), and undecodable garbage objects under snapshot/tombstone prefixes
    /// are ignored without breaking catch-up or audit.
    #[test]
    fn prop_seal_threshold_zero_clamps_and_ignores_corrupt_objects(
        snap_count in 1usize..=4,
        seed_ts in 1_700_000_000_000u64..1_700_000_050_000u64,
        garbage_snap in proptest::collection::vec(any::<u8>(), 1..=32),
        garbage_tomb in proptest::collection::vec(any::<u8>(), 1..=32),
    ) {
        let records = build_snapshot_chain(snap_count, seed_ts);
        let layout = Layout::new(NAMESPACE, TENANT);
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for record in &records {
            publish(&mut bucket, &layout, record)
                .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;
        }
        // Inject corrupt blobs under both prefixes; reconciler must skip them.
        bucket.insert(format!("{}corrupt-snap.bin", layout.snapshots_prefix()), garbage_snap);
        bucket.insert(format!("{}corrupt-tomb.bin", layout.tombstones_prefix()), garbage_tomb);

        let mut store = MemoryStore::new();
        let report = reconcile(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            ReconcileConfig { seal_threshold: 0 },
            &dispatch(),
            SIGNER,
            &key(),
        )
        .map_err(|err| TestCaseError::fail(format!("reconcile with garbage failed: {err}")))?;

        prop_assert_eq!(report.snapshots_folded, snap_count);
        prop_assert_eq!(report.tombstones_folded, 0);
        prop_assert!(report.sealed.is_some());
        prop_assert_eq!(report.audit, AuditOutcome::Match);
    }

    /// Reconciling a snapshot chain in two incremental passes yields the exact
    /// same folded `ScopeState` as a single-pass catch-up over the full bucket.
    #[test]
    fn prop_incremental_reconcile_matches_single_pass_catchup(
        snap_count in 2usize..=6,
        split_raw in 1usize..6,
        seed_ts in 1_700_000_000_000u64..1_700_000_050_000u64,
    ) {
        let split = (split_raw % (snap_count - 1)) + 1;
        let records = build_snapshot_chain(snap_count, seed_ts);
        let layout = Layout::new(NAMESPACE, TENANT);
        let high_cfg = ReconcileConfig {
            seal_threshold: snap_count + 10,
        };

        // Incremental two-pass bucket + store.
        let mut inc_bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let mut inc_store = MemoryStore::new();
        for record in &records[..split] {
            publish(&mut inc_bucket, &layout, record)
                .map_err(|err| TestCaseError::fail(format!("publish part 1: {err}")))?;
        }
        let r1 = reconcile(
            &mut inc_store,
            &mut inc_bucket,
            NAMESPACE,
            TENANT,
            high_cfg,
            &dispatch(),
            SIGNER,
            &key(),
        )
        .map_err(|err| TestCaseError::fail(format!("reconcile pass 1: {err}")))?;
        prop_assert_eq!(r1.snapshots_folded, split);

        for record in &records[split..] {
            publish(&mut inc_bucket, &layout, record)
                .map_err(|err| TestCaseError::fail(format!("publish part 2: {err}")))?;
        }
        let r2 = reconcile(
            &mut inc_store,
            &mut inc_bucket,
            NAMESPACE,
            TENANT,
            high_cfg,
            &dispatch(),
            SIGNER,
            &key(),
        )
        .map_err(|err| TestCaseError::fail(format!("reconcile pass 2: {err}")))?;
        prop_assert_eq!(r2.snapshots_folded, snap_count - split);

        // Single-pass catch-up bucket + store.
        let mut one_bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for record in &records {
            publish(&mut one_bucket, &layout, record)
                .map_err(|err| TestCaseError::fail(format!("publish full: {err}")))?;
        }
        let mut one_store = MemoryStore::new();
        let r_all = reconcile(
            &mut one_store,
            &mut one_bucket,
            NAMESPACE,
            TENANT,
            high_cfg,
            &dispatch(),
            SIGNER,
            &key(),
        )
        .map_err(|err| TestCaseError::fail(format!("reconcile single pass: {err}")))?;
        prop_assert_eq!(r_all.snapshots_folded, snap_count);
        prop_assert_eq!(inc_store.load(), one_store.load());
    }

    /// Removing any intermediate snapshot from the bucket causes `reconcile` to
    /// fail closed with `ReconcileError::BrokenChain` before folding anything.
    #[test]
    fn prop_missing_intermediate_snapshot_returns_broken_chain(
        snap_count in 3usize..=6,
        drop_raw in 0usize..6,
        seed_ts in 1_700_000_000_000u64..1_700_000_050_000u64,
    ) {
        let drop_idx = 1 + (drop_raw % (snap_count - 2));
        let records = build_snapshot_chain(snap_count, seed_ts);
        let layout = Layout::new(NAMESPACE, TENANT);
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for (idx, record) in records.iter().enumerate() {
            if idx == drop_idx {
                continue;
            }
            publish(&mut bucket, &layout, record)
                .map_err(|err| TestCaseError::fail(format!("publish idx {idx}: {err}")))?;
        }

        let mut store = MemoryStore::new();
        let res = reconcile(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            ReconcileConfig::default(),
            &dispatch(),
            SIGNER,
            &key(),
        );

        let expected_head_gen = (snap_count.saturating_sub(1)) as u64;
        prop_assert_eq!(
            &res,
            &Err(ReconcileError::BrokenChain {
                head_generation: expected_head_gen,
            })
        );
        if let Err(err) = res {
            let msg = err.to_string();
            prop_assert!(msg.contains(&expected_head_gen.to_string()));
        }
        prop_assert!(store.load().is_none());
    }

    /// Unfolded tombstones whose order is at or before the current cursor are
    /// reported in `report.behind_cursor` in sorted `EpochKey` order and never
    /// folded, while the sealed audit stays `AuditOutcome::Match`.
    #[test]
    fn prop_behind_cursor_tombstones_reported_sorted_and_unfolded(
        seed_ts in 1_700_000_000_000u64..1_700_000_050_000u64,
        late_count in 1usize..=3,
    ) {
        let mut producer = Producer::new();
        let target0 = located(0, 0, seed_ts, false);
        let snap1 = producer.snapshot(std::slice::from_ref(&target0));

        // Capture late tombstones against generation 1 before publishing snap2.
        let mut late_tombstones = Vec::with_capacity(late_count);
        for i in 0..late_count {
            let target = located(i, 0, seed_ts, false);
            let kind = if i % 2 == 0 {
                TombstoneKind::Delete
            } else {
                TombstoneKind::Stale
            };
            late_tombstones.push(producer.tombstone(kind, &target));
        }

        let target1 = located(1, 1, seed_ts.saturating_add(10), false);
        let snap2 = producer.snapshot(std::slice::from_ref(&target1));

        let layout = Layout::new(NAMESPACE, TENANT);
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        publish(&mut bucket, &layout, &snap1)
            .map_err(|err| TestCaseError::fail(format!("publish snap1: {err}")))?;
        publish(&mut bucket, &layout, &snap2)
            .map_err(|err| TestCaseError::fail(format!("publish snap2: {err}")))?;

        let mut store = MemoryStore::new();
        let first = reconcile(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            ReconcileConfig { seal_threshold: 2 },
            &dispatch(),
            SIGNER,
            &key(),
        )
        .map_err(|err| TestCaseError::fail(format!("first reconcile: {err}")))?;
        prop_assert_eq!(first.snapshots_folded, 2);
        prop_assert!(first.sealed.is_some());
        prop_assert_eq!(first.audit, AuditOutcome::Match);

        // Now publish the late tombstones that belong to generation 1 (behind cursor).
        for tomb in &late_tombstones {
            publish(&mut bucket, &layout, tomb)
                .map_err(|err| TestCaseError::fail(format!("publish late tomb: {err}")))?;
        }

        let second = reconcile(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            ReconcileConfig { seal_threshold: 2 },
            &dispatch(),
            SIGNER,
            &key(),
        )
        .map_err(|err| TestCaseError::fail(format!("second reconcile: {err}")))?;

        prop_assert_eq!(second.snapshots_folded, 0);
        prop_assert_eq!(second.tombstones_folded, 0);
        prop_assert_eq!(second.behind_cursor.len(), late_count);
        for pair in second.behind_cursor.windows(2) {
            prop_assert!(pair[0].order <= pair[1].order);
        }
        prop_assert_eq!(second.audit, AuditOutcome::Match);
    }
}
