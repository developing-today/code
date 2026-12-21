//! The VFS offline tier (#18490; design H4 #14180 §7).
//!
//! Oracles:
//! - **Golden.** The H1/H2 fixture walk sealed as M0 and M1: six
//!   rows at M0 (Drive `unverified`, the rest `fresh`), seven at M1
//!   (`laptop-incoming` and Drive `deleted` with tombstone refs,
//!   `tar-member` `stale`). Each snapshot's row count and content
//!   digest equal its manifest's `projection`; the orphan scan is
//!   empty at both. Delete tombstones on every remaining photo
//!   location give exactly one candidate — the photo content, six
//!   rows, class `all-deleted`; staling one instead gives the same
//!   row as `no-fresh`.
//! - **Equivalence.** For random row sets, the snapshot read back
//!   equals the projection rows row-for-row (plus `generation`), and
//!   re-export of the same rows is byte-identical.
//! - **Manifest linkage.** A tampered snapshot (hash mismatch) is
//!   rejected; a manifest without `offline` linkage is rejected; an
//!   export whose rows do not digest to the manifest's `projection`
//!   is refused.
//! - **Required columns.** A snapshot whose `observed_at` or
//!   `asserted_generation` holds a NULL (the column written as
//!   nullable, as a foreign or buggy writer could) is rejected naming
//!   the column, never read as a fabricated value (#20420); the same
//!   nullable rewrite without a NULL reads back unchanged.
//! - **No serving dependency.** No serving source (`vfs_rows`,
//!   `vfs_rebuild`, `vfs_projector`, `location_index`) names this
//!   module or Parquet: the serving/cold boundary is a dependency
//!   rule (H4 §7).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod vfs_fixture;

use std::collections::BTreeMap;
use std::sync::Arc;

use arrow_array::{Array, Int64Array, RecordBatch};
use arrow_schema::{Field, Schema};
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use parquet::arrow::arrow_writer::ArrowWriter;

use id_core::hash_profile::ProfileDispatch;
use proptest::prelude::*;

use id_store::location_index::{AccessClass, LocationState, TombstoneKind};
use id_store::vfs_manifest::{EpochKey, Layout, ManifestBody, ManifestCursor};
use id_store::vfs_projector::{FoldRecord, MemoryStore, publish, run, seal_scope};
use id_store::vfs_rebuild::{Rebuilt, rebuild};
use id_store::vfs_rows::{VfsRow, projection_digest};
use id_store::vfs_snapshot::{
    OrphanClass, SnapshotError, export_snapshot, orphan_scan, read_snapshot, verify_snapshot,
};

use vfs_fixture::{GENESIS, NAMESPACE, Producer, SIGNER, TENANT, key, vector, vectors};

fn dispatch() -> ProfileDispatch {
    ProfileDispatch::default()
}

/// A scope's bucket and store, harness-shaped like the H3 tests.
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

    fn run(&mut self, records: &[FoldRecord]) {
        for record in records {
            publish(&mut self.bucket, &self.layout, record).unwrap();
        }
        run(&mut self.store, NAMESPACE, TENANT, records, 1, &dispatch()).unwrap();
    }

    fn seal(&mut self) -> EpochKey {
        seal_scope(&mut self.store, &mut self.bucket, SIGNER, &key())
            .unwrap()
            .expect("a generation to seal")
            .epoch
    }

    fn rebuild(&self, at: EpochKey) -> Rebuilt {
        rebuild(&self.bucket, NAMESPACE, TENANT, Some(at), &dispatch()).unwrap()
    }
}

/// The H3 §7 records: S0, S1, S2, T0, T1, T2 (same walk as the
/// projector tests).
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

/// Seals M0 and M1 over the golden walk and returns the harness and
/// both epochs.
fn sealed_golden() -> (Harness, EpochKey, EpochKey) {
    let records = golden_records();
    let mut harness = Harness::new();
    harness.run(&records[..1]);
    let m0 = harness.seal();
    for record in &records[1..] {
        harness.run(std::slice::from_ref(record));
    }
    let m1 = harness.seal();
    (harness, m0, m1)
}

