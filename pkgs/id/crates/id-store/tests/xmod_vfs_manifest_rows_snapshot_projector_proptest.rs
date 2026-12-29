//! Cross-module property-based integration tests spanning `vfs_manifest`,
//! `vfs_rows`, `vfs_snapshot`, and `vfs_projector` in `id-store`.
//!
//! Covers end-to-end invariants across the four VFS projection/manifest/offline
//! modules:
//! 1. `EpochKey` text roundtrip, lexicographic ordering agreement, and `Layout`
//!    prefix/key determinism.
//! 2. Multi-step `vfs_projector::run` + `seal_scope` -> `vfs_manifest::Manifest::read`
//!    + `verify_chain` -> `vfs_snapshot::export_snapshot` + `verify_snapshot` +
//!    `read_snapshot` roundtrip and byte-identical re-export determinism.
//! 3. Chunking invariance (`chunk = 1` vs arbitrary `chunk = 1..=5`) across
//!    projected `VfsRow`s, `projection_digest`, signed manifest bytes, exported
//!    Parquet bytes, and zero `vfs_projector::audit` findings.
//! 4. `ReadScope` lookup agreement (`by_content`, `by_filename`, `by_host`,
//!    `by_path_prefix`) between live `ScopeState::rows()` and verified Parquet
//!    snapshot rows, plus `orphan_scan` classification invariants
//!    (`OrphanClass::AllDeleted` vs `OrphanClass::NoFresh` vs live `Fresh`).
//! 5. Adversarial tamper rejection in `verify_snapshot` (byte flip ->
//!    `DigestMismatch`, missing `offline` -> `OfflineMissing`, wrong object key
//!    -> `ObjectMismatch`).
//! 6. Adversarial chain rejection in `verify_chain` (reversed chain and
//!    dropped genesis).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod vfs_fixture;

use std::collections::{BTreeMap, BTreeSet};

use id_core::hash_profile::ProfileDispatch;
use proptest::prelude::*;
use serde_json::Value as Json;

use id_store::location_index::{AccessClass, LocationState, TombstoneKind};
use id_store::vfs_manifest::{EpochKey, Layout, Manifest, ManifestError, verify_chain};
use id_store::vfs_projector::{
    FoldRecord, MemoryStore, ScopeStore, audit, folded_records, publish, run, seal_scope,
};
use id_store::vfs_rows::{ReadScope, VfsRow, projection_digest};
use id_store::vfs_snapshot::{
    OrphanClass, SnapshotError, export_snapshot, orphan_scan, read_snapshot, verify_snapshot,
};

use vfs_fixture::{Located, NAMESPACE, Producer, SIGNER, TENANT, key, located};

fn dispatch() -> ProfileDispatch {
    ProfileDispatch::default()
}

#[derive(Debug, Clone)]
enum StepOp {
    Snapshot(Vec<(usize, usize, u64, bool)>),
    Tombstone {
        delete: bool,
        slot: usize,
        class: usize,
        observed_at: u64,
    },
}

fn arb_assertion() -> impl Strategy<Value = (usize, usize, u64, bool)> {
    (
        0usize..10,
        0usize..3,
        1_700_000_000u64..1_700_100_000u64,
        any::<bool>(),
    )
}

fn arb_stream(min_steps: usize, max_steps: usize) -> impl Strategy<Value = Vec<StepOp>> {
    (
        prop::collection::vec(arb_assertion(), 1..=5),
        prop::collection::vec(
            prop_oneof![
                prop::collection::vec(arb_assertion(), 1..=4).prop_map(StepOp::Snapshot),
                (
                    any::<bool>(),
                    0usize..10,
                    0usize..3,
                    1_700_000_000u64..1_700_100_000u64
                )
                    .prop_map(|(delete, slot, class, observed_at)| {
                        StepOp::Tombstone {
                            delete,
                            slot,
                            class,
                            observed_at,
                        }
                    }),
            ],
            min_steps..=max_steps,
        ),
    )
        .prop_map(|(genesis, rest)| {
            let mut ops = Vec::with_capacity(1 + rest.len());
            ops.push(StepOp::Snapshot(genesis));
            ops.extend(rest);
            ops
        })
}

fn materialize_stream(ops: &[StepOp]) -> Vec<FoldRecord> {
    let mut producer = Producer::new();
    let mut records = Vec::with_capacity(ops.len());
    for op in ops {
        match op {
            StepOp::Snapshot(items) => {
                let locs: Vec<Located> = items
                    .iter()
                    .map(|&(slot, class, obs, with_obj)| located(slot, class, obs, with_obj))
                    .collect();
                records.push(producer.snapshot(&locs));
            }
            StepOp::Tombstone {
                delete,
                slot,
                class,
                observed_at,
            } => {
                let target = located(*slot, *class, *observed_at, false);
                let kind = if *delete {
                    TombstoneKind::Delete
                } else {
                    TombstoneKind::Stale
                };
                records.push(producer.tombstone(kind, &target));
            }
        }
    }
    records
}

