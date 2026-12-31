//! Pass-5 property-based audit suite for `id_store::vfs_reconciler` (run `064656`).
//!
//! Run telemetry:
//! - Active runtime model: Gemini (executing runtime only exposes the generic name `Gemini`)
//! - UTC timestamp: 2026-12-31T06:46:56Z
//! - Local timestamp: 2026-12-31T00:46:56-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-31T06:46:56Z|2026-12-31T00:46:56-06:00`
//! - Refs: #14179, #18489, #29406
//!
//! Invariants covered:
//! 1. Interleaved snapshot/tombstone/snapshot batch catch-up produces the exact same
//!    projection digest and epoch as incremental step-by-step reconciliation (#29406).
//! 2. Reconciling an empty bucket is a strict no-op returning `AuditOutcome::NoSealedManifest`.
//! 3. Unfolded tombstones published behind the current cursor are reported in `behind_cursor`
//!    and never folded.
//! 4. Corrupting a sealed manifest in the bucket triggers `AuditOutcome::Divergence` without
//!    mutating the serving rows held by the store.

#![allow(missing_docs)]

mod vfs_fixture;

use std::collections::BTreeMap;

use id_core::hash_profile::ProfileDispatch;
use id_store::location_index::TombstoneKind;
use id_store::vfs_manifest::Layout;
use id_store::vfs_projector::{FoldRecord, MemoryStore, ScopeStore, publish};
use id_store::vfs_reconciler::{AuditOutcome, ReconcileConfig, reconcile};
use id_store::vfs_rows::projection_digest;
use proptest::prelude::*;
use vfs_fixture::{GENESIS, NAMESPACE, Producer, SIGNER, TENANT, key, vector, vectors};

fn err_case(err: impl std::fmt::Debug) -> TestCaseError {
    TestCaseError::fail(format!("unexpected error: {err:?}"))
}

