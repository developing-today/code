//! Rebuilding a scope's `vfs_locations` rows from the bucket alone
//! (#18488, third slice).
//!
//! Design of record: `doc/2026-11-25T01-16-52Z_design_atlas_vfs_h2_tables_manifest_14178/note.md`
//! (H2, #14178), §5. [`rebuild`] reads nothing but the objects
//! beside the bucket, through [`BucketObjects`]:
//!
//! 1. **Find the head.** The greatest epoch key under the scope's
//!    manifests prefix, or the epoch the caller pins.
//! 2. **Walk the chain.** Each manifest is read with
//!    [`Manifest::read`] (canonical bytes, signature, fold order),
//!    must sit at the key of its own epoch and scope, and names the
//!    manifest before it; the walk then checks the genesis-first run
//!    with [`verify_chain`].
//! 3. **Fetch records.** Every listed object must exist, decode, have
//!    the id the manifest names for its exact bytes, and sit at the
//!    fold position the manifest gives it.
//! 4. **Fold.** [`LocationIndex::rebuild`]; its cursor must equal the
//!    head manifest's.
//! 5. **Project.** The presentation of each location is taken from
//!    the snapshot that last asserted it (§2), then rows are projected
//!    with H1.
//! 6. **Check.** The row count and digest must equal the head
//!    manifest's `projection`.
//!
//! Step 7, the swap, belongs to the caller: [`Rebuilt::rows`] and
//! [`Rebuilt::cursor`] are what it writes in one transaction. Every
//! failure is a [`RebuildError`] and nothing is returned to write, so
//! the old rows stay.
//!
//! The manifest is authority only for which records fold and in which
//! order (§4.3). The records carry their own signatures, so a manifest
//! cannot forge a location; one that leaves a record out is caught by
//! the cursor or the projection digest.

use std::collections::BTreeMap;

use id_core::hash_profile::ProfileDispatch;

use crate::location_index::{LocationIndex, LocationIndexError, LocationTombstoneV1};
use crate::sidecar_snapshot::SidecarEnvelopeV1;
use crate::vfs_manifest::{
    EpochKey, Layout, Manifest, ManifestCursor, ManifestError, ManifestRecord, RecordKind,
    verify_chain,
};
use crate::vfs_rows::{
    BindingReport, PresentationTable, ProjectionSummary, VfsRow, project_rows, projection_digest,
};

/// The file name every manifest has under its epoch directory.
const MANIFEST_FILE: &str = "manifest.json";

/// Read access to the objects beside the bucket.
pub trait BucketObjects {
    /// Every key that starts with `prefix`, in any order.
    fn list(&self, prefix: &str) -> Vec<String>;

    /// The exact bytes stored at `key`, if any.
    fn get(&self, key: &str) -> Option<Vec<u8>>;
}

impl BucketObjects for BTreeMap<String, Vec<u8>> {
    fn list(&self, prefix: &str) -> Vec<String> {
        self.range(prefix.to_owned()..)
            .take_while(|(key, _)| key.starts_with(prefix))
            .map(|(key, _)| key.clone())
            .collect()
    }

    fn get(&self, key: &str) -> Option<Vec<u8>> {
        Self::get(self, key).cloned()
    }
}

/// A scope rebuilt from the bucket and checked against its head
/// manifest.
#[derive(Debug, Clone)]
pub struct Rebuilt {
    /// The manifests walked, genesis first; the last is the head.
    pub chain: Vec<Manifest>,
    /// The folded location index.
    pub index: LocationIndex,
    /// The presentation of every asserted location.
    pub presentations: PresentationTable,
    /// Every `vfs_metadata` entry that was ignored, by snapshot in
    /// fold order (§2). An ignored entry never changes a row.
    pub binding_reports: Vec<BindingReport>,
    /// The `vfs_locations` rows of the scope at the head's epoch.
    pub rows: Vec<VfsRow>,
    /// Their count and digest, equal to the head's `projection`.
    pub projection: ProjectionSummary,
    /// The scope cursor, equal to the head's `cursor`.
    pub cursor: ManifestCursor,
}

impl Rebuilt {
    /// The head manifest the rows were checked against.
    #[must_use]
    pub fn head(&self) -> Option<&Manifest> {
        self.chain.last()
    }
}