fn publish_and_run(
    bucket: &mut BTreeMap<String, Vec<u8>>,
    layout: &Layout,
    store: &mut MemoryStore,
    records: &[FoldRecord],
    chunk: usize,
) {
    for record in records {
        publish(bucket, layout, record).unwrap();
    }
    run(store, NAMESPACE, TENANT, records, chunk, &dispatch()).unwrap();
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `EpochKey` roundtrips through text, preserves total order across its
    /// serialized text form, and produces deterministic, prefix-scoped `Layout`
    /// keys for arbitrary namespace and tenant labels.
    #[test]
    fn epoch_key_and_layout_roundtrip_order_invariant(
        g1 in 0u64..100_000,
        g2 in 0u64..100_000,
        b1 in 0u64..100_000,
        s1 in 0u64..100_000,
        b2 in 0u64..100_000,
        s2 in 0u64..100_000,
        ns in "[a-z][a-z0-9_-]{0,12}",
        tenant in "[a-z][a-z0-9:_-]{0,16}",
    ) {
        let keys = [
            EpochKey::snapshot(g1),
            EpochKey::snapshot(g2),
            EpochKey::tombstone(b1, s1),
            EpochKey::tombstone(b2, s2),
        ];
        for k in keys {
            let text = k.to_text();
            prop_assert_eq!(EpochKey::parse(&text).unwrap(), k);
        }
        for a in keys {
            for b in keys {
                prop_assert_eq!(a.cmp(&b), a.to_text().cmp(&b.to_text()));
            }
        }

        let layout = Layout::new(&ns, &tenant);
        let m_prefix = layout.manifests_prefix();
        for k in keys {
            let mk = layout.manifest_key(k);
            let sk = layout.snapshot_object_key(k);
            prop_assert!(mk.starts_with(&m_prefix));
            prop_assert!(sk.ends_with(".parquet"));
            prop_assert_eq!(mk, layout.manifest_key(k));
            prop_assert_eq!(sk, layout.snapshot_object_key(k));
        }
    }

    /// Sealing after each step in a multi-step VFS stream yields a valid
    /// manifest chain whose every sealed generation exports a deterministic
    /// Parquet snapshot that roundtrips through `verify_snapshot` and
    /// `read_snapshot` with exact row and generation equality.
    #[test]
    fn projector_seal_chain_and_snapshot_export_verify_roundtrip(
        ops in arb_stream(1, 3),
    ) {
        let records = materialize_stream(&ops);
        let layout = Layout::new(NAMESPACE, TENANT);
        let mut bucket = BTreeMap::new();
        let mut store = MemoryStore::new();
        let mut manifests = Vec::new();

        for record in &records {
            publish_and_run(&mut bucket, &layout, &mut store, std::slice::from_ref(record), 1);
            let sealed = seal_scope(&mut store, &mut bucket, SIGNER, &key())
                .unwrap()
                .expect("unsealed record should seal");
            let manifest = Manifest::read(&sealed.bytes).unwrap();
            prop_assert_eq!(manifest.id.as_str(), sealed.manifest_id.as_str());

            let state = store.load().expect("committed state");
            let rows = state.rows();
            let export_a = export_snapshot(&layout, &manifest.body, &rows).unwrap();
            let export_b = export_snapshot(&layout, &manifest.body, &rows).unwrap();
            prop_assert_eq!(&export_a.bytes, &export_b.bytes);
            prop_assert_eq!(&export_a.digest, &export_b.digest);
            prop_assert_eq!(export_a.rows, rows.len());

            let mut linked_body = manifest.body.clone();
            linked_body.offline = Some(export_a.offline.clone());
            let verified_rows = verify_snapshot(&export_a.bytes, &linked_body).unwrap();
            prop_assert_eq!(verified_rows.len(), rows.len());
            prop_assert_eq!(&projection_digest(&verified_rows), &manifest.body.projection);

            let snap_rows = read_snapshot(&export_a.bytes).unwrap();
            let expected_gen = manifest.body.epoch.to_text();
            for sr in &snap_rows {
                prop_assert_eq!(sr.generation.as_str(), expected_gen.as_str());
            }

            manifests.push(manifest);
        }

        prop_assert!(verify_chain(&manifests).is_ok());
    }

    /// Running the same VFS record stream with `chunk = 1` vs an arbitrary
    /// chunk size `chunk = 1..=5` produces identical rows, identical projection
    /// digest, identical signed manifest bytes, byte-identical Parquet exports,
    /// and zero `audit` findings.
    #[test]
    fn projector_chunking_invariance_across_rows_manifest_and_snapshot(
        ops in arb_stream(1, 4),
        chunk in 1usize..=5,
    ) {
        let records = materialize_stream(&ops);
        let layout = Layout::new(NAMESPACE, TENANT);

        let mut bucket_a = BTreeMap::new();
        let mut store_a = MemoryStore::new();
        publish_and_run(&mut bucket_a, &layout, &mut store_a, &records, 1);
        let sealed_a = seal_scope(&mut store_a, &mut bucket_a, SIGNER, &key())
            .unwrap()
            .expect("sealed_a");

        let mut bucket_b = BTreeMap::new();
        let mut store_b = MemoryStore::new();
        publish_and_run(&mut bucket_b, &layout, &mut store_b, &records, chunk);
        let sealed_b = seal_scope(&mut store_b, &mut bucket_b, SIGNER, &key())
            .unwrap()
            .expect("sealed_b");

        let rows_a = store_a.load().unwrap().rows();
        let rows_b = store_b.load().unwrap().rows();
        prop_assert_eq!(&rows_a, &rows_b);
        prop_assert_eq!(projection_digest(&rows_a), projection_digest(&rows_b));
        prop_assert_eq!(&sealed_a.bytes, &sealed_b.bytes);
        prop_assert_eq!(&sealed_a.manifest_id, &sealed_b.manifest_id);

        let manifest_a = Manifest::read(&sealed_a.bytes).unwrap();
        let manifest_b = Manifest::read(&sealed_b.bytes).unwrap();
        let export_a = export_snapshot(&layout, &manifest_a.body, &rows_a).unwrap();
        let export_b = export_snapshot(&layout, &manifest_b.body, &rows_b).unwrap();
        prop_assert_eq!(&export_a.bytes, &export_b.bytes);
        prop_assert_eq!(&export_a.digest, &export_b.digest);

        let folded_a = folded_records(&bucket_a, std::slice::from_ref(&manifest_a), &dispatch());
        let folded_b = folded_records(&bucket_b, std::slice::from_ref(&manifest_b), &dispatch());
        prop_assert!(audit(&rows_a, &folded_a).is_empty());
        prop_assert!(audit(&rows_b, &folded_b).is_empty());
    }

    /// `ReadScope` queries over live `ScopeState::rows()` match verified
    /// snapshot rows identically, and `orphan_scan` classifies every content ID
    /// according to its live/deleted/stale/unverified state partition.
    #[test]
    fn read_scope_projection_and_snapshot_orphan_scan_agreement(
        ops in arb_stream(1, 4),
    ) {
        let records = materialize_stream(&ops);
        let layout = Layout::new(NAMESPACE, TENANT);
        let mut bucket = BTreeMap::new();
        let mut store = MemoryStore::new();
        publish_and_run(&mut bucket, &layout, &mut store, &records, 2);
        let sealed = seal_scope(&mut store, &mut bucket, SIGNER, &key())
            .unwrap()
            .expect("sealed");
        let manifest = Manifest::read(&sealed.bytes).unwrap();
        let live_rows = store.load().unwrap().rows();
        let export = export_snapshot(&layout, &manifest.body, &live_rows).unwrap();
        let mut linked_body = manifest.body.clone();
        linked_body.offline = Some(export.offline.clone());
        let verified_rows = verify_snapshot(&export.bytes, &linked_body).unwrap();

        let all_classes = [
            AccessClass::Public,
            AccessClass::Scope,
            AccessClass::StoredUnverified,
        ];
        let scope = ReadScope {
            namespace: NAMESPACE,
            tenant_scope: TENANT,
            visible: &all_classes,
        };

        let content_ids: BTreeSet<&str> =
            live_rows.iter().map(|r| r.content_id.as_str()).collect();
        for cid in &content_ids {
            prop_assert_eq!(
                scope.by_content(&live_rows, cid),
                scope.by_content(&verified_rows, cid)
            );
        }
        for host in ["atlas-01", "atlas-02", "atlas"] {
            prop_assert_eq!(
                scope.by_host(&live_rows, host),
                scope.by_host(&verified_rows, host)
            );
        }
        prop_assert_eq!(
            scope.by_filename(&live_rows, "geordi.png"),
            scope.by_filename(&verified_rows, "geordi.png")
        );
        prop_assert_eq!(
            scope.by_path_prefix(&live_rows, "/home/", 32),
            scope.by_path_prefix(&verified_rows, "/home/", 32)
        );

        let snap_rows = read_snapshot(&export.bytes).unwrap();
        let candidates = orphan_scan(&snap_rows, NAMESPACE, TENANT, &manifest.body.epoch);
        let mut by_content: BTreeMap<&str, Vec<&VfsRow>> = BTreeMap::new();
        for r in &verified_rows {
            by_content.entry(r.content_id.as_str()).or_default().push(r);
        }

        let mut expected_orphans: BTreeMap<&str, OrphanClass> = BTreeMap::new();
        for (cid, group) in &by_content {
            let has_fresh = group.iter().any(|r| r.state == LocationState::Fresh);
            if !has_fresh {
                let all_deleted = group.iter().all(|r| r.state == LocationState::Deleted);
                let class = if all_deleted {
                    OrphanClass::AllDeleted
                } else {
                    OrphanClass::NoFresh
                };
                expected_orphans.insert(*cid, class);
            }
        }

        prop_assert_eq!(candidates.len(), expected_orphans.len());
        for cand in &candidates {
            let expected_class = expected_orphans.get(cand.content_id.as_str()).copied();
            prop_assert_eq!(Some(cand.class), expected_class);
            prop_assert_eq!(cand.location_rows, by_content[cand.content_id.as_str()].len());
        }
    }

    /// `verify_snapshot` rejects missing `offline` linkage, any single-byte
    /// corruption of the Parquet payload, and mismatched `offline.object` keys.
    #[test]
    fn snapshot_verify_rejects_tampered_bytes_and_mismatched_manifest_linkage(
        ops in arb_stream(0, 2),
        flip_idx in 0usize..10_000,
    ) {
        let records = materialize_stream(&ops);
        let layout = Layout::new(NAMESPACE, TENANT);
        let mut bucket = BTreeMap::new();
        let mut store = MemoryStore::new();
        publish_and_run(&mut bucket, &layout, &mut store, &records, 1);
        let sealed = seal_scope(&mut store, &mut bucket, SIGNER, &key())
            .unwrap()
            .expect("sealed");
        let manifest = Manifest::read(&sealed.bytes).unwrap();
        let rows = store.load().unwrap().rows();
        let export = export_snapshot(&layout, &manifest.body, &rows).unwrap();

        // 1. Missing `offline` linkage must fail with OfflineMissing.
        let mut no_offline = manifest.body.clone();
        no_offline.offline = None;
        prop_assert!(matches!(
            verify_snapshot(&export.bytes, &no_offline),
            Err(SnapshotError::OfflineMissing)
        ));

        // 2. Flipping a single byte in the Parquet bytes must fail with DigestMismatch.
        let mut linked = manifest.body.clone();
        linked.offline = Some(export.offline.clone());
        let mut corrupted = export.bytes.clone();
        let idx = flip_idx % corrupted.len();
        corrupted[idx] ^= 0x01;
        prop_assert!(matches!(
            verify_snapshot(&corrupted, &linked),
            Err(SnapshotError::DigestMismatch { .. })
        ), "expected DigestMismatch");

        // 3. Mismatched `offline.object` must fail with ObjectMismatch.
        let mut bad_obj = export.offline.clone();
        if let Json::Object(ref mut map) = bad_obj {
            map.insert(
                "object".to_owned(),
                Json::from(layout.snapshot_object_key(EpochKey::snapshot(999_999))),
            );
        }
        let mut bad_manifest = manifest.body.clone();
        bad_manifest.offline = Some(bad_obj);
        prop_assert!(matches!(
            verify_snapshot(&export.bytes, &bad_manifest),
            Err(SnapshotError::ObjectMismatch { .. })
        ), "expected ObjectMismatch");
    }

    /// `verify_chain` rejects reversed multi-manifest chains and chains missing
    /// their genesis manifest.
    #[test]
    fn manifest_chain_rejects_reordered_or_truncated_genesis(
        ops in arb_stream(1, 2),
    ) {
        let records = materialize_stream(&ops);
        let layout = Layout::new(NAMESPACE, TENANT);
        let mut bucket = BTreeMap::new();
        let mut store = MemoryStore::new();
        let mut manifests = Vec::new();

        for record in &records {
            publish_and_run(&mut bucket, &layout, &mut store, std::slice::from_ref(record), 1);
            let sealed = seal_scope(&mut store, &mut bucket, SIGNER, &key())
                .unwrap()
                .expect("sealed");
            manifests.push(Manifest::read(&sealed.bytes).unwrap());
        }

        prop_assert!(manifests.len() >= 2);
        prop_assert!(verify_chain(&manifests).is_ok());

        let mut reversed = manifests.clone();
        reversed.reverse();
        prop_assert!(matches!(
            verify_chain(&reversed),
            Err(ManifestError::Chain { .. })
        ), "expected Chain error");

        prop_assert!(matches!(
            verify_chain(&manifests[1..]),
            Err(ManifestError::Chain { position: 0, .. })
        ), "expected Chain error at position 0");
    }
}