#[test]
fn golden_m0_snapshot_matches_manifest_and_scans_empty() {
    let (harness, m0, _) = sealed_golden();
    let rebuilt = harness.rebuild(m0);
    let manifest = &rebuilt.head().unwrap().body;
    assert_eq!(rebuilt.rows.len(), 6);
    let state_of = |name: &str| {
        let locator = vector(name).identity().1;
        rebuilt
            .rows
            .iter()
            .find(|row| row.locator == locator)
            .unwrap()
            .state
    };
    assert_eq!(state_of("drive-shared"), LocationState::Unverified);
    assert_eq!(state_of("laptop-photos"), LocationState::Fresh);

    let export = export_snapshot(&harness.layout, manifest, &rebuilt.rows).unwrap();
    assert_eq!(export.rows, 6);
    assert_eq!(
        export.object,
        format!(
            "vfs-snapshots/atlas/tenant%3Aatlas-home/{0}/vfs_locations-{0}.parquet",
            m0.to_text()
        )
    );
    // The read-back equals the projection row-for-row, and the
    // content digest is the manifest's projection digest.
    let read = read_snapshot(&export.bytes).unwrap();
    assert!(read.iter().all(|row| row.generation == m0.to_text()));
    let rows: Vec<VfsRow> = read.into_iter().map(|row| row.row).collect();
    assert_eq!(rows, rebuilt.rows);
    assert_eq!(projection_digest(&rows), manifest.projection);
    // Verification passes once the linkage is on the manifest.
    let mut linked = manifest.clone();
    linked.offline = Some(export.offline.clone());
    assert_eq!(
        verify_snapshot(&export.bytes, &linked).unwrap(),
        rebuilt.rows
    );
    // The orphan scan is empty at M0.
    let read = read_snapshot(&export.bytes).unwrap();
    assert_eq!(
        orphan_scan(&read, NAMESPACE, TENANT, &m0),
        Vec::new(),
        "no orphan candidates at M0"
    );
}

#[test]
fn golden_m1_snapshot_matches_manifest_and_scans_empty() {
    let (harness, _, m1) = sealed_golden();
    let rebuilt = harness.rebuild(m1);
    let manifest = &rebuilt.head().unwrap().body;
    assert_eq!(rebuilt.rows.len(), 7);
    let export = export_snapshot(&harness.layout, manifest, &rebuilt.rows).unwrap();
    assert_eq!(export.rows, 7);
    let mut linked = manifest.clone();
    linked.offline = Some(export.offline.clone());
    assert_eq!(
        verify_snapshot(&export.bytes, &linked).unwrap(),
        rebuilt.rows
    );
    let read = read_snapshot(&export.bytes).unwrap();
    assert_eq!(orphan_scan(&read, NAMESPACE, TENANT, &m1), Vec::new());
}

/// Folds delete tombstones on every remaining photo location after
/// M1 and seals M2; `stale_instead` stales `laptop-photos` instead of
/// deleting it.
fn sealed_extension(stale_instead: bool) -> (Harness, EpochKey) {
    let (mut harness, _, _) = sealed_golden();
    // Tombstones against the head generation (2), continuing the
    // golden walk's sequence (T2 was sequence 2).
    let targets = [
        "laptop-photos",
        "r2-upload",
        "laptop-incoming-moved",
        "tar-member",
    ];
    let mut records = Vec::new();
    for (index, name) in targets.iter().enumerate() {
        let kind = if stale_instead && *name == "laptop-photos" {
            TombstoneKind::Stale
        } else {
            TombstoneKind::Delete
        };
        records.push(Producer::tombstone_at(
            2,
            3 + u64::try_from(index).unwrap(),
            kind,
            &vector(name),
        ));
    }
    harness.run(&records);
    let epoch = harness.seal();
    (harness, epoch)
}

#[test]
fn golden_extension_all_deleted_yields_one_candidate() {
    let (harness, m2) = sealed_extension(false);
    let rebuilt = harness.rebuild(m2);
    let manifest = &rebuilt.head().unwrap().body;
    let export = export_snapshot(&harness.layout, manifest, &rebuilt.rows).unwrap();
    let read = read_snapshot(&export.bytes).unwrap();
    let candidates = orphan_scan(&read, NAMESPACE, TENANT, &m2);
    assert_eq!(candidates.len(), 1, "{candidates:?}");
    let candidate = &candidates[0];
    assert_eq!(
        candidate.content_id,
        vector("laptop-photos").content.to_string()
    );
    assert_eq!(candidate.tenant_scope, TENANT);
    assert_eq!(candidate.location_rows, 6);
    assert_eq!(candidate.class, OrphanClass::AllDeleted);
    assert_eq!(candidate.class.token(), "all-deleted");
}