fn dispatch() -> ProfileDispatch {
    ProfileDispatch::default()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// Interleaved snapshots and tombstones folded in one batch catch-up must
    /// end with the exact same epoch and serving projection digest as incremental
    /// reconciliation after every record (#29406).
    #[test]
    fn prop_interleaved_batch_catchup_matches_incremental_reconcile(
        snap_before in 1usize..=3usize,
        tomb_mid in 1usize..=2usize,
        snap_after in 1usize..=3usize,
    ) {
        let mut producer = Producer::new();
        let mut records: Vec<FoldRecord> = Vec::new();
        for _ in 0..snap_before {
            records.push(producer.snapshot(&vectors(&GENESIS)));
        }
        for i in 0..tomb_mid {
            let name = GENESIS[i % GENESIS.len()];
            records.push(producer.tombstone(TombstoneKind::Delete, &vector(name)));
        }
        for _ in 0..snap_after {
            records.push(producer.snapshot(&vectors(&GENESIS)));
        }

        let layout = Layout::new(NAMESPACE, TENANT);
        let config = ReconcileConfig {
            seal_threshold: 100,
        };
        let disp = dispatch();
        let signing_key = key();

        // Incremental reconciliation after every published record.
        let mut bucket_inc: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let mut store_inc = MemoryStore::new();
        for rec in &records {
            publish(&mut bucket_inc, &layout, rec).map_err(err_case)?;
            reconcile(
                &mut store_inc,
                &mut bucket_inc,
                NAMESPACE,
                TENANT,
                config,
                &disp,
                SIGNER,
                &signing_key,
            )
            .map_err(err_case)?;
        }

        // Single batch catch-up after all records are published.
        let mut bucket_batch: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for rec in &records {
            publish(&mut bucket_batch, &layout, rec).map_err(err_case)?;
        }
        let mut store_batch = MemoryStore::new();
        let report = reconcile(
            &mut store_batch,
            &mut bucket_batch,
            NAMESPACE,
            TENANT,
            config,
            &disp,
            SIGNER,
            &signing_key,
        )
        .map_err(err_case)?;

        prop_assert_eq!(report.snapshots_folded, snap_before + snap_after);
        prop_assert_eq!(report.tombstones_folded, tomb_mid);
        prop_assert!(report.behind_cursor.is_empty());

        let Some(state_inc) = store_inc.load() else {
            return Err(TestCaseError::fail("incremental store unexpectedly empty"));
        };
        let Some(state_batch) = store_batch.load() else {
            return Err(TestCaseError::fail("batch store unexpectedly empty"));
        };
        prop_assert_eq!(state_batch.epoch(), state_inc.epoch());
        prop_assert_eq!(
            projection_digest(&state_batch.rows()),
            projection_digest(&state_inc.rows())
        );
    }

    /// Reconciling an empty bucket is a strict no-op and never initializes state.
    #[test]
    fn prop_empty_bucket_reconcile_is_noop_with_no_sealed_manifest(
        seal_threshold in 0usize..=50usize,
    ) {
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let mut store = MemoryStore::new();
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
        .map_err(err_case)?;

        prop_assert_eq!(report.snapshots_folded, 0);
        prop_assert_eq!(report.tombstones_folded, 0);
        prop_assert_eq!(report.signals, 0);
        prop_assert!(report.behind_cursor.is_empty());
        prop_assert_eq!(report.sealed, None);
        prop_assert_eq!(report.audit, AuditOutcome::NoSealedManifest);
        prop_assert!(store.load().is_none());
    }

    /// A tombstone whose fold order sits behind the scope's cursor must be
    /// reported in `behind_cursor` and never folded.
    #[test]
    fn prop_tombstone_published_behind_cursor_is_reported_never_folded(
        extra_snaps in 1usize..=3usize,
        target_idx in 0usize..10usize,
    ) {
        let mut producer = Producer::new();
        let s1 = producer.snapshot(&vectors(&GENESIS));
        let name = GENESIS[target_idx % GENESIS.len()];
        let late_tomb = producer.tombstone(TombstoneKind::Delete, &vector(name));
        let mut later_snaps = Vec::new();
        for _ in 0..extra_snaps {
            later_snaps.push(producer.snapshot(&vectors(&GENESIS)));
        }

        let layout = Layout::new(NAMESPACE, TENANT);
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        publish(&mut bucket, &layout, &s1).map_err(err_case)?;
        for s in &later_snaps {
            publish(&mut bucket, &layout, s).map_err(err_case)?;
        }

        let mut store = MemoryStore::new();
        let config = ReconcileConfig {
            seal_threshold: 100,
        };
        let disp = dispatch();
        let signing_key = key();

        let first = reconcile(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            config,
            &disp,
            SIGNER,
            &signing_key,
        )
        .map_err(err_case)?;
        prop_assert_eq!(first.snapshots_folded, 1 + extra_snaps);
        prop_assert!(first.behind_cursor.is_empty());

        // Publish the earlier tombstone after the cursor has already moved past it.
        publish(&mut bucket, &layout, &late_tomb).map_err(err_case)?;
        let second = reconcile(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            config,
            &disp,
            SIGNER,
            &signing_key,
        )
        .map_err(err_case)?;

        prop_assert_eq!(second.snapshots_folded, 0);
        prop_assert_eq!(second.tombstones_folded, 0);
        prop_assert_eq!(second.behind_cursor.len(), 1);
        prop_assert_eq!(second.behind_cursor[0].order, late_tomb.order());
    }

    /// Corrupting a sealed manifest in the bucket must be surfaced as
    /// `AuditOutcome::Divergence` without altering the serving rows.
    #[test]
    fn prop_corrupting_sealed_manifest_in_bucket_triggers_audit_divergence(
        snap_count in 1usize..=3usize,
    ) {
        let mut producer = Producer::new();
        let layout = Layout::new(NAMESPACE, TENANT);
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for _ in 0..snap_count {
            let rec = producer.snapshot(&vectors(&GENESIS));
            publish(&mut bucket, &layout, &rec).map_err(err_case)?;
        }

        let mut store = MemoryStore::new();
        let config = ReconcileConfig { seal_threshold: 1 };
        let disp = dispatch();
        let signing_key = key();

        let sealed_pass = reconcile(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            config,
            &disp,
            SIGNER,
            &signing_key,
        )
        .map_err(err_case)?;
        prop_assert!(sealed_pass.sealed.is_some());
        prop_assert_eq!(sealed_pass.audit, AuditOutcome::Match);

        let before_digest = match store.load() {
            Some(st) => projection_digest(&st.rows()),
            None => return Err(TestCaseError::fail("expected state after seal")),
        };

        // Corrupt all sealed manifest objects under the manifest prefix.
        let manifest_prefix = layout.manifests_prefix();
        let manifest_keys: Vec<String> = bucket
            .keys()
            .filter(|k| k.starts_with(&manifest_prefix))
            .cloned()
            .collect();
        prop_assert!(!manifest_keys.is_empty());
        for mk in manifest_keys {
            bucket.insert(mk, b"corrupted-manifest-bytes".to_vec());
        }

        let audit_pass = reconcile(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            config,
            &disp,
            SIGNER,
            &signing_key,
        )
        .map_err(err_case)?;
        prop_assert_eq!(audit_pass.snapshots_folded, 0);
        let is_divergence = matches!(audit_pass.audit, AuditOutcome::Divergence { .. });
        prop_assert!(is_divergence);

        let after_digest = match store.load() {
            Some(st) => projection_digest(&st.rows()),
            None => return Err(TestCaseError::fail("state vanished after divergence")),
        };
        prop_assert_eq!(after_digest, before_digest);
    }
}
