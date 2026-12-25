//! The VFS offline tier: Parquet snapshot export and the orphan-scan
//! audit (H4, #14180; implementation #18490).
//!
//! Design of record:
//! `doc/2026-11-24_design_atlas_vfs_h4_offline_tier_14180.md`,
//! reconciled to H1–H3 in its §11. One snapshot per bucket
//! generation, written beside the generation's sidecar manifest,
//! carrying the whole [`crate::vfs_rows`] projection of the scope at
//! the manifest's epoch — the exact row set whose count and digest
//! the manifest's `projection` records (H2 §4.3), plus the
//! `generation` column (the manifest's epoch key).
//!
//! - **Export ([`export_snapshot`]).** Refuses a row set whose
//!   projection summary differs from the manifest's, so a snapshot
//!   can never silently diverge from the manifest it sits beside.
//!   Rows are written sorted by primary key with pinned writer
//!   properties (no `created_by`, uncompressed, plain encoding, no
//!   dictionary), so re-export of a closed generation is
//!   byte-identical. The returned linkage is the manifest's
//!   `offline` object (`{"object", "rows", "digest"}`, H4 §3): the
//!   object key, the row count, and `sha256:` of the snapshot's exact
//!   bytes. The writer exports first and a manifest is written only
//!   after the snapshot verifies — [`verify_snapshot`] is that
//!   verification.
//! - **Reader ([`read_snapshot`], [`verify_snapshot`]).** Reads a
//!   snapshot back to rows. Verification rejects a snapshot whose
//!   bytes do not hash to `offline.digest`, whose row count differs
//!   from `offline.rows` or `projection.rows`, whose content digest
//!   differs from `projection.digest`, or whose `generation` column
//!   is not uniformly the manifest's epoch.
//! - **Orphan scan ([`orphan_scan`]).** The H4 §4 audit query over
//!   snapshot rows: per content, the candidates with no `fresh`
//!   location in the generation, classed `all-deleted` when every
//!   location is `deleted` and `no-fresh` otherwise. Audit only — a
//!   candidate is a report for reconciliation against #9084's
//!   collector verdict, never a collection decision.
//!
//! Nothing serving-side imports this module: the serving/cold
//! boundary is a dependency rule (H4 §7), and
//! `tests/vfs_snapshot.rs` enforces it over the serving sources.

use std::collections::BTreeMap;
use std::sync::Arc;

use arrow_array::{Array, ArrayRef, Int64Array, RecordBatch, StringArray};
use arrow_schema::{DataType, Field, Schema};
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use parquet::arrow::arrow_writer::ArrowWriter;
use parquet::basic::{Compression, Encoding};
use parquet::file::properties::WriterProperties;
use serde_json::{Map, Value as Json};
use sha2::{Digest, Sha256};

use crate::location_index::{AccessClass, LocationState};
use crate::vfs_manifest::{EpochKey, Layout, ManifestBody};
use crate::vfs_rows::{ProjectionSummary, VfsRow, projection_digest};

/// The §3 columns in table order, plus `generation` last.
const COLUMNS: [&str; 21] = [
    "namespace",
    "tenant_scope",
    "content_id",
    "locator",
    "locator_type",
    "display_path",
    "filename",
    "host",
    "produced_by",
    "archive_member",
    "observed_at",
    "access_class",
    "state",
    "occurrence_ref",
    "source_version_ref",
    "signer",
    "metadata_artifact_id",
    "sidecar_ref",
    "asserted_generation",
    "tombstone_ref",
    "generation",
];