#[test]
fn golden_extension_one_stale_yields_no_fresh_candidate() {
    let (harness, m2) = sealed_extension(true);
    let rebuilt = harness.rebuild(m2);
    let manifest = &rebuilt.head().unwrap().body;
    let export = export_snapshot(&harness.layout, manifest, &rebuilt.rows).unwrap();
    let read = read_snapshot(&export.bytes).unwrap();
    let candidates = orphan_scan(&read, NAMESPACE, TENANT, &m2);
    assert_eq!(candidates.len(), 1, "{candidates:?}");
    assert_eq!(candidates[0].location_rows, 6);
    assert_eq!(candidates[0].class, OrphanClass::NoFresh);
    assert_eq!(candidates[0].class.token(), "no-fresh");
}

#[test]
fn tampered_snapshot_is_rejected() {
    let (harness, m0, _) = sealed_golden();
    let rebuilt = harness.rebuild(m0);
    let manifest = &rebuilt.head().unwrap().body;
    let export = export_snapshot(&harness.layout, manifest, &rebuilt.rows).unwrap();
    let mut linked = manifest.clone();
    linked.offline = Some(export.offline.clone());

    let mut tampered = export.bytes.clone();
    let middle = tampered.len() / 2;
    tampered[middle] ^= 0xFF;
    assert!(matches!(
        verify_snapshot(&tampered, &linked),
        Err(SnapshotError::DigestMismatch { .. })
    ));
    // No linkage on the manifest: rejected before any read.
    assert!(matches!(
        verify_snapshot(&export.bytes, manifest),
        Err(SnapshotError::OfflineMissing)
    ));
}

#[test]
fn export_refuses_rows_that_do_not_match_the_manifest() {
    let (harness, m0, m1) = sealed_golden();
    let at_m0 = harness.rebuild(m0);
    let at_m1 = harness.rebuild(m1);
    let manifest = &at_m1.head().unwrap().body;
    assert!(matches!(
        export_snapshot(&harness.layout, manifest, &at_m0.rows),
        Err(SnapshotError::ProjectionMismatch { .. })
    ));
}

/// Rewrites an exported snapshot with `column` marked nullable, as a
/// foreign or buggy writer could, putting NULL in its first row when
/// `null_first` is set. Every other column and value is unchanged.
fn rewrite_nullable(bytes: &[u8], column: &str, null_first: bool) -> Vec<u8> {
    let mut batches: Vec<RecordBatch> =
        ParquetRecordBatchReaderBuilder::try_new(bytes::Bytes::copy_from_slice(bytes))
            .unwrap()
            .build()
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
    assert_eq!(batches.len(), 1);
    let batch = batches.remove(0);
    let schema = batch.schema();
    let index = schema.index_of(column).unwrap();
    let fields: Vec<Field> = schema
        .fields()
        .iter()
        .enumerate()
        .map(|(at, field)| {
            field
                .as_ref()
                .clone()
                .with_nullable(at == index || field.is_nullable())
        })
        .collect();
    let original = batch
        .column(index)
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap();
    let mut values: Vec<Option<i64>> = original.iter().collect();
    if null_first {
        values[0] = None;
    }
    let mut columns = batch.columns().to_vec();
    columns[index] = Arc::new(Int64Array::from(values));
    let rewritten = RecordBatch::try_new(Arc::new(Schema::new(fields)), columns).unwrap();
    let mut out = Vec::new();
    let mut writer = ArrowWriter::try_new(&mut out, rewritten.schema(), None).unwrap();
    writer.write(&rewritten).unwrap();
    writer.close().unwrap();
    out
}

#[test]
fn a_null_in_a_required_i64_column_is_rejected() {
    let rows = vec![
        synthetic_row("content-a", "locator-a", LocationState::Fresh),
        synthetic_row("content-b", "locator-b", LocationState::Stale),
    ];
    let layout = Layout::new(NAMESPACE, TENANT);
    let export = export_snapshot(&layout, &synthetic_manifest(&rows), &rows).unwrap();
    let accepted = read_snapshot(&export.bytes).unwrap();
    for column in ["observed_at", "asserted_generation"] {
        // The NULL is refused, naming the column.
        let with_null = rewrite_nullable(&export.bytes, column, true);
        match read_snapshot(&with_null) {
            Err(SnapshotError::Column { column: named, .. }) => assert_eq!(named, column),
            other => panic!("{column}: a NULL read as {other:?}"),
        }
        // The nullable column alone is not the defect: with every value
        // present, the rows read back exactly as written.
        let without_null = rewrite_nullable(&export.bytes, column, false);
        let read = read_snapshot(&without_null).unwrap();
        let back: Vec<&VfsRow> = read.iter().map(|row| &row.row).collect();
        let expected: Vec<&VfsRow> = accepted.iter().map(|row| &row.row).collect();
        assert_eq!(back, expected, "{column}");
    }
}

