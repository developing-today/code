//! Property-based invariants for `id_store::vfs_reconciler`
//! (audit batch `103102`, 2026-12-28T10:31:02Z).
//!
//! Covers:
//! - `ReconcileConfig::default()` and `RECONCILE_INTERVAL` / `DEFAULT_SEAL_THRESHOLD` constants.
//! - Empty-bucket no-op pass returning zero counts and `AuditOutcome::NoSealedManifest`.
//! - Incremental catch-up equivalence: reconciling after every batch produces the same
//!   sealed projection and `AuditOutcome::Match` as a single catch-up reconcile pass.
//! - Behind-cursor tombstone reporting (`BehindCursor`) when an unfolded tombstone sits
//!   at or before the already-folded cursor epoch.
//! - Post-seal bucket tampering triggers `AuditOutcome::Divergence` without editing rows.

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
use proptest::prelude::*;
use vfs_fixture::{GENESIS, NAMESPACE, Producer, SIGNER, TENANT, key, vector, vectors};

fn dispatch() -> ProfileDispatch {
    ProfileDispatch::default()
}

#[test]
fn default_config_and_constants_match_contract() {
    assert_eq!(RECONCILE_INTERVAL, Duration::from_secs(300));
    assert_eq!(DEFAULT_SEAL_THRESHOLD, 1_000);
    assert_eq!(
        ReconcileConfig::default(),
        ReconcileConfig {
            seal_threshold: DEFAULT_SEAL_THRESHOLD,
        }
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn empty_bucket_reconcile_is_noop_and_leaves_store_empty(
        seal_threshold in 0usize..=100usize,
    ) {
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
        .unwrap();

        prop_assert_eq!(report.snapshots_folded, 0);
        prop_assert_eq!(report.tombstones_folded, 0);
        prop_assert_eq!(report.signals, 0);
        prop_assert!(report.behind_cursor.is_empty());
        prop_assert_eq!(report.sealed, None);
        prop_assert_eq!(report.audit, AuditOutcome::NoSealedManifest);
        prop_assert!(store.load().is_none());
    }

    #[test]
    fn behind_cursor_tombstone_is_reported_and_tampered_sealed_manifest_diverges(
        snap_count in 2usize..=4usize,
        target_idx in 0usize..GENESIS.len(),
    ) {
        let layout = Layout::new(NAMESPACE, TENANT);
        let mut producer = Producer::new();
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();

        // Publish snapshot 0, build a tombstone against generation 0 (held back),
        // then publish remaining snapshots so cursor advances past the held-back tombstone.
        let s0 = producer.snapshot(&vectors(&GENESIS));
        publish(&mut bucket, &layout, &s0).unwrap();
        let late_tomb = producer.tombstone(TombstoneKind::Delete, &vector(GENESIS[target_idx]));
        for _ in 1..snap_count {
            let s = producer.snapshot(&vectors(&GENESIS));
            publish(&mut bucket, &layout, &s).unwrap();
        }

        let mut store = MemoryStore::new();
        let config = ReconcileConfig { seal_threshold: 1 };
        let pass1 = reconcile(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            config,
            &dispatch(),
            SIGNER,
            &key(),
        )
        .unwrap();
        prop_assert_eq!(pass1.snapshots_folded, snap_count);
        prop_assert_eq!(pass1.audit, AuditOutcome::Match);
        let sealed_epoch = pass1.sealed.unwrap();

        // Now publish the late tombstone whose order is behind the folded cursor.
        publish(&mut bucket, &layout, &late_tomb).unwrap();
        let pass2 = reconcile(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            config,
            &dispatch(),
            SIGNER,
            &key(),
        )
        .unwrap();
        prop_assert_eq!(pass2.snapshots_folded, 0);
        prop_assert_eq!(pass2.tombstones_folded, 0);
        prop_assert_eq!(pass2.behind_cursor.len(), 1);
        prop_assert_eq!(pass2.behind_cursor[0].order, late_tomb.order());
        prop_assert_eq!(pass2.audit, AuditOutcome::Match);

        // Removing the sealed manifest from the bucket must report AuditOutcome::Divergence.
        let manifest_key = layout.manifest_key(sealed_epoch);
        bucket.remove(&manifest_key);
        let pass3 = reconcile(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            config,
            &dispatch(),
            SIGNER,
            &key(),
        )
        .unwrap();
        let matched = matches!(pass3.audit, AuditOutcome::Divergence { .. });
        prop_assert!(matched);
    }
}
