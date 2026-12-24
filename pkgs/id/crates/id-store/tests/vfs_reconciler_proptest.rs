//! Property-based tests for `id_store::vfs_reconciler`.
//!
//! Validates idempotent reconciliation across arbitrary snapshot/tombstone
//! chain lengths and seal thresholds, behind-cursor tombstone reporting,
//! broken-chain fail-closed atomicity, and audit divergence detection.
//!
//! Refs #18489, #14179, #4405, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

mod vfs_fixture;

use std::collections::BTreeMap;

use id_core::hash_profile::ProfileDispatch;
use id_store::location_index::TombstoneKind;
use id_store::vfs_manifest::Layout;
use id_store::vfs_projector::{FoldRecord, MemoryStore, ScopeStore, publish};
use id_store::vfs_reconciler::{AuditOutcome, ReconcileConfig, ReconcileError, reconcile};
use proptest::prelude::*;
use vfs_fixture::{GENESIS, NAMESPACE, Producer, SIGNER, TENANT, key, vector, vectors};

fn dispatch() -> ProfileDispatch {
    ProfileDispatch::default()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn reconcile_folds_missed_chain_idempotently_and_seals_at_threshold(
        snap_count in 1usize..=5usize,
        tomb_count in 0usize..=3usize,
        seal_threshold in 0usize..=8usize,
    ) {
        let mut producer = Producer::new();
        let mut records: Vec<FoldRecord> = Vec::new();
        for _ in 0..snap_count {
            records.push(producer.snapshot(&vectors(&GENESIS)));
        }
        for i in 0..tomb_count {
            let name = GENESIS[i % GENESIS.len()];
            records.push(producer.tombstone(TombstoneKind::Delete, &vector(name)));
        }

        let layout = Layout::new(NAMESPACE, TENANT);
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for rec in &records {
            publish(&mut bucket, &layout, rec).unwrap();
        }
        let mut store = MemoryStore::new();
        let config = ReconcileConfig { seal_threshold };

        let first = reconcile(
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

        prop_assert_eq!(first.snapshots_folded, snap_count);
        prop_assert_eq!(first.tombstones_folded, tomb_count);
        prop_assert!(first.behind_cursor.is_empty());

        let total = snap_count + tomb_count;
        let effective_threshold = seal_threshold.max(1);
        if total >= effective_threshold {
            prop_assert_eq!(first.sealed, Some(records.last().unwrap().order()));
            prop_assert_eq!(first.audit.clone(), AuditOutcome::Match);
        } else {
            prop_assert_eq!(first.sealed, None);
            prop_assert_eq!(first.audit.clone(), AuditOutcome::NoSealedManifest);
        }

        // Second pass must be a strict no-op on folding and sealing.
        let second = reconcile(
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
        prop_assert_eq!(second.snapshots_folded, 0);
        prop_assert_eq!(second.tombstones_folded, 0);
        prop_assert_eq!(second.signals, 0);
        prop_assert_eq!(second.sealed, None);
        prop_assert_eq!(second.audit, first.audit);
    }

    #[test]
    fn missing_intermediate_snapshot_always_fails_closed_without_mutating_store(
        chain_len in 3usize..=6usize,
        drop_idx in 1usize..=4usize,
    ) {
        let drop_pos = 1 + (drop_idx % (chain_len - 2));
        let mut producer = Producer::new();
        let mut snaps: Vec<FoldRecord> = Vec::new();
        for _ in 0..chain_len {
            snaps.push(producer.snapshot(&vectors(&GENESIS)));
        }

        let layout = Layout::new(NAMESPACE, TENANT);
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for (idx, rec) in snaps.iter().enumerate() {
            if idx != drop_pos {
                publish(&mut bucket, &layout, rec).unwrap();
            }
        }
        let mut store = MemoryStore::new();
        let err = reconcile(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            ReconcileConfig::default(),
            &dispatch(),
            SIGNER,
            &key(),
        )
        .unwrap_err();

        prop_assert_eq!(
            err,
            ReconcileError::BrokenChain {
                head_generation: u64::try_from(chain_len - 1).unwrap(),
            }
        );
        prop_assert!(store.load().is_none());
    }

    #[test]
    fn behind_cursor_tombstones_are_reported_sorted_and_never_folded(
        late_seqs in prop::collection::btree_set(1u64..=20u64, 1..=4),
    ) {
        let mut producer = Producer::new();
        let s0 = producer.snapshot(&vectors(&GENESIS));
        let s1 = producer.snapshot(&vectors(&GENESIS));
        let layout = Layout::new(NAMESPACE, TENANT);
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        publish(&mut bucket, &layout, &s0).unwrap();
        publish(&mut bucket, &layout, &s1).unwrap();

        let mut store = MemoryStore::new();
        let first = reconcile(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            ReconcileConfig::default(),
            &dispatch(),
            SIGNER,
            &key(),
        )
        .unwrap();
        prop_assert_eq!(first.snapshots_folded, 2);

        // Publish tombstones at generation 0 (strictly behind cursor at generation 1).
        for seq in &late_seqs {
            let late = Producer::tombstone_at(0, *seq, TombstoneKind::Delete, &vector("r2-upload"));
            publish(&mut bucket, &layout, &late).unwrap();
        }

        let second = reconcile(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            ReconcileConfig::default(),
            &dispatch(),
            SIGNER,
            &key(),
        )
        .unwrap();
        prop_assert_eq!(second.tombstones_folded, 0);
        prop_assert_eq!(second.behind_cursor.len(), late_seqs.len());
        for pair in second.behind_cursor.windows(2) {
            prop_assert!(pair[0].order <= pair[1].order);
        }
    }
}