/// Why a snapshot export, read, or verification failed.
#[derive(Debug, thiserror::Error)]
pub enum SnapshotError {
    /// The row set's projection summary is not the manifest's.
    #[error("projection mismatch: rows give {actual:?}, manifest records {expected:?}")]
    ProjectionMismatch {
        /// The summary computed from the rows.
        actual: ProjectionSummary,
        /// The summary the manifest records.
        expected: ProjectionSummary,
    },
    /// The manifest carries no `offline` linkage object.
    #[error("manifest has no offline snapshot linkage")]
    OfflineMissing,
    /// The `offline` linkage is not `{"object", "rows", "digest"}`.
    #[error("offline linkage field {field} is missing or ill-typed")]
    OfflineField {
        /// The offending field.
        field: &'static str,
    },
    /// The snapshot bytes do not hash to `offline.digest`.
    #[error("snapshot digest mismatch: bytes hash to {actual}, linkage records {expected}")]
    DigestMismatch {
        /// `sha256:` of the actual bytes.
        actual: String,
        /// The recorded digest.
        expected: String,
    },
    /// A row count disagrees with the linkage or the projection.
    #[error("snapshot row count mismatch: {what} is {actual}, expected {expected}")]
    RowCountMismatch {
        /// Which count disagreed.
        what: &'static str,
        /// The count found.
        actual: usize,
        /// The count expected.
        expected: usize,
    },
    /// The snapshot's object name is not the linkage's `object`.
    #[error("snapshot object mismatch: export writes {actual}, linkage records {expected}")]
    ObjectMismatch {
        /// The object key the layout gives this generation.
        actual: String,
        /// The recorded object key.
        expected: String,
    },
    /// A `generation` cell is not the manifest's epoch key.
    #[error("generation mismatch: row carries {actual}, manifest epoch is {expected}")]
    GenerationMismatch {
        /// The generation found in the snapshot.
        actual: String,
        /// The manifest's epoch key text.
        expected: String,
    },
    /// A row's scope is not the manifest's scope.
    #[error("scope mismatch: row is {actual}, manifest scope is {expected}")]
    ScopeMismatch {
        /// The row's `namespace/tenant_scope`.
        actual: String,
        /// The manifest's `namespace/tenant_scope`.
        expected: String,
    },
    /// A cell cannot be represented or parsed in its column's type.
    #[error("snapshot column {column}: {problem}")]
    Column {
        /// The column name.
        column: &'static str,
        /// What is wrong with the cell.
        problem: String,
    },
    /// The Parquet writer or reader failed.
    #[error("parquet: {0}")]
    Parquet(#[from] parquet::errors::ParquetError),
    /// Building or reading an Arrow batch failed.
    #[error("arrow: {0}")]
    Arrow(#[from] arrow_schema::ArrowError),
}

/// One exported snapshot: the object to write beside the manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotExport {
    /// The object key (H4 §3 layout), relative to the bucket root.
    pub object: String,
    /// The Parquet object's exact bytes.
    pub bytes: Vec<u8>,
    /// The row count, equal to the manifest's `projection.rows`.
    pub rows: usize,
    /// `sha256:` of `bytes`.
    pub digest: String,
    /// The manifest `offline` linkage object for this snapshot.
    pub offline: Json,
}

/// `sha256:` + hex of `bytes`, the linkage digest form (H4 §3).
#[must_use]
pub fn snapshot_digest(bytes: &[u8]) -> String {
    format!("sha256:{}", hex::encode(Sha256::digest(bytes)))
}

fn snapshot_schema() -> Schema {
    let text = |name: &str, nullable: bool| Field::new(name, DataType::Utf8, nullable);
    Schema::new(vec![
        text("namespace", false),
        text("tenant_scope", false),
        text("content_id", false),
        text("locator", false),
        text("locator_type", false),
        text("display_path", true),
        text("filename", true),
        text("host", false),
        text("produced_by", true),
        text("archive_member", true),
        Field::new("observed_at", DataType::Int64, false),
        text("access_class", false),
        text("state", false),
        text("occurrence_ref", true),
        text("source_version_ref", true),
        text("signer", false),
        text("metadata_artifact_id", true),
        text("sidecar_ref", false),
        Field::new("asserted_generation", DataType::Int64, false),
        text("tombstone_ref", true),
        text("generation", false),
    ])
}

fn to_i64(column: &'static str, value: u64) -> Result<i64, SnapshotError> {
    i64::try_from(value).map_err(|_| SnapshotError::Column {
        column,
        problem: format!("value {value} does not fit in i64"),
    })
}

fn to_u64(column: &'static str, value: i64) -> Result<u64, SnapshotError> {
    u64::try_from(value).map_err(|_| SnapshotError::Column {
        column,
        problem: format!("value {value} does not fit in u64"),
    })
}

fn batch_for(rows: &[VfsRow], generation: &str) -> Result<RecordBatch, SnapshotError> {
    let text = |pick: &dyn Fn(&VfsRow) -> &str| -> ArrayRef {
        Arc::new(StringArray::from_iter_values(
            rows.iter().map(|row| pick(row)),
        ))
    };
    let opt_text = |pick: &dyn Fn(&VfsRow) -> &Option<String>| -> ArrayRef {
        Arc::new(StringArray::from_iter(
            rows.iter().map(|row| pick(row).as_deref()),
        ))
    };
    let observed_at: Vec<i64> = rows
        .iter()
        .map(|row| to_i64("observed_at", row.observed_at))
        .collect::<Result<_, _>>()?;
    let asserted_generation: Vec<i64> = rows
        .iter()
        .map(|row| to_i64("asserted_generation", row.asserted_generation))
        .collect::<Result<_, _>>()?;
    let columns: Vec<ArrayRef> = vec![
        text(&|row| &row.namespace),
        text(&|row| &row.tenant_scope),
        text(&|row| &row.content_id),
        text(&|row| &row.locator),
        text(&|row| &row.locator_type),
        opt_text(&|row| &row.display_path),
        opt_text(&|row| &row.filename),
        text(&|row| &row.host),
        opt_text(&|row| &row.produced_by),
        opt_text(&|row| &row.archive_member),
        Arc::new(Int64Array::from(observed_at)),
        text(&|row| row.access_class.token()),
        text(&|row| row.state.token()),
        opt_text(&|row| &row.occurrence_ref),
        opt_text(&|row| &row.source_version_ref),
        text(&|row| &row.signer),
        opt_text(&|row| &row.metadata_artifact_id),
        text(&|row| &row.sidecar_ref),
        Arc::new(Int64Array::from(asserted_generation)),
        opt_text(&|row| &row.tombstone_ref),
        Arc::new(StringArray::from_iter_values(
            rows.iter().map(|_| generation),
        )),
    ];
    Ok(RecordBatch::try_new(Arc::new(snapshot_schema()), columns)?)
}

/// Exports `rows` — the whole projection of the manifest's scope at
/// its epoch — as the generation's Parquet snapshot (H4 §3).
///
/// # Errors
///
/// [`SnapshotError::ProjectionMismatch`] when the rows' projection
/// summary is not the manifest's; [`SnapshotError::ScopeMismatch`]
/// when a row lies outside the manifest's scope; a
/// [`SnapshotError::Column`] or writer error when a row cannot be
/// encoded.
pub fn export_snapshot(
    layout: &Layout,
    manifest: &ManifestBody,
    rows: &[VfsRow],
) -> Result<SnapshotExport, SnapshotError> {
    let actual = projection_digest(rows);
    if actual != manifest.projection {
        return Err(SnapshotError::ProjectionMismatch {
            actual,
            expected: manifest.projection.clone(),
        });
    }
    for row in rows {
        if row.namespace != manifest.namespace || row.tenant_scope != manifest.tenant_scope {
            return Err(SnapshotError::ScopeMismatch {
                actual: format!("{}/{}", row.namespace, row.tenant_scope),
                expected: format!("{}/{}", manifest.namespace, manifest.tenant_scope),
            });
        }
    }
    let generation = manifest.epoch.to_text();
    let mut sorted: Vec<VfsRow> = rows.to_vec();
    sorted.sort_by(|a, b| a.primary_key().cmp(&b.primary_key()));
    let batch = batch_for(&sorted, &generation)?;
    // Pinned writer properties (H4 §3 idempotency): no created-by
    // stamp, uncompressed, plain encoding, no dictionary — the same
    // rows give the same bytes under the locked library version.
    let properties = WriterProperties::builder()
        .set_created_by(String::new())
        .set_compression(Compression::UNCOMPRESSED)
        .set_encoding(Encoding::PLAIN)
        .set_dictionary_enabled(false)
        .build();
    let mut bytes = Vec::new();
    let mut writer = ArrowWriter::try_new(&mut bytes, batch.schema(), Some(properties))?;
    writer.write(&batch)?;
    writer.close()?;
    let digest = snapshot_digest(&bytes);
    let object = layout.snapshot_object_key(manifest.epoch);
    let mut offline = Map::new();
    offline.insert("object".to_owned(), Json::from(object.clone()));
    offline.insert("rows".to_owned(), Json::from(sorted.len()));
    offline.insert("digest".to_owned(), Json::from(digest.clone()));
    Ok(SnapshotExport {
        object,
        bytes,
        rows: sorted.len(),
        digest,
        offline: Json::Object(offline),
    })
}

/// One row read back from a snapshot, with its `generation` column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotRow {
    /// The projection row.
    pub row: VfsRow,
    /// The epoch key of the generation the snapshot belongs to.
    pub generation: String,
}