/// A synthetic row for the equivalence property.
fn synthetic_row(content: &str, locator: &str, state: LocationState) -> VfsRow {
    VfsRow {
        namespace: NAMESPACE.to_owned(),
        tenant_scope: TENANT.to_owned(),
        content_id: content.to_owned(),
        locator: locator.to_owned(),
        locator_type: "local".to_owned(),
        display_path: Some(format!("/home/user/{locator}")),
        filename: Some("geordi.png".to_owned()),
        host: "atlas-01".to_owned(),
        produced_by: None,
        archive_member: None,
        observed_at: 1_700_000_000_000,
        access_class: AccessClass::Public,
        state,
        occurrence_ref: None,
        source_version_ref: None,
        signer: SIGNER.to_owned(),
        metadata_artifact_id: None,
        sidecar_ref: "sha256:sidecar".to_owned(),
        asserted_generation: 0,
        tombstone_ref: None,
    }
}

fn synthetic_manifest(rows: &[VfsRow]) -> ManifestBody {
    ManifestBody {
        cursor: ManifestCursor {
            head_generation: 0,
            head_snapshot_id: "sha256:head".to_owned(),
            last_tombstone_basis: None,
            last_tombstone_sequence: None,
        },
        epoch: EpochKey::snapshot(0),
        namespace: NAMESPACE.to_owned(),
        tenant_scope: TENANT.to_owned(),
        offline: None,
        previous: None,
        projection: projection_digest(rows),
        records: Vec::new(),
    }
}

proptest! {
    /// Equivalence oracle: any row set exports, reads back
    /// row-for-row (sorted by primary key, plus `generation`), and
    /// re-exports byte-identically.
    #[test]
    fn snapshot_round_trips_any_row_set(
        states in prop::collection::vec(
            prop::sample::select(vec![
                LocationState::Fresh,
                LocationState::Stale,
                LocationState::Deleted,
                LocationState::Unverified,
            ]),
            0..12,
        ),
    ) {
        let rows: Vec<VfsRow> = states
            .iter()
            .enumerate()
            .map(|(index, state)| {
                synthetic_row(
                    &format!("content-{index}"),
                    &format!("locator-{index:02}"),
                    *state,
                )
            })
            .collect();
        let layout = Layout::new(NAMESPACE, TENANT);
        let manifest = synthetic_manifest(&rows);
        let export = export_snapshot(&layout, &manifest, &rows).unwrap();
        let again = export_snapshot(&layout, &manifest, &rows).unwrap();
        prop_assert_eq!(&export.bytes, &again.bytes, "re-export is byte-identical");
        let read = read_snapshot(&export.bytes).unwrap();
        let mut sorted = rows.clone();
        sorted.sort_by(|a, b| a.primary_key().cmp(&b.primary_key()));
        let back: Vec<VfsRow> = read.iter().map(|row| row.row.clone()).collect();
        prop_assert_eq!(back, sorted);
        prop_assert!(read
            .iter()
            .all(|row| row.generation == EpochKey::snapshot(0).to_text()));
        // The scan flags exactly the contents with no fresh row.
        let candidates = orphan_scan(&read, NAMESPACE, TENANT, &EpochKey::snapshot(0));
        let expected = states
            .iter()
            .filter(|state| **state != LocationState::Fresh)
            .count();
        prop_assert_eq!(candidates.len(), expected);
    }
}

#[test]
fn serving_sources_do_not_depend_on_the_offline_tier() {
    // H4 §7: no serving query path imports the snapshot reader. The
    // serving sources are read as text; the offline module's name
    // and Parquet must not appear in them.
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for serving in [
        "vfs_rows.rs",
        "vfs_rebuild.rs",
        "vfs_projector.rs",
        "location_index.rs",
    ] {
        let text = std::fs::read_to_string(src.join(serving)).unwrap();
        assert!(
            !text.contains("vfs_snapshot") && !text.to_lowercase().contains("parquet"),
            "{serving} must not depend on the offline tier"
        );
    }
}
