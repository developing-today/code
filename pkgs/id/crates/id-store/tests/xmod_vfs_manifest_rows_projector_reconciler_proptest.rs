//! Cross-module property-based integration tests spanning `vfs_manifest`,
//! `vfs_rows`, `vfs_projector`, and `vfs_reconciler`.
//!
//! Refs #4405

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod vfs_fixture;

use std::collections::BTreeMap;

use id_core::hash_profile::ProfileDispatch;
use id_store::location_index::{AccessClass, LocationState, TombstoneKind};
use id_store::vfs_manifest::{Layout, Manifest, PreviousManifest, verify_chain};
use id_store::vfs_projector::{
    FoldRecord, MemoryStore, ScopeStore, SignalKind, publish, run, seal_scope,
};
use id_store::vfs_reconciler::{AuditOutcome, ReconcileConfig, reconcile};
use id_store::vfs_rows::{ReadScope, in_prefix_range, projection_digest};
use proptest::prelude::*;

use vfs_fixture::{NAMESPACE, Producer, SIGNER, TENANT, key, located};

fn dispatch() -> ProfileDispatch {
    ProfileDispatch::default()
}

fn build_wave(
    producer: &mut Producer,
    specs: &[(usize, usize, bool)],
    tombstones: &[(usize, bool)],
    base_ts: u64,
) -> (Vec<FoldRecord>, usize, usize) {
    let mut records = Vec::new();
    let mut snap_count = 0usize;
    let mut tomb_count = 0usize;

    let items: Vec<_> = specs
        .iter()
        .enumerate()
        .map(|(idx, &(slot, class, with_obj))| {
            located(slot % 10, class % 3, base_ts + idx as u64, with_obj)
        })
        .collect();
    records.push(producer.snapshot(&items));
    snap_count += 1;

    for &(slot, is_delete) in tombstones {
        let target = located(slot % 10, 0, base_ts + 100, false);
        let kind = if is_delete {
            TombstoneKind::Delete
        } else {
            TombstoneKind::Stale
        };
        records.push(producer.tombstone(kind, &target));
        tomb_count += 1;
    }

    (records, snap_count, tomb_count)
}