fn column<'a>(
    batch: &'a RecordBatch,
    name: &'static str,
) -> Result<&'a StringArray, SnapshotError> {
    let index = COLUMNS
        .iter()
        .position(|column| *column == name)
        .ok_or_else(|| SnapshotError::Column {
            column: name,
            problem: "is not a snapshot column".to_owned(),
        })?;
    batch
        .columns()
        .get(index)
        .ok_or_else(|| SnapshotError::Column {
            column: name,
            problem: "missing from record batch".to_owned(),
        })?
        .as_any()
        .downcast_ref::<StringArray>()
        .ok_or_else(|| SnapshotError::Column {
            column: name,
            problem: "is not a UTF-8 column".to_owned(),
        })
}

fn int_column<'a>(
    batch: &'a RecordBatch,
    name: &'static str,
) -> Result<&'a Int64Array, SnapshotError> {
    let index = COLUMNS
        .iter()
        .position(|column| *column == name)
        .ok_or_else(|| SnapshotError::Column {
            column: name,
            problem: "is not a snapshot column".to_owned(),
        })?;
    batch
        .columns()
        .get(index)
        .ok_or_else(|| SnapshotError::Column {
            column: name,
            problem: "missing from record batch".to_owned(),
        })?
        .as_any()
        .downcast_ref::<Int64Array>()
        .ok_or_else(|| SnapshotError::Column {
            column: name,
            problem: "is not an i64 column".to_owned(),
        })
}

