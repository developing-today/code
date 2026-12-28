//! Property-based catch-up, idempotence, seal-threshold, divergence-audit,
//! behind-cursor tombstone, and broken-chain tests for
//! `id_store::vfs_reconciler` (Refs #14179, #18489, #29406, #4405, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod vfs_fixture;

use std::collections::BTreeMap;

use proptest::prelude::*;

use id_core::hash_profile::ProfileDispatch;
use id_store::location_index::TombstoneKind;
use id_store::vfs_manifest::Layout;
use id_store::vfs_projector::{FoldRecord, MemoryStore, ScopeStore, publish, run};
use id_store::vfs_reconciler::{AuditOutcome, ReconcileConfig, ReconcileError, reconcile};

use vfs_fixture::{NAMESPACE, Producer, SIGNER, TENANT, key, located};

fn dispatch() -> ProfileDispatch {
    ProfileDispatch::default()
}

#[derive(Clone, Debug)]
enum Step {
    Snapshot {
        items: Vec<(usize, usize, u64, bool)>,
    },
    Tombstone {
        slot: usize,
        stale: bool,
    },
}

fn step_strategy() -> impl Strategy<Value = Step> {
    prop_oneof![
        proptest::collection::vec(
            (
                0usize..10,
                0usize..3,
                1_700_000_000_000u64..1_700_000_050_000u64,
                any::<bool>()
            ),
            1..=4,
        )
        .prop_map(|items| Step::Snapshot { items }),
        (0usize..10, any::<bool>()).prop_map(|(slot, stale)| Step::Tombstone { slot, stale }),
    ]
}