fn publish_all(
    bucket: &mut BTreeMap<String, Vec<u8>>,
    layout: &Layout,
    records: &[FoldRecord],
) -> Result<(), String> {
    for record in records {
        publish(bucket, layout, record).map_err(|err| err.to_string())?;
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// Reconciling a published bucket stream folds all snapshots and tombstones,
    /// seals when unsealed records meet `seal_threshold`, produces a verifiable
    /// manifest whose projection digest matches serving rows, and is idempotent
    /// on a second pass.
    #[test]
    fn prop_reconcile_fold_seal_and_manifest_chain_verification(
        snap_waves in prop::collection::vec(
            prop::collection::vec((0usize..10, 0usize..3, any::<bool>()), 1..=5),
            1..=3,
        ),
        tomb_specs in prop::collection::vec((0usize..10, any::<bool>()), 0..=3),
        seal_threshold in 1usize..=8,
    ) {
        let mut producer = Producer::new();
        let mut all_records = Vec::new();
        let mut expected_snaps = 0usize;
        let mut expected_tombs = 0usize;

        for (wave_idx, specs) in snap_waves.iter().enumerate() {
            let wave_tombs = if wave_idx + 1 == snap_waves.len() {
                tomb_specs.as_slice()
            } else {
                &[]
            };
            let (recs, s_cnt, t_cnt) = build_wave(
                &mut producer,
                specs,
                wave_tombs,
                1_700_000_000 + (wave_idx as u64) * 1_000,
            );
            expected_snaps += s_cnt;
            expected_tombs += t_cnt;
            all_records.extend(recs);
        }

        let layout = Layout::new(NAMESPACE, TENANT);
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        publish_all(&mut bucket, &layout, &all_records)
            .map_err(TestCaseError::fail)?;

        let mut store = MemoryStore::new();
        let cfg = ReconcileConfig { seal_threshold };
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
        .map_err(|err| TestCaseError::fail(err.to_string()))?;

        prop_assert_eq!(report.snapshots_folded, expected_snaps);
        prop_assert_eq!(report.tombstones_folded, expected_tombs);
        prop_assert!(report.behind_cursor.is_empty());

        let state = store
            .load()
            .ok_or_else(|| TestCaseError::fail("expected state after reconcile"))?;
        let digest = projection_digest(&state.rows());

        if expected_snaps + expected_tombs >= seal_threshold {
            let epoch = report
                .sealed
                .ok_or_else(|| TestCaseError::fail("expected seal at or above threshold"))?;
            prop_assert_eq!(report.audit, AuditOutcome::Match);
            let m_key = layout.manifest_key(epoch);
            let bytes = bucket
                .get(&m_key)
                .ok_or_else(|| TestCaseError::fail("sealed manifest missing from bucket"))?;
            let manifest = Manifest::read(bytes)
                .map_err(|err| TestCaseError::fail(err.to_string()))?;
            verify_chain(std::slice::from_ref(&manifest))
                .map_err(|err| TestCaseError::fail(err.to_string()))?;
            prop_assert_eq!(manifest.body.projection, digest);
            prop_assert_eq!(manifest.body.epoch, epoch);
        } else {
            prop_assert_eq!(report.sealed, None);
            prop_assert_eq!(report.audit, AuditOutcome::NoSealedManifest);
        }

        // Second reconcile pass must be a no-op.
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
        .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(second.snapshots_folded, 0);
        prop_assert_eq!(second.tombstones_folded, 0);
        prop_assert_eq!(second.signals, 0);
        prop_assert!(second.behind_cursor.is_empty());
    }

    /// Chunked `vfs_projector::run` + `seal_scope` must converge to the exact same
    /// cursor, epoch, projection digest, and outbox signals as a cold
    /// `vfs_reconciler::reconcile` over the same published bucket stream.
    #[test]
    fn prop_projector_run_chunk_equivalence_with_reconciler_and_projection_digest(
        snap_specs_a in prop::collection::vec((0usize..10, 0usize..3, any::<bool>()), 1..=5),
        snap_specs_b in prop::collection::vec((0usize..10, 0usize..3, any::<bool>()), 1..=5),
        tomb_specs in prop::collection::vec((0usize..10, any::<bool>()), 0..=3),
        chunk_size in 1usize..=6,
    ) {
        let mut producer = Producer::new();
        let (wave_a, _, _) = build_wave(&mut producer, &snap_specs_a, &[], 1_710_000_000);
        let (wave_b, _, _) = build_wave(&mut producer, &snap_specs_b, &tomb_specs, 1_710_001_000);
        let mut records = wave_a;
        records.extend(wave_b);

        let layout = Layout::new(NAMESPACE, TENANT);

        // Path A: projector::run in chunks + seal_scope
        let mut bucket_a: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        publish_all(&mut bucket_a, &layout, &records)
            .map_err(TestCaseError::fail)?;
        let mut store_a = MemoryStore::new();
        run(
            &mut store_a,
            NAMESPACE,
            TENANT,
            &records,
            chunk_size,
            &dispatch(),
        )
        .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let sealed_a = seal_scope(&mut store_a, &mut bucket_a, SIGNER, &key())
            .map_err(|err| TestCaseError::fail(err.to_string()))?
            .ok_or_else(|| TestCaseError::fail("expected seal on path A"))?;

        // Path B: cold reconciler from bucket only
        let mut bucket_b: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        publish_all(&mut bucket_b, &layout, &records)
            .map_err(TestCaseError::fail)?;
        let mut store_b = MemoryStore::new();
        let report_b = reconcile(
            &mut store_b,
            &mut bucket_b,
            NAMESPACE,
            TENANT,
            ReconcileConfig { seal_threshold: 1 },
            &dispatch(),
            SIGNER,
            &key(),
        )
        .map_err(|err| TestCaseError::fail(err.to_string()))?;

        let state_a = store_a
            .load()
            .ok_or_else(|| TestCaseError::fail("missing state_a"))?;
        let state_b = store_b
            .load()
            .ok_or_else(|| TestCaseError::fail("missing state_b"))?;

        prop_assert_eq!(state_a.cursor(), state_b.cursor());
        prop_assert_eq!(state_a.epoch(), state_b.epoch());
        prop_assert_eq!(Some(sealed_a.epoch), report_b.sealed);
        prop_assert_eq!(
            projection_digest(&state_a.rows()),
            projection_digest(&state_b.rows())
        );

        let sigs_a: Vec<(SignalKind, String)> = state_a
            .outbox()
            .iter()
            .map(|s| (s.kind, s.locator.clone()))
            .collect();
        let sigs_b: Vec<(SignalKind, String)> = state_b
            .outbox()
            .iter()
            .map(|s| (s.kind, s.locator.clone()))
            .collect();
        prop_assert_eq!(sigs_a, sigs_b);
        prop_assert_eq!(report_b.audit, AuditOutcome::Match);
    }

    /// `ReadScope` enforces namespace/tenant isolation, access-class visibility,
    /// deleted-row exclusion, and half-open prefix-range equivalence with `starts_with`.
    #[test]
    fn prop_read_scope_filters_access_class_deleted_rows_and_prefix_range(
        specs in prop::collection::vec((0usize..10, 0usize..3, any::<bool>()), 2..=6),
        delete_slot in 0usize..10,
        vis_mask in 1u8..=7u8,
        limit in 0usize..=10,
        probe_path in "[a-zA-Z0-9/._-]{0,24}",
        probe_prefix in "[a-zA-Z0-9/._-]{0,16}",
    ) {
        prop_assert_eq!(
            in_prefix_range(&probe_path, &probe_prefix),
            probe_path.starts_with(&probe_prefix)
        );

        let mut producer = Producer::new();
        let (records, _, _) = build_wave(
            &mut producer,
            &specs,
            &[(delete_slot, true)],
            1_720_000_000,
        );

        let layout = Layout::new(NAMESPACE, TENANT);
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        publish_all(&mut bucket, &layout, &records)
            .map_err(TestCaseError::fail)?;
        let mut store = MemoryStore::new();
        reconcile(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            ReconcileConfig { seal_threshold: 1 },
            &dispatch(),
            SIGNER,
            &key(),
        )
        .map_err(|err| TestCaseError::fail(err.to_string()))?;

        let state = store
            .load()
            .ok_or_else(|| TestCaseError::fail("expected state"))?;
        let rows = state.rows();

        let mut visible = Vec::new();
        if (vis_mask & 1) != 0 {
            visible.push(AccessClass::Public);
        }
        if (vis_mask & 2) != 0 {
            visible.push(AccessClass::Scope);
        }
        if (vis_mask & 4) != 0 {
            visible.push(AccessClass::StoredUnverified);
        }

        let scope = ReadScope {
            namespace: NAMESPACE,
            tenant_scope: TENANT,
            visible: &visible,
        };
        let wrong_ns = ReadScope {
            namespace: "other-namespace",
            tenant_scope: TENANT,
            visible: &visible,
        };

        let prefixed = scope.by_path_prefix(&rows, "", limit);
        prop_assert!(prefixed.len() <= limit);
        for row in &prefixed {
            prop_assert_ne!(row.state, LocationState::Deleted);
            prop_assert!(visible.contains(&row.access_class));
            prop_assert_eq!(row.namespace.as_str(), NAMESPACE);
            prop_assert_eq!(row.tenant_scope.as_str(), TENANT);
        }

        prop_assert!(wrong_ns.by_path_prefix(&rows, "", 100).is_empty());

        for row in &rows {
            prop_assert!(wrong_ns.by_content(&rows, &row.content_id).is_empty());
            prop_assert!(wrong_ns.by_host(&rows, &row.host).is_empty());
            let by_content = scope.by_content(&rows, &row.content_id);
            for found in by_content {
                prop_assert_ne!(found.state, LocationState::Deleted);
                prop_assert!(visible.contains(&found.access_class));
            }
            if let Some(filename) = row.filename.as_deref() {
                for found in scope.by_filename(&rows, filename) {
                    prop_assert_ne!(found.state, LocationState::Deleted);
                    prop_assert!(visible.contains(&found.access_class));
                }
            }
        }
    }

    /// Multi-wave sealing constructs a valid linked `Manifest` chain verified by
    /// `verify_chain`, and `ScopeState::acknowledge` removes exactly the delivered
    /// prefix of outbox signals.
    #[test]
    fn prop_multi_generation_seal_chain_and_outbox_acknowledgement(
        waves in prop::collection::vec(
            prop::collection::vec((0usize..10, 0usize..3, any::<bool>()), 1..=4),
            2..=4,
        ),
        ack_fraction in 0usize..=10,
    ) {
        let layout = Layout::new(NAMESPACE, TENANT);
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let mut store = MemoryStore::new();
        let mut producer = Producer::new();
        let mut manifests = Vec::new();

        for (idx, specs) in waves.iter().enumerate() {
            let (records, _, _) =
                build_wave(&mut producer, specs, &[], 1_730_000_000 + (idx as u64) * 1_000);
            publish_all(&mut bucket, &layout, &records)
                .map_err(TestCaseError::fail)?;
            let report = reconcile(
                &mut store,
                &mut bucket,
                NAMESPACE,
                TENANT,
                ReconcileConfig { seal_threshold: 1 },
                &dispatch(),
                SIGNER,
                &key(),
            )
            .map_err(|err| TestCaseError::fail(err.to_string()))?;

            let epoch = report
                .sealed
                .ok_or_else(|| TestCaseError::fail("expected sealed epoch per wave"))?;
            prop_assert_eq!(report.audit, AuditOutcome::Match);
            let bytes = bucket
                .get(&layout.manifest_key(epoch))
                .ok_or_else(|| TestCaseError::fail("manifest missing"))?;
            let manifest = Manifest::read(bytes)
                .map_err(|err| TestCaseError::fail(err.to_string()))?;
            if let Some(prev) = manifests.last() as Option<&Manifest> {
                prop_assert_eq!(
                    manifest.body.previous.as_ref(),
                    Some(&PreviousManifest {
                        epoch: prev.body.epoch,
                        manifest_id: prev.id.clone(),
                    })
                );
            } else {
                prop_assert!(manifest.body.previous.is_none());
            }
            manifests.push(manifest);
        }

        verify_chain(&manifests).map_err(|err| TestCaseError::fail(err.to_string()))?;

        let mut state = store
            .load()
            .ok_or_else(|| TestCaseError::fail("expected state"))?;
        let total = state.outbox().len();
        let ack_count = if total == 0 {
            0
        } else {
            ack_fraction % (total + 1)
        };
        let delivered = state.outbox()[..ack_count].to_vec();
        state.acknowledge(&delivered);
        prop_assert_eq!(state.outbox().len(), total - ack_count);

        let remaining = state.outbox().to_vec();
        state.acknowledge(&remaining);
        prop_assert!(state.outbox().is_empty());
    }

    /// A tombstone published behind the current cursor is reported in
    /// `ReconcileReport::behind_cursor` without folding, and tampering with a
    /// sealed snapshot object in the bucket triggers `AuditOutcome::Divergence`.
    #[test]
    fn prop_reconciler_behind_cursor_tombstone_and_bucket_tamper_divergence(
        wave_a in prop::collection::vec((0usize..10, 0usize..3, any::<bool>()), 1..=4),
        wave_b in prop::collection::vec((0usize..10, 0usize..3, any::<bool>()), 1..=4),
        late_slot in 0usize..10,
        late_seq in 0u64..100,
    ) {
        let layout = Layout::new(NAMESPACE, TENANT);
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let mut store = MemoryStore::new();
        let mut producer = Producer::new();

        let (rec_a, _, _) = build_wave(&mut producer, &wave_a, &[], 1_740_000_000);
        let (rec_b, _, _) = build_wave(&mut producer, &wave_b, &[], 1_740_001_000);
        publish_all(&mut bucket, &layout, &rec_a).map_err(TestCaseError::fail)?;
        publish_all(&mut bucket, &layout, &rec_b).map_err(TestCaseError::fail)?;

        let first = reconcile(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            ReconcileConfig { seal_threshold: 1 },
            &dispatch(),
            SIGNER,
            &key(),
        )
        .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(first.audit, AuditOutcome::Match);
        let rows_before = store
            .load()
            .ok_or_else(|| TestCaseError::fail("expected state"))?
            .rows();

        // Publish a tombstone with basis_generation = 0 (behind current generation 1).
        let late_target = located(late_slot % 10, 0, 1_740_002_000, false);
        let late_tomb =
            Producer::tombstone_at(0, late_seq, TombstoneKind::Delete, &late_target);
        let late_id = late_tomb
            .id()
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        publish(&mut bucket, &layout, &late_tomb)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;

        let behind = reconcile(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            ReconcileConfig { seal_threshold: 1 },
            &dispatch(),
            SIGNER,
            &key(),
        )
        .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(behind.tombstones_folded, 0);
        prop_assert!(behind.behind_cursor.iter().any(|item| item.id == late_id));
        let rows_after = store
            .load()
            .ok_or_else(|| TestCaseError::fail("expected state"))?
            .rows();
        prop_assert_eq!(projection_digest(&rows_before), projection_digest(&rows_after));

        // Tamper with a sealed snapshot object in the bucket and confirm Divergence.
        let snap_prefix = layout.snapshots_prefix();
        let snap_key = bucket
            .keys()
            .find(|k| k.starts_with(&snap_prefix))
            .cloned()
            .ok_or_else(|| TestCaseError::fail("expected snapshot object in bucket"))?;
        bucket.insert(snap_key, b"tampered-snapshot-payload".to_vec());

        let tampered = reconcile(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            ReconcileConfig { seal_threshold: 1 },
            &dispatch(),
            SIGNER,
            &key(),
        )
        .map_err(|err| TestCaseError::fail(err.to_string()))?;
        { let __pa = matches!(tampered.audit, AuditOutcome::Divergence { .. }); prop_assert!(__pa); };
    }
}