fn required(
    array: &StringArray,
    index: usize,
    name: &'static str,
) -> Result<String, SnapshotError> {
    if array.is_null(index) {
        return Err(SnapshotError::Column {
            column: name,
            problem: "is NULL in a non-nullable column".to_owned(),
        });
    }
    Ok(array.value(index).to_owned())
}

/// Reads a non-nullable `i64` column's value as `u64`. `value()` does
/// not consult the null bitmap, so a NULL slot would otherwise come
/// back as whatever the values buffer holds (#20420).
fn required_u64(
    array: &Int64Array,
    index: usize,
    name: &'static str,
) -> Result<u64, SnapshotError> {
    if array.is_null(index) {
        return Err(SnapshotError::Column {
            column: name,
            problem: "is NULL in a non-nullable column".to_owned(),
        });
    }
    to_u64(name, array.value(index))
}

fn optional(array: &StringArray, index: usize) -> Option<String> {
    if array.is_null(index) {
        None
    } else {
        Some(array.value(index).to_owned())
    }
}

/// Reads a snapshot's rows back, in file order (primary-key order,
/// as written).
///
/// # Errors
///
/// A [`SnapshotError::Parquet`] or [`SnapshotError::Column`] error
/// when the bytes are not a snapshot of the §3 schema. This is the
/// reader harness: it checks shape, not linkage — use
/// [`verify_snapshot`] before trusting a snapshot against a manifest.
pub fn read_snapshot(bytes: &[u8]) -> Result<Vec<SnapshotRow>, SnapshotError> {
    let builder = ParquetRecordBatchReaderBuilder::try_new(bytes::Bytes::copy_from_slice(bytes))?;
    let schema = builder.schema();
    let names: Vec<&str> = schema
        .fields()
        .iter()
        .map(|field| field.name().as_str())
        .collect();
    if names != COLUMNS {
        return Err(SnapshotError::Column {
            column: "generation",
            problem: format!("schema columns {names:?} are not the H4 §3 columns"),
        });
    }
    let reader = builder.build()?;
    let mut out = Vec::new();
    for batch in reader {
        let batch = batch?;
        let namespace = column(&batch, "namespace")?;
        let tenant_scope = column(&batch, "tenant_scope")?;
        let content_id = column(&batch, "content_id")?;
        let locator = column(&batch, "locator")?;
        let locator_type = column(&batch, "locator_type")?;
        let display_path = column(&batch, "display_path")?;
        let filename = column(&batch, "filename")?;
        let host = column(&batch, "host")?;
        let produced_by = column(&batch, "produced_by")?;
        let archive_member = column(&batch, "archive_member")?;
        let observed_at = int_column(&batch, "observed_at")?;
        let access_class = column(&batch, "access_class")?;
        let state = column(&batch, "state")?;
        let occurrence_ref = column(&batch, "occurrence_ref")?;
        let source_version_ref = column(&batch, "source_version_ref")?;
        let signer = column(&batch, "signer")?;
        let metadata_artifact_id = column(&batch, "metadata_artifact_id")?;
        let sidecar_ref = column(&batch, "sidecar_ref")?;
        let asserted_generation = int_column(&batch, "asserted_generation")?;
        let tombstone_ref = column(&batch, "tombstone_ref")?;
        let generation = column(&batch, "generation")?;
        for index in 0..batch.num_rows() {
            let access_token = required(access_class, index, "access_class")?;
            let state_token = required(state, index, "state")?;
            out.push(SnapshotRow {
                row: VfsRow {
                    namespace: required(namespace, index, "namespace")?,
                    tenant_scope: required(tenant_scope, index, "tenant_scope")?,
                    content_id: required(content_id, index, "content_id")?,
                    locator: required(locator, index, "locator")?,
                    locator_type: required(locator_type, index, "locator_type")?,
                    display_path: optional(display_path, index),
                    filename: optional(filename, index),
                    host: required(host, index, "host")?,
                    produced_by: optional(produced_by, index),
                    archive_member: optional(archive_member, index),
                    observed_at: required_u64(observed_at, index, "observed_at")?,
                    access_class: AccessClass::from_token(&access_token).map_err(|_| {
                        SnapshotError::Column {
                            column: "access_class",
                            problem: format!("unknown token {access_token:?}"),
                        }
                    })?,
                    state: LocationState::from_token(&state_token).map_err(|_| {
                        SnapshotError::Column {
                            column: "state",
                            problem: format!("unknown token {state_token:?}"),
                        }
                    })?,
                    occurrence_ref: optional(occurrence_ref, index),
                    source_version_ref: optional(source_version_ref, index),
                    signer: required(signer, index, "signer")?,
                    metadata_artifact_id: optional(metadata_artifact_id, index),
                    sidecar_ref: required(sidecar_ref, index, "sidecar_ref")?,
                    asserted_generation: required_u64(
                        asserted_generation,
                        index,
                        "asserted_generation",
                    )?,
                    tombstone_ref: optional(tombstone_ref, index),
                },
                generation: required(generation, index, "generation")?,
            });
        }
    }
    Ok(out)
}