/// Why a rebuild stopped. Nothing is written after any of these.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RebuildError {
    /// The scope has no manifest, or none at the pinned epoch.
    NoManifest,
    /// A manifest the chain names is not in the bucket.
    MissingManifest {
        /// The epoch it should be sealed at.
        epoch: EpochKey,
    },
    /// A manifest's bytes were rejected.
    Manifest {
        /// The key it was read from.
        key: String,
        /// Why.
        error: ManifestError,
    },
    /// A manifest is stored under another scope's or epoch's key.
    MisplacedManifest {
        /// The key it was read from.
        key: String,
    },
    /// The walked manifests do not form one chain.
    Chain(ManifestError),
    /// A listed record object is not in the bucket.
    MissingRecord {
        /// The key the manifest gives.
        key: String,
    },
    /// A listed record object does not decode as its kind.
    UndecodableRecord {
        /// The key the manifest gives.
        key: String,
    },
    /// A record object's bytes do not have the id the manifest names.
    RecordIdMismatch {
        /// The key the manifest gives.
        key: String,
    },
    /// A record is not at the fold position the manifest gives it.
    RecordOrderMismatch {
        /// The key the manifest gives.
        key: String,
    },
    /// The records do not fold.
    Fold(LocationIndexError),
    /// The folded cursor is not the head manifest's.
    CursorMismatch,
    /// The projection is not the head manifest's.
    ProjectionMismatch {
        /// What the head manifest records.
        expected: ProjectionSummary,
        /// What the rebuild produced.
        actual: ProjectionSummary,
    },
}

impl std::fmt::Display for RebuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoManifest => f.write_str("no manifest for the scope"),
            Self::MissingManifest { epoch } => {
                write!(f, "manifest at {} is missing", epoch.to_text())
            }
            Self::Manifest { key, error } => write!(f, "{key}: {error}"),
            Self::MisplacedManifest { key } => {
                write!(f, "{key}: manifest is not for this scope and epoch")
            }
            Self::Chain(error) => write!(f, "{error}"),
            Self::MissingRecord { key } => write!(f, "record {key} is missing"),
            Self::UndecodableRecord { key } => write!(f, "record {key} does not decode"),
            Self::RecordIdMismatch { key } => {
                write!(f, "record {key} does not have the id the manifest names")
            }
            Self::RecordOrderMismatch { key } => {
                write!(f, "record {key} is not at the order the manifest gives")
            }
            Self::Fold(error) => write!(f, "fold failed: {error:?}"),
            Self::CursorMismatch => f.write_str("folded cursor differs from the head manifest"),
            Self::ProjectionMismatch { expected, actual } => write!(
                f,
                "projection {} rows {} differs from the head manifest's {} rows {}",
                actual.digest, actual.rows, expected.digest, expected.rows
            ),
        }
    }
}

impl std::error::Error for RebuildError {}

/// Rebuilds one scope from the bucket (§5).
///
/// With `at` set, the rebuild stops at the manifest sealed at that
/// epoch, which pins the answer to that generation; otherwise it uses
/// the greatest epoch in the bucket.
///
/// # Errors
///
/// [`RebuildError`] at the first step that fails.
pub fn rebuild(
    bucket: &impl BucketObjects,
    namespace: &str,
    tenant_scope: &str,
    at: Option<EpochKey>,
    dispatch: &ProfileDispatch,
) -> Result<Rebuilt, RebuildError> {
    let layout = Layout::new(namespace, tenant_scope);
    let chain = walk_chain(bucket, &layout, namespace, tenant_scope, at)?;
    let (snapshots, tombstones) = fetch_records(bucket, &chain)?;

    let index = LocationIndex::rebuild(namespace, tenant_scope, &snapshots, &tombstones, dispatch)
        .map_err(RebuildError::Fold)?;
    let head = chain.last().ok_or(RebuildError::NoManifest)?;
    let cursor =
        ManifestCursor::from_cursor(&index.cursor()).ok_or(RebuildError::CursorMismatch)?;
    if cursor != head.body.cursor {
        return Err(RebuildError::CursorMismatch);
    }

    let mut ordered: Vec<&SidecarEnvelopeV1> = snapshots.iter().collect();
    ordered.sort_by_key(|envelope| envelope.body.generation);
    let mut presentations = PresentationTable::new();
    let mut binding_reports = Vec::new();
    for envelope in ordered {
        binding_reports.extend(
            presentations
                .apply_snapshot(envelope)
                .map_err(RebuildError::Fold)?,
        );
    }
    let rows = project_rows(&index, &presentations);
    let projection = projection_digest(&rows);
    if projection != head.body.projection {
        return Err(RebuildError::ProjectionMismatch {
            expected: head.body.projection.clone(),
            actual: projection,
        });
    }

    Ok(Rebuilt {
        chain,
        index,
        presentations,
        binding_reports,
        rows,
        projection,
        cursor,
    })
}