fn build_records(steps: &[Step]) -> Vec<FoldRecord> {
    let mut producer = Producer::new();
    let mut records = Vec::with_capacity(steps.len());
    for step in steps {
        match step {
            Step::Snapshot { items } => {
                let mut seen = BTreeMap::new();
                for &(slot, class, observed_at, with_object) in items {
                    seen.entry(slot)
                        .or_insert_with(|| located(slot, class, observed_at, with_object));
                }
                let entries: Vec<_> = seen.into_values().collect();
                records.push(producer.snapshot(&entries));
            }
            Step::Tombstone { slot, stale } => {
                let kind = if *stale {
                    TombstoneKind::Stale
                } else {
                    TombstoneKind::Delete
                };
                let target = located(*slot, 0, 1_700_000_000_000, false);
                // `Producer::tombstone` is a tombstone against the
                // current head: it computes `next_generation - 1`,
                // which requires a prior snapshot (every production
                // fixture use snapshots first). A tombstone step that
                // arrives before any snapshot therefore first issues
                // a snapshot asserting the target.
                if producer.head.is_none() {
                    records.push(producer.snapshot(std::slice::from_ref(&target)));
                }
                records.push(producer.tombstone(kind, &target));
            }
        }
    }
    records
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn reconcile_catches_up_bucket_to_match_direct_run_and_is_idempotent(
        steps in proptest::collection::vec(step_strategy(), 1..=6),
    ) {
        let records = build_records(&steps);
        let layout = Layout::new(NAMESPACE, TENANT);
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for record in &records {
            publish(&mut bucket, &layout, record).unwrap();
        }

        // Reference direct fold without sealing.
        let mut direct = MemoryStore::new();
        run(&mut direct, NAMESPACE, TENANT, &records, 2, &dispatch()).unwrap();

        // Reconcile from an empty store with a high threshold so no seal triggers yet.
        let mut reconciled = MemoryStore::new();
        let high_cfg = ReconcileConfig {
            seal_threshold: records.len() + 10,
        };
        let first = reconcile(
            &mut reconciled,
            &mut bucket,
            NAMESPACE,
            TENANT,
            high_cfg,
            &dispatch(),
            SIGNER,
            &key(),
        )
        .unwrap();

        let expected_snaps = records
            .iter()
            .filter(|r| matches!(r, FoldRecord::Snapshot(_)))
            .count();
        let expected_tombs = records.len() - expected_snaps;
        prop_assert_eq!(first.snapshots_folded, expected_snaps);
        prop_assert_eq!(first.tombstones_folded, expected_tombs);
        prop_assert!(first.behind_cursor.is_empty());
        prop_assert!(first.sealed.is_none());
        prop_assert_eq!(first.audit, AuditOutcome::NoSealedManifest);
        prop_assert_eq!(reconciled.load(), direct.load());

        // Second reconcile pass must be a clean no-op.
        let second = reconcile(
            &mut reconciled,
            &mut bucket,
            NAMESPACE,
            TENANT,
            high_cfg,
            &dispatch(),
            SIGNER,
            &key(),
        )
        .unwrap();
        prop_assert_eq!(second.snapshots_folded, 0);
        prop_assert_eq!(second.tombstones_folded, 0);
        prop_assert_eq!(second.signals, 0);
        prop_assert!(second.behind_cursor.is_empty());
        prop_assert!(second.sealed.is_none());
        prop_assert_eq!(second.audit, AuditOutcome::NoSealedManifest);
    }

    #[test]
    fn reconcile_seals_at_threshold_matches_audit_and_detects_bucket_tampering(
        steps in proptest::collection::vec(step_strategy(), 1..=5),
    ) {
        let records = build_records(&steps);
        let layout = Layout::new(NAMESPACE, TENANT);
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for record in &records {
            publish(&mut bucket, &layout, record).unwrap();
        }

        let mut store = MemoryStore::new();
        let cfg = ReconcileConfig { seal_threshold: 1 };
        let report = reconcile(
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
        prop_assert!(report.sealed.is_some());
        prop_assert_eq!(report.audit, AuditOutcome::Match);
        let before_tamper = store.load();

        // Corrupt a manifest object in the bucket; audit must report Divergence
        // without mutating serving rows.
        let manifest_key = bucket
            .keys()
            .find(|k| k.starts_with(&layout.manifests_prefix()))
            .cloned();
        if let Some(mkey) = manifest_key {
            bucket.insert(mkey, b"corrupted-manifest-bytes".to_vec());
            let tampered = reconcile(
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
            prop_assert!(matches!(tampered.audit, AuditOutcome::Divergence { .. }), "expected Divergence for the tampered record");
            prop_assert_eq!(store.load(), before_tamper);
        }
    }

    #[test]
    fn behind_cursor_tombstone_is_reported_and_never_folded(
        slot in 0usize..10,
        stale in any::<bool>(),
    ) {
        let mut producer = Producer::new();
        let s0 = producer.snapshot(&[located(slot, 0, 1_700_000_000_000, true)]);
        let s1 = producer.snapshot(&[located((slot + 1) % 10, 1, 1_700_000_001_000, true)]);
        let layout = Layout::new(NAMESPACE, TENANT);
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        publish(&mut bucket, &layout, &s0).unwrap();
        publish(&mut bucket, &layout, &s1).unwrap();

        let mut store = MemoryStore::new();
        run(&mut store, NAMESPACE, TENANT, &[s0, s1], 2, &dispatch()).unwrap();
        let before = store.load();

        // Publish a late tombstone against basis_generation 0 after generation 1 has folded.
        let kind = if stale {
            TombstoneKind::Stale
        } else {
            TombstoneKind::Delete
        };
        let late = Producer::tombstone_at(0, 0, kind, &located(slot, 0, 1_700_000_000_000, false));
        publish(&mut bucket, &layout, &late).unwrap();

        let report = reconcile(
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
        prop_assert_eq!(report.tombstones_folded, 0);
        prop_assert_eq!(report.behind_cursor.len(), 1);
        prop_assert_eq!(store.load(), before);
    }

    #[test]
    fn missing_intermediate_snapshot_fails_closed_with_broken_chain(
        slot in 0usize..10,
    ) {
        let mut producer = Producer::new();
        let s0 = producer.snapshot(&[located(slot, 0, 1_700_000_000_000, true)]);
        let s1 = producer.snapshot(&[located((slot + 1) % 10, 1, 1_700_000_001_000, true)]);
        let s2 = producer.snapshot(&[located((slot + 2) % 10, 2, 1_700_000_002_000, true)]);
        let layout = Layout::new(NAMESPACE, TENANT);
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        // Omit s1 from the bucket so the parent walk from s2 cannot reach s0.
        publish(&mut bucket, &layout, &s0).unwrap();
        publish(&mut bucket, &layout, &s2).unwrap();
        let _ = s1;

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
        prop_assert_eq!(err, ReconcileError::BrokenChain { head_generation: 2 });
        prop_assert!(store.load().is_none());
    }
}