/// Verifies a snapshot against its manifest (H4 §3 linkage): the
/// bytes must hash to `offline.digest`, the row count must equal
/// `offline.rows` and `projection.rows`, the content must digest to
/// `projection.digest`, and every row must carry the manifest's
/// epoch as its `generation` in the manifest's scope. Returns the
/// verified rows.
///
/// # Errors
///
/// The first failed check, as a [`SnapshotError`].
pub fn verify_snapshot(
    bytes: &[u8],
    manifest: &ManifestBody,
) -> Result<Vec<VfsRow>, SnapshotError> {
    let offline = manifest
        .offline
        .as_ref()
        .ok_or(SnapshotError::OfflineMissing)?;
    let object = offline
        .get("object")
        .and_then(Json::as_str)
        .ok_or(SnapshotError::OfflineField { field: "object" })?;
    let linked_rows = offline
        .get("rows")
        .and_then(Json::as_u64)
        .ok_or(SnapshotError::OfflineField { field: "rows" })?;
    let linked_digest = offline
        .get("digest")
        .and_then(Json::as_str)
        .ok_or(SnapshotError::OfflineField { field: "digest" })?;
    let digest = snapshot_digest(bytes);
    if digest != linked_digest {
        return Err(SnapshotError::DigestMismatch {
            actual: digest,
            expected: linked_digest.to_owned(),
        });
    }
    let snapshot_rows = read_snapshot(bytes)?;
    if u64::try_from(snapshot_rows.len()).ok() != Some(linked_rows) {
        return Err(SnapshotError::RowCountMismatch {
            what: "offline.rows",
            actual: snapshot_rows.len(),
            expected: usize::try_from(linked_rows).unwrap_or(usize::MAX),
        });
    }
    let expected_object = Layout::new(&manifest.namespace, &manifest.tenant_scope)
        .snapshot_object_key(manifest.epoch);
    if object != expected_object {
        return Err(SnapshotError::ObjectMismatch {
            actual: expected_object,
            expected: object.to_owned(),
        });
    }
    let generation = manifest.epoch.to_text();
    let mut rows = Vec::with_capacity(snapshot_rows.len());
    for snapshot_row in snapshot_rows {
        if snapshot_row.generation != generation {
            return Err(SnapshotError::GenerationMismatch {
                actual: snapshot_row.generation,
                expected: generation.clone(),
            });
        }
        if snapshot_row.row.namespace != manifest.namespace
            || snapshot_row.row.tenant_scope != manifest.tenant_scope
        {
            return Err(SnapshotError::ScopeMismatch {
                actual: format!(
                    "{}/{}",
                    snapshot_row.row.namespace, snapshot_row.row.tenant_scope
                ),
                expected: format!("{}/{}", manifest.namespace, manifest.tenant_scope),
            });
        }
        rows.push(snapshot_row.row);
    }
    let summary = projection_digest(&rows);
    if summary.rows != manifest.projection.rows {
        return Err(SnapshotError::RowCountMismatch {
            what: "projection.rows",
            actual: summary.rows,
            expected: manifest.projection.rows,
        });
    }
    if summary != manifest.projection {
        return Err(SnapshotError::ProjectionMismatch {
            actual: summary,
            expected: manifest.projection.clone(),
        });
    }
    Ok(rows)
}