/// The epochs of the scope's sealed manifests, from their keys.
/// Other objects under the prefix (H4's exports) are skipped.
fn manifest_epochs(bucket: &impl BucketObjects, layout: &Layout) -> Vec<EpochKey> {
    let prefix = layout.manifests_prefix();
    let mut epochs: Vec<EpochKey> = bucket
        .list(&prefix)
        .iter()
        .filter_map(|key| {
            let rest = key.strip_prefix(&prefix)?;
            let (epoch, file) = rest.split_once('/')?;
            if file != MANIFEST_FILE {
                return None;
            }
            EpochKey::parse(epoch).ok()
        })
        .collect();
    epochs.sort_unstable();
    epochs.dedup();
    epochs
}

/// Steps 1 and 2: the chain from genesis to the head.
fn walk_chain(
    bucket: &impl BucketObjects,
    layout: &Layout,
    namespace: &str,
    tenant_scope: &str,
    at: Option<EpochKey>,
) -> Result<Vec<Manifest>, RebuildError> {
    let epochs = manifest_epochs(bucket, layout);
    let head = match at {
        Some(epoch) if epochs.contains(&epoch) => epoch,
        Some(_) => return Err(RebuildError::NoManifest),
        None => *epochs.last().ok_or(RebuildError::NoManifest)?,
    };

    let mut walked = Vec::new();
    let mut next = Some(head);
    while let Some(epoch) = next {
        // Each step goes to a strictly earlier epoch (the first record
        // folds after `previous.epoch`), so the walk ends; the bound
        // only guards a chain naming epochs that were never listed.
        if walked.len() > epochs.len() {
            return Err(RebuildError::MissingManifest { epoch });
        }
        let key = layout.manifest_key(epoch);
        let bytes = bucket
            .get(&key)
            .ok_or(RebuildError::MissingManifest { epoch })?;
        let manifest = Manifest::read(&bytes).map_err(|error| RebuildError::Manifest {
            key: key.clone(),
            error,
        })?;
        if manifest.body.epoch != epoch
            || manifest.body.namespace != namespace
            || manifest.body.tenant_scope != tenant_scope
        {
            return Err(RebuildError::MisplacedManifest { key });
        }
        next = manifest
            .body
            .previous
            .as_ref()
            .map(|previous| previous.epoch);
        walked.push(manifest);
    }
    walked.reverse();
    verify_chain(&walked).map_err(RebuildError::Chain)?;
    Ok(walked)
}

/// Step 3: every listed record, checked against its entry.
fn fetch_records(
    bucket: &impl BucketObjects,
    chain: &[Manifest],
) -> Result<(Vec<SidecarEnvelopeV1>, Vec<LocationTombstoneV1>), RebuildError> {
    let mut snapshots = Vec::new();
    let mut tombstones = Vec::new();
    for record in chain.iter().flat_map(|manifest| &manifest.body.records) {
        let bytes = bucket
            .get(&record.key)
            .ok_or_else(|| RebuildError::MissingRecord {
                key: record.key.clone(),
            })?;
        match record.kind {
            RecordKind::Snapshot => {
                let envelope =
                    SidecarEnvelopeV1::decode(&bytes).map_err(|_error| undecodable(record))?;
                check_record(
                    record,
                    &bytes,
                    envelope.canonical_bytes().ok(),
                    envelope
                        .snapshot_id()
                        .ok()
                        .map(|id| id.content_id().to_string()),
                    EpochKey::snapshot(envelope.body.generation),
                )?;
                snapshots.push(envelope);
            }
            RecordKind::Tombstone => {
                let tombstone =
                    LocationTombstoneV1::decode(&bytes).map_err(|_error| undecodable(record))?;
                check_record(
                    record,
                    &bytes,
                    tombstone.canonical_bytes().ok(),
                    tombstone
                        .tombstone_id()
                        .ok()
                        .map(|id| id.content_id().to_string()),
                    EpochKey::tombstone(tombstone.body.basis_generation, tombstone.body.sequence),
                )?;
                tombstones.push(tombstone);
            }
        }
    }
    Ok((snapshots, tombstones))
}

fn undecodable(record: &ManifestRecord) -> RebuildError {
    RebuildError::UndecodableRecord {
        key: record.key.clone(),
    }
}

/// The exact bytes re-encode to themselves, hash to the id the
/// manifest names, and sit at the manifest's fold position.
fn check_record(
    record: &ManifestRecord,
    bytes: &[u8],
    canonical: Option<Vec<u8>>,
    id: Option<String>,
    order: EpochKey,
) -> Result<(), RebuildError> {
    let canonical = canonical.ok_or_else(|| undecodable(record))?;
    let id = id.ok_or_else(|| undecodable(record))?;
    if canonical != bytes || id != record.id {
        return Err(RebuildError::RecordIdMismatch {
            key: record.key.clone(),
        });
    }
    if order != record.order {
        return Err(RebuildError::RecordOrderMismatch {
            key: record.key.clone(),
        });
    }
    Ok(())
}