/// The class of an orphan candidate (H4 §4, H3 §5.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OrphanClass {
    /// Every location of the content is `deleted`: expected to have
    /// zero references at the collector.
    AllDeleted,
    /// No location is `fresh`, but a `stale` or `unverified` location
    /// still holds a reference: expected to be live at the collector.
    NoFresh,
}

impl OrphanClass {
    /// The SQL query's class token.
    #[must_use]
    pub const fn token(self) -> &'static str {
        match self {
            Self::AllDeleted => "all-deleted",
            Self::NoFresh => "no-fresh",
        }
    }
}

/// One orphan-scan candidate row (H4 §4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrphanCandidate {
    /// The content with no fresh location.
    pub content_id: String,
    /// The scope the candidate was found in.
    pub tenant_scope: String,
    /// `MAX(observed_at)` over the content's locations.
    pub last_seen: u64,
    /// How many location rows the content has in the generation.
    pub location_rows: usize,
    /// The candidate's class.
    pub class: OrphanClass,
}

/// The orphan scan (H4 §4) over one generation's snapshot rows:
/// content in `namespace` / `tenant_scope` / `generation` with no
/// `fresh` location, sorted by content id. Audit only — see the
/// module docs.
#[must_use]
pub fn orphan_scan(
    rows: &[SnapshotRow],
    namespace: &str,
    tenant_scope: &str,
    generation: &EpochKey,
) -> Vec<OrphanCandidate> {
    let generation = generation.to_text();
    let mut by_content: BTreeMap<&str, Vec<&VfsRow>> = BTreeMap::new();
    for snapshot_row in rows {
        let row = &snapshot_row.row;
        if row.namespace == namespace
            && row.tenant_scope == tenant_scope
            && snapshot_row.generation == generation
        {
            by_content.entry(&row.content_id).or_default().push(row);
        }
    }
    let mut out = Vec::new();
    for (content_id, locations) in by_content {
        if locations
            .iter()
            .any(|row| row.state == LocationState::Fresh)
        {
            continue;
        }
        let class = if locations
            .iter()
            .all(|row| row.state == LocationState::Deleted)
        {
            OrphanClass::AllDeleted
        } else {
            OrphanClass::NoFresh
        };
        out.push(OrphanCandidate {
            content_id: content_id.to_owned(),
            tenant_scope: tenant_scope.to_owned(),
            last_seen: locations
                .iter()
                .map(|row| row.observed_at)
                .max()
                .unwrap_or(0),
            location_rows: locations.len(),
            class,
        });
    }
    out
}
