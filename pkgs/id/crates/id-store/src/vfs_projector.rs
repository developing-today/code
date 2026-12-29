//! The VFS harvester seam: one projector per scope folds signed
//! records into the `vfs_*` projection (#18489, first slice).
//!
//! Design of record: `doc/2026-11-25T01-18-12Z_design_atlas_vfs_h3_harvester_seam_14179/note.md`
//! (H3, #14179). This slice is the storage-independent core; the SQL
//! tables of H3 §3.1 hold exactly a [`ScopeState`].
//!
//! - **Fold (§3).** [`ScopeState::fold`] is the one function both the
//!   immediate and the batch path use. A record already folded is
//!   recognized by its id at its fold position and skipped; an unfolded
//!   record at or before the cursor is rejected for its producer to
//!   re-issue ([`ProjectError::BehindCursor`]). [`ScopeState::project`]
//!   folds a batch in order and stops at the first rejection, keeping
//!   what folded before it.
//! - **Single writer (§1).** Every transaction is
//!   [`ScopeStore::commit`], a compare-and-swap on the scope cursor.
//!   [`run`] folds a stream in chunks, one transaction each, and on a
//!   lost swap reloads the winner's state and folds the chunk again, so
//!   records the winner folded are skipped and no transition is
//!   signalled twice.
//! - **Signals (§5.3).** A fold that moves a location from no row (or
//!   `deleted`) to `fresh` or `unverified` queues an `assert`; one that
//!   moves a row from `fresh`, `unverified` or `stale` to `deleted`
//!   queues a `release`. They wait in the outbox of the same state until
//!   a relay acknowledges them ([`ScopeState::acknowledge`]).
//! - **Seal (§4.1).** [`seal_scope`] signs a manifest over the unsealed
//!   records, uploads it to its epoch key before the database marks it
//!   sealed, and swaps the cursor at the same value. A retried upload
//!   writes the same bytes (Ed25519 is deterministic); different bytes
//!   already at that key are a divergence.
//! - **Diffs (IDEA-0540, #22863).** [`ScopeState::fold_with_diff`] folds
//!   like [`ScopeState::fold`] and also returns the row-level
//!   [`RowChange`]s of the locations the record touched, so a
//!   [`MaterializedRows`] view (or a live subscription) stays equal to
//!   [`ScopeState::rows`] by applying diffs, never by re-projecting the
//!   whole scope.
//! - **Traceability (§5.2).** [`audit`] checks every row against the
//!   records a sealed chain folded: a live row is backed by the latest
//!   snapshot asserting it and no later tombstone; a stale or deleted
//!   row by the last tombstone naming it, of its kind. A deleted row
//!   whose last tombstone is `stale` passes only when a `delete` folded
//!   between its assertion and that tombstone, because a stale
//!   tombstone never resurrects a deleted location but is still the
//!   record that last touched it.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::ContentId;
use id_core::location_ref::TypedLocator;
use id_core::vfs_location;
use serde_json::{Map, Value as Json};

use crate::location_index::{
    LocationIndex, LocationIndexError, LocationState, LocationTombstoneV1, ScopeCursor,
    TombstoneKind, decode_assertions,
};
use crate::sidecar_snapshot::SidecarEnvelopeV1;
use crate::vfs_manifest::{
    EpochKey, Layout, Manifest, ManifestBody, ManifestCursor, ManifestError, ManifestRecord,
    PreviousManifest,
};
use crate::vfs_rebuild::BucketObjects;
use crate::vfs_rows::{PresentationTable, VfsRow, project_row, project_rows, projection_digest};

/// The format of a reference signal (H3 §5.3).
pub const REFERENCE_FORMAT: &str = "atlas.vfs-reference/v1";

/// The most records one batch transaction folds (H3 §3).
pub const MAX_CHUNK: usize = 1_000;

/// How many lost compare-and-swaps [`run`] retries one chunk before it
/// reports [`RunError::Contended`].
pub const MAX_RETRIES: usize = 8;

/// One signed record in fold order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FoldRecord {
    /// A sidecar snapshot.
    Snapshot(SidecarEnvelopeV1),
    /// A location tombstone.
    Tombstone(LocationTombstoneV1),
}

impl FoldRecord {
    /// The record's fold position.
    #[must_use]
    pub const fn order(&self) -> EpochKey {
        match self {
            Self::Snapshot(envelope) => EpochKey::snapshot(envelope.body.generation),
            Self::Tombstone(tombstone) => {
                EpochKey::tombstone(tombstone.body.basis_generation, tombstone.body.sequence)
            }
        }
    }

    /// The record's envelope id, in its text form.
    ///
    /// # Errors
    ///
    /// [`LocationIndexError`] when the id cannot be computed.
    pub fn id(&self) -> Result<String, LocationIndexError> {
        Ok(match self {
            Self::Snapshot(envelope) => envelope.snapshot_id()?.content_id().to_string(),
            Self::Tombstone(tombstone) => tombstone.tombstone_id()?.content_id().to_string(),
        })
    }

    /// The record's manifest entry under `layout`.
    ///
    /// # Errors
    ///
    /// [`ManifestError::Record`] when the id cannot be computed.
    pub fn manifest_record(&self, layout: &Layout) -> Result<ManifestRecord, ManifestError> {
        match self {
            Self::Snapshot(envelope) => ManifestRecord::for_snapshot(layout, envelope),
            Self::Tombstone(tombstone) => ManifestRecord::for_tombstone(layout, tombstone),
        }
    }

    /// The record's canonical bytes, as stored in the bucket.
    ///
    /// # Errors
    ///
    /// [`LocationIndexError`] when the record cannot be encoded.
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, LocationIndexError> {
        match self {
            Self::Snapshot(envelope) => Ok(envelope.canonical_bytes()?),
            Self::Tombstone(tombstone) => tombstone.canonical_bytes(),
        }
    }

    /// Decodes stored record bytes of the given kind.
    #[must_use]
    pub fn decode(bytes: &[u8], snapshot: bool) -> Option<Self> {
        if snapshot {
            SidecarEnvelopeV1::decode(bytes).ok().map(Self::Snapshot)
        } else {
            LocationTombstoneV1::decode(bytes).ok().map(Self::Tombstone)
        }
    }

    /// The locations this record names: every assertion of a
    /// snapshot, once each, or a tombstone's target.
    fn identities(&self) -> Result<Vec<(ContentId, TypedLocator)>, LocationIndexError> {
        match self {
            Self::Snapshot(envelope) => {
                let mut seen = BTreeSet::new();
                Ok(decode_assertions(&envelope.view()?)?
                    .into_iter()
                    .filter(|assertion| {
                        seen.insert(identity(&assertion.content_id, &assertion.locator))
                    })
                    .map(|assertion| (assertion.content_id, assertion.locator))
                    .collect())
            }
            Self::Tombstone(tombstone) => Ok(vec![(
                tombstone.body.content_id,
                tombstone.body.locator.clone(),
            )]),
        }
    }
}

/// A location's identity as the rows carry it: content id and tagged
/// locator text.
fn identity(content_id: &ContentId, locator: &TypedLocator) -> (String, String) {
    (content_id.to_string(), locator.to_tagged_string())
}

/// Stores `record` at its object key and returns its manifest entry.
/// This is the producer's first publish step (H3 §2).
///
/// # Errors
///
/// [`ProjectError`] when the record's id or bytes cannot be computed.
pub fn publish(
    bucket: &mut impl BucketPut,
    layout: &Layout,
    record: &FoldRecord,
) -> Result<ManifestRecord, ProjectError> {
    let entry = record
        .manifest_record(layout)
        .map_err(ProjectError::Record)?;
    let bytes = record.canonical_bytes().map_err(ProjectError::Fold)?;
    bucket.put(&entry.key, bytes);
    Ok(entry)
}

/// Write access to the objects beside the bucket.
pub trait BucketPut: BucketObjects {
    /// Stores `bytes` at `key`, replacing anything there.
    fn put(&mut self, key: &str, bytes: Vec<u8>);
}

impl BucketPut for BTreeMap<String, Vec<u8>> {
    fn put(&mut self, key: &str, bytes: Vec<u8>) {
        self.insert(key.to_owned(), bytes);
    }
}

/// Which reference change a signal reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SignalKind {
    /// The location now holds a reference on its content.
    Assert,
    /// The location no longer holds a reference on its content.
    Release,
}

impl SignalKind {
    /// The token the signal carries.
    #[must_use]
    pub const fn token(self) -> &'static str {
        match self {
            Self::Assert => "assert",
            Self::Release => "release",
        }
    }
}

/// One reference signal for the #9084 collector (H3 §5.3).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ReferenceSignal {
    /// The namespace.
    pub namespace: String,
    /// The tenant scope.
    pub tenant_scope: String,
    /// The fold position of the record that caused it.
    pub epoch: EpochKey,
    /// The location's tagged locator text.
    pub locator: String,
    /// The location's content id text.
    pub content_id: String,
    /// Assert or release.
    pub kind: SignalKind,
    /// The id of the snapshot or tombstone that caused it.
    pub cause: String,
}

impl ReferenceSignal {
    /// The outbox key the collector dedupes on: namespace, tenant
    /// scope, epoch, locator and content id.
    #[must_use]
    pub fn outbox_key(&self) -> (&str, &str, EpochKey, &str, &str) {
        (
            &self.namespace,
            &self.tenant_scope,
            self.epoch,
            &self.locator,
            &self.content_id,
        )
    }

    /// The signal as a JSON object.
    #[must_use]
    pub fn to_json(&self) -> Json {
        let mut out = Map::new();
        out.insert("cause".to_owned(), Json::from(self.cause.as_str()));
        out.insert(
            "content_id".to_owned(),
            Json::from(self.content_id.as_str()),
        );
        out.insert("epoch".to_owned(), Json::from(self.epoch.to_text()));
        out.insert("format".to_owned(), Json::from(REFERENCE_FORMAT));
        out.insert("kind".to_owned(), Json::from(self.kind.token()));
        out.insert("locator".to_owned(), Json::from(self.locator.as_str()));
        out.insert("namespace".to_owned(), Json::from(self.namespace.as_str()));
        out.insert(
            "tenant_scope".to_owned(),
            Json::from(self.tenant_scope.as_str()),
        );
        Json::Object(out)
    }

    /// The signal's canonical JSON text, as delivered.
    #[must_use]
    pub fn canonical(&self) -> String {
        vfs_location::canonical_json(&self.to_json())
    }
}

/// A location's state before a fold, and whether it was ever
/// asserted (a tombstone-only entry was not, and is not a row).
type Prior = Option<(LocationState, bool)>;

const fn is_live(state: LocationState) -> bool {
    matches!(state, LocationState::Fresh | LocationState::Unverified)
}

/// The signal a fold's transition of one location emits (H3 §5.3).
fn transition(prior: Prior, after: Option<LocationState>) -> Option<SignalKind> {
    let after = after?;
    match prior {
        None => is_live(after).then_some(SignalKind::Assert),
        Some((before, asserted)) => {
            if is_live(after) && (!asserted || before == LocationState::Deleted) {
                Some(SignalKind::Assert)
            } else if asserted
                && before != LocationState::Deleted
                && after == LocationState::Deleted
            {
                Some(SignalKind::Release)
            } else {
                None
            }
        }
    }
}

/// Why a record did not fold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectError {
    /// The location index refused the record (signature, scope,
    /// generation, parent, basis or order).
    Fold(LocationIndexError),
    /// An unfolded record at or before the cursor: it can no longer
    /// fold, so its producer must re-issue it against the current
    /// head.
    BehindCursor {
        /// The record's fold position.
        order: EpochKey,
    },
    /// The record's manifest entry could not be built.
    Record(ManifestError),
}

impl fmt::Display for ProjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fold(error) => write!(f, "record does not fold: {error}"),
            Self::BehindCursor { order } => {
                write!(
                    f,
                    "unfolded record at {} is behind the cursor",
                    order.to_text()
                )
            }
            Self::Record(error) => write!(f, "record entry: {error}"),
        }
    }
}

impl std::error::Error for ProjectError {}

/// What one fold did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fold {
    /// The record folded and queued this many signals.
    Applied {
        /// Signals queued.
        signals: usize,
    },
    /// The record had already folded at its position; nothing changed.
    AlreadyFolded,
}

/// A record a batch stopped at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejection {
    /// The record's fold position.
    pub order: EpochKey,
    /// Why it did not fold.
    pub error: ProjectError,
}

/// One row-level change a fold made to the `vfs_locations` projection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowChange {
    /// A location gained a row.
    Inserted(VfsRow),
    /// A location's row changed.
    Updated {
        /// The row before the fold.
        before: Box<VfsRow>,
        /// The row after it.
        after: Box<VfsRow>,
    },
    /// A location lost its row.
    Removed(VfsRow),
}

type RowKey = (String, String, String, String);

fn owned_key(row: &VfsRow) -> RowKey {
    let (namespace, tenant_scope, content_id, locator) = row.primary_key();
    (
        namespace.to_owned(),
        tenant_scope.to_owned(),
        content_id.to_owned(),
        locator.to_owned(),
    )
}

/// A `vfs_locations` view kept current from fold diffs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MaterializedRows {
    rows: BTreeMap<RowKey, VfsRow>,
}

impl MaterializedRows {
    /// An empty view.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A view seeded from a full projection, such as a loaded scope's
    /// [`ScopeState::rows`].
    #[must_use]
    pub fn from_rows(rows: Vec<VfsRow>) -> Self {
        Self {
            rows: rows.into_iter().map(|row| (owned_key(&row), row)).collect(),
        }
    }

    /// Apply one fold's changes. Returns `false`, changing nothing, if a
    /// change does not fit the view (an insert over an existing row, or an
    /// update or removal whose `before` is not the row held): the view has
    /// drifted from the scope and should be reseeded.
    pub fn apply(&mut self, changes: &[RowChange]) -> bool {
        let fits = changes.iter().all(|change| match change {
            RowChange::Inserted(row) => !self.rows.contains_key(&owned_key(row)),
            RowChange::Updated { before, .. } => self.holds(before),
            RowChange::Removed(before) => self.holds(before),
        });
        if !fits {
            return false;
        }
        for change in changes {
            match change {
                RowChange::Inserted(row) => {
                    self.rows.insert(owned_key(row), row.clone());
                }
                RowChange::Updated { after, .. } => {
                    self.rows.insert(owned_key(after), (**after).clone());
                }
                RowChange::Removed(row) => {
                    self.rows.remove(&owned_key(row));
                }
            }
        }
        true
    }

    fn holds(&self, row: &VfsRow) -> bool {
        self.rows.get(&owned_key(row)) == Some(row)
    }

    /// The rows, sorted by primary key as [`ScopeState::rows`] sorts them.
    #[must_use]
    pub fn rows(&self) -> Vec<VfsRow> {
        self.rows.values().cloned().collect()
    }

    /// How many rows the view holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether the view is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

/// What one batch did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectOutcome {
    /// Records folded.
    pub folded: usize,
    /// Records skipped as already folded.
    pub skipped: usize,
    /// Signals queued.
    pub signals: usize,
    /// The record the batch stopped at, if any.
    pub rejected: Option<Rejection>,
}

/// Everything one scope's projector keeps.
///
/// That is the folded index, the presentation of each location, the
/// position and id of every folded record, the records not yet sealed,
/// the outbox and the last sealed manifest. H3 §3.1's tables (`vfs_locations`, `vfs_tombstone_only`,
/// `vfs_scope_cursor`, `vfs_unsealed`, `vfs_reference_outbox`) hold
/// exactly this.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopeState {
    layout: Layout,
    index: LocationIndex,
    presentations: PresentationTable,
    folded: BTreeMap<EpochKey, String>,
    unsealed: Vec<ManifestRecord>,
    outbox: Vec<ReferenceSignal>,
    previous: Option<PreviousManifest>,
}

impl ScopeState {
    /// An empty scope.
    ///
    /// # Errors
    ///
    /// [`LocationIndexError`] for an invalid namespace or scope.
    pub fn new(namespace: &str, tenant_scope: &str) -> Result<Self, LocationIndexError> {
        Ok(Self {
            layout: Layout::new(namespace, tenant_scope),
            index: LocationIndex::new(namespace, tenant_scope)?,
            presentations: PresentationTable::new(),
            folded: BTreeMap::new(),
            unsealed: Vec::new(),
            outbox: Vec::new(),
            previous: None,
        })
    }

    /// The folded location index.
    #[must_use]
    pub const fn index(&self) -> &LocationIndex {
        &self.index
    }

    /// The scope's object layout.
    #[must_use]
    pub const fn layout(&self) -> &Layout {
        &self.layout
    }

    /// The scope cursor.
    #[must_use]
    pub fn cursor(&self) -> ScopeCursor {
        self.index.cursor()
    }

    /// The fold position of the last folded record, if any.
    #[must_use]
    pub fn epoch(&self) -> Option<EpochKey> {
        self.folded.last_key_value().map(|(order, _)| *order)
    }

    /// The `vfs_locations` rows.
    #[must_use]
    pub fn rows(&self) -> Vec<VfsRow> {
        project_rows(&self.index, &self.presentations)
    }

    /// The records folded since the last seal, in fold order.
    #[must_use]
    pub fn unsealed(&self) -> &[ManifestRecord] {
        &self.unsealed
    }

    /// The signals not yet acknowledged, in the order they were queued.
    #[must_use]
    pub fn outbox(&self) -> &[ReferenceSignal] {
        &self.outbox
    }

    /// The last sealed manifest, if any.
    #[must_use]
    pub const fn previous(&self) -> Option<&PreviousManifest> {
        self.previous.as_ref()
    }

    /// The presentation table the rows project from.
    #[must_use]
    pub const fn presentations(&self) -> &PresentationTable {
        &self.presentations
    }

    /// Every folded record's id, by fold position: the persisted
    /// form a store writes so a reloaded projector still recognizes
    /// a replayed record as already folded.
    #[must_use]
    pub const fn folded(&self) -> &BTreeMap<EpochKey, String> {
        &self.folded
    }

    /// Reassembles a state from its persisted parts, as a store's
    /// load returns it: the index rebuilt from the §3.1 tables, the
    /// presentations, the folded record ids, the unsealed records,
    /// the outbox and the last sealed manifest. The layout is
    /// derived from the index's scope.
    #[must_use]
    pub fn from_parts(
        index: LocationIndex,
        presentations: PresentationTable,
        folded: BTreeMap<EpochKey, String>,
        unsealed: Vec<ManifestRecord>,
        outbox: Vec<ReferenceSignal>,
        previous: Option<PreviousManifest>,
    ) -> Self {
        let layout = Layout::new(index.namespace_id(), index.tenant_scope());
        Self {
            layout,
            index,
            presentations,
            folded,
            unsealed,
            outbox,
            previous,
        }
    }

    /// Drops the delivered signals from the outbox.
    pub fn acknowledge(&mut self, delivered: &[ReferenceSignal]) {
        self.outbox.retain(|signal| {
            !delivered
                .iter()
                .any(|done| done.outbox_key() == signal.outbox_key())
        });
    }

    /// Folds one record (H3 §3), queuing the signals of its
    /// transitions.
    ///
    /// # Errors
    ///
    /// [`ProjectError`]; nothing changed.
    pub fn fold(
        &mut self,
        record: &FoldRecord,
        dispatch: &ProfileDispatch,
    ) -> Result<Fold, ProjectError> {
        let order = record.order();
        let id = record.id().map_err(ProjectError::Fold)?;
        if self.folded.get(&order) == Some(&id) {
            return Ok(Fold::AlreadyFolded);
        }
        if self.epoch().is_some_and(|last| order <= last) {
            return Err(ProjectError::BehindCursor { order });
        }
        let entry = record
            .manifest_record(&self.layout)
            .map_err(ProjectError::Record)?;
        let identities = record.identities().map_err(ProjectError::Fold)?;
        let prior: Vec<Prior> = identities
            .iter()
            .map(|(content_id, locator)| {
                self.index
                    .entry(content_id, locator)
                    .map(|entry| (entry.state, entry.asserted_by.is_some()))
            })
            .collect();
        // The id and the assertions decoded above, so the presentation
        // fold cannot fail once the index fold succeeds.
        match record {
            FoldRecord::Snapshot(envelope) => {
                self.index
                    .apply_snapshot(envelope, dispatch)
                    .map_err(ProjectError::Fold)?;
                self.presentations
                    .apply_snapshot(envelope)
                    .map_err(ProjectError::Fold)?;
            }
            FoldRecord::Tombstone(tombstone) => {
                self.index
                    .apply_tombstone(tombstone)
                    .map_err(ProjectError::Fold)?;
            }
        }
        let namespace = self.index.namespace_id().to_owned();
        let tenant_scope = self.index.tenant_scope().to_owned();
        let mut signals = 0;
        for ((content_id, locator), prior) in identities.iter().zip(prior) {
            let after = self
                .index
                .entry(content_id, locator)
                .map(|entry| entry.state);
            if let Some(kind) = transition(prior, after) {
                let (content_id, locator) = identity(content_id, locator);
                self.outbox.push(ReferenceSignal {
                    namespace: namespace.clone(),
                    tenant_scope: tenant_scope.clone(),
                    epoch: order,
                    locator,
                    content_id,
                    kind,
                    cause: id.clone(),
                });
                signals += 1;
            }
        }
        self.folded.insert(order, id);
        self.unsealed.push(entry);
        Ok(Fold::Applied { signals })
    }

    /// Folds one record as [`Self::fold`] does and returns the row-level
    /// changes it made. Only the locations the record names are
    /// re-projected: a snapshot touches only its own assertions and a
    /// tombstone only its target, so these are every row that can change.
    /// An already folded record changes nothing and returns no changes.
    ///
    /// # Errors
    ///
    /// [`ProjectError`]; nothing changed.
    pub fn fold_with_diff(
        &mut self,
        record: &FoldRecord,
        dispatch: &ProfileDispatch,
    ) -> Result<(Fold, Vec<RowChange>), ProjectError> {
        let identities = record.identities().map_err(ProjectError::Fold)?;
        let before: Vec<Option<VfsRow>> = identities
            .iter()
            .map(|(content_id, locator)| {
                project_row(&self.index, &self.presentations, content_id, locator)
            })
            .collect();
        let fold = self.fold(record, dispatch)?;
        if fold == Fold::AlreadyFolded {
            return Ok((fold, Vec::new()));
        }
        let changes = identities
            .iter()
            .zip(before)
            .filter_map(|((content_id, locator), before)| {
                let after = project_row(&self.index, &self.presentations, content_id, locator);
                match (before, after) {
                    (None, None) => None,
                    (None, Some(row)) => Some(RowChange::Inserted(row)),
                    (Some(row), None) => Some(RowChange::Removed(row)),
                    (Some(before), Some(after)) if before == after => None,
                    (Some(before), Some(after)) => Some(RowChange::Updated {
                        before: Box::new(before),
                        after: Box::new(after),
                    }),
                }
            })
            .collect();
        Ok((fold, changes))
    }

    /// Folds records in order, stopping at the first one that does not
    /// fold; the records before it stay folded.
    pub fn project(
        &mut self,
        records: &[FoldRecord],
        dispatch: &ProfileDispatch,
    ) -> ProjectOutcome {
        let mut outcome = ProjectOutcome::default();
        for record in records {
            match self.fold(record, dispatch) {
                Ok(Fold::Applied { signals }) => {
                    outcome.folded += 1;
                    outcome.signals += signals;
                }
                Ok(Fold::AlreadyFolded) => outcome.skipped += 1,
                Err(error) => {
                    outcome.rejected = Some(Rejection {
                        order: record.order(),
                        error,
                    });
                    break;
                }
            }
        }
        outcome
    }

    /// Signs a manifest over the unsealed records and marks them
    /// sealed (H3 §4.1); `None` when nothing is unsealed.
    ///
    /// # Errors
    ///
    /// [`ManifestError`] when the signed manifest does not read back.
    pub fn seal(
        &mut self,
        signer: &str,
        key: &SigningKey,
    ) -> Result<Option<Sealed>, ManifestError> {
        let Some(last) = self.unsealed.last() else {
            return Ok(None);
        };
        let epoch = last.order;
        let cursor = ManifestCursor::from_cursor(&self.index.cursor())
            .ok_or(ManifestError::Record("cursor"))?;
        let body = ManifestBody {
            cursor,
            epoch,
            namespace: self.index.namespace_id().to_owned(),
            tenant_scope: self.index.tenant_scope().to_owned(),
            offline: None,
            previous: self.previous.clone(),
            projection: projection_digest(&self.rows()),
            records: self.unsealed.clone(),
        };
        let bytes = body.sign(signer, key);
        let manifest = Manifest::read(&bytes)?;
        self.previous = Some(PreviousManifest {
            epoch,
            manifest_id: manifest.id.clone(),
        });
        self.unsealed.clear();
        Ok(Some(Sealed {
            epoch,
            key: self.layout.manifest_key(epoch),
            bytes,
            manifest_id: manifest.id,
        }))
    }
}

/// A manifest [`ScopeState::seal`] signed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sealed {
    /// The epoch it seals.
    pub epoch: EpochKey,
    /// Its object key.
    pub key: String,
    /// Its stored bytes.
    pub bytes: Vec<u8>,
    /// Its id.
    pub manifest_id: String,
}

/// Why a store transaction did not commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreError {
    /// Another writer moved the cursor: reload and retry.
    Conflict,
    /// The store could not be reached; nothing committed.
    Unavailable,
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Conflict => "another writer moved the scope cursor",
            Self::Unavailable => "the scope store is unavailable",
        })
    }
}

impl std::error::Error for StoreError {}

/// The persisted state of one scope (H3 §1).
pub trait ScopeStore {
    /// The committed state; `None` before the scope's first
    /// transaction.
    fn load(&self) -> Option<ScopeState>;

    /// Replaces the committed state with `next` when the committed
    /// cursor still equals `expected` (`None`: no state yet), all or
    /// nothing.
    ///
    /// # Errors
    ///
    /// [`StoreError::Conflict`] when the cursor moved;
    /// [`StoreError::Unavailable`] when nothing could be written.
    fn commit(
        &mut self,
        expected: Option<&ScopeCursor>,
        next: &ScopeState,
    ) -> Result<(), StoreError>;
}

/// A [`ScopeStore`] held in memory: the reference for the SQL store's
/// compare-and-swap.
#[derive(Debug, Clone, Default)]
pub struct MemoryStore {
    state: Option<ScopeState>,
}

impl MemoryStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl ScopeStore for MemoryStore {
    fn load(&self) -> Option<ScopeState> {
        self.state.clone()
    }

    fn commit(
        &mut self,
        expected: Option<&ScopeCursor>,
        next: &ScopeState,
    ) -> Result<(), StoreError> {
        let current = self.state.as_ref().map(ScopeState::cursor);
        if current.as_ref() != expected {
            return Err(StoreError::Conflict);
        }
        self.state = Some(next.clone());
        Ok(())
    }
}

/// Why a projector run stopped early.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunError {
    /// The scope is not a valid namespace and tenant scope.
    Scope(LocationIndexError),
    /// The store could not be reached; committed chunks stand.
    Store(StoreError),
    /// Every retry of a chunk lost its compare-and-swap.
    Contended,
}

impl fmt::Display for RunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Scope(error) => write!(f, "scope: {error}"),
            Self::Store(error) => write!(f, "store: {error}"),
            Self::Contended => f.write_str("every retry lost the cursor compare-and-swap"),
        }
    }
}

impl std::error::Error for RunError {}

/// What [`run`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunOutcome {
    /// Records folded.
    pub folded: usize,
    /// Records skipped as already folded.
    pub skipped: usize,
    /// Signals queued.
    pub signals: usize,
    /// Transactions committed.
    pub commits: usize,
    /// Lost compare-and-swaps that were retried.
    pub retries: usize,
    /// The record the run stopped at, if any.
    pub rejected: Option<Rejection>,
}

/// Folds `records` into the scope `store` holds, `chunk` records per
/// transaction (at least 1, at most [`MAX_CHUNK`]): one record per
/// chunk is the immediate path, larger chunks the batch path.
///
/// # Errors
///
/// [`RunError`]; every chunk committed before it stands.
pub fn run(
    store: &mut impl ScopeStore,
    namespace: &str,
    tenant_scope: &str,
    records: &[FoldRecord],
    chunk: usize,
    dispatch: &ProfileDispatch,
) -> Result<RunOutcome, RunError> {
    let mut outcome = RunOutcome::default();
    for chunk in records.chunks(chunk.clamp(1, MAX_CHUNK)) {
        let mut attempt = 0;
        let done = loop {
            let loaded = store.load();
            let expected = loaded.as_ref().map(ScopeState::cursor);
            let mut state = match loaded {
                Some(state) => state,
                None => ScopeState::new(namespace, tenant_scope).map_err(RunError::Scope)?,
            };
            let done = state.project(chunk, dispatch);
            if done.folded == 0 {
                break done;
            }
            match store.commit(expected.as_ref(), &state) {
                Ok(()) => {
                    outcome.commits += 1;
                    break done;
                }
                Err(StoreError::Conflict) => {
                    attempt += 1;
                    outcome.retries += 1;
                    if attempt > MAX_RETRIES {
                        return Err(RunError::Contended);
                    }
                }
                Err(error @ StoreError::Unavailable) => return Err(RunError::Store(error)),
            }
        };
        outcome.folded += done.folded;
        outcome.skipped += done.skipped;
        outcome.signals += done.signals;
        if done.rejected.is_some() {
            outcome.rejected = done.rejected;
            break;
        }
    }
    Ok(outcome)
}

/// Why a seal did not complete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SealError {
    /// The manifest could not be built.
    Manifest(ManifestError),
    /// Other bytes already sit at the manifest's key.
    Divergence {
        /// The manifest key.
        key: String,
    },
    /// The seal's transaction did not commit; the uploaded manifest
    /// still describes a valid epoch.
    Store(StoreError),
}

impl fmt::Display for SealError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Manifest(error) => write!(f, "manifest: {error}"),
            Self::Divergence { key } => write!(f, "different manifest already at {key}"),
            Self::Store(error) => write!(f, "store: {error}"),
        }
    }
}

impl std::error::Error for SealError {}

/// Seals the scope's unsealed records (H3 §4.1): signs the manifest,
/// uploads it, then commits the seal at the same cursor. `None` when
/// nothing is unsealed.
///
/// # Errors
///
/// [`SealError`].
pub fn seal_scope(
    store: &mut impl ScopeStore,
    bucket: &mut impl BucketPut,
    signer: &str,
    key: &SigningKey,
) -> Result<Option<Sealed>, SealError> {
    let Some(mut state) = store.load() else {
        return Ok(None);
    };
    let cursor = state.cursor();
    let Some(sealed) = state.seal(signer, key).map_err(SealError::Manifest)? else {
        return Ok(None);
    };
    match bucket.get(&sealed.key) {
        Some(existing) if existing != sealed.bytes => {
            return Err(SealError::Divergence { key: sealed.key });
        }
        Some(_) => {}
        None => bucket.put(&sealed.key, sealed.bytes.clone()),
    }
    store
        .commit(Some(&cursor), &state)
        .map_err(SealError::Store)?;
    Ok(Some(sealed))
}

/// The records a chain of manifests folded, keyed by id. A listed
/// object that is missing, does not decode or does not verify is left
/// out, so a row naming it fails the audit.
#[must_use]
pub fn folded_records(
    bucket: &impl BucketObjects,
    chain: &[Manifest],
    dispatch: &ProfileDispatch,
) -> BTreeMap<String, FoldRecord> {
    let mut out = BTreeMap::new();
    for record in chain.iter().flat_map(|manifest| &manifest.body.records) {
        let snapshot = matches!(record.kind, crate::vfs_manifest::RecordKind::Snapshot);
        let Some(decoded) = bucket
            .get(&record.key)
            .and_then(|bytes| FoldRecord::decode(&bytes, snapshot))
        else {
            continue;
        };
        let verified = match &decoded {
            FoldRecord::Snapshot(envelope) => envelope.verify(dispatch).is_ok(),
            FoldRecord::Tombstone(tombstone) => tombstone.verify().is_ok(),
        };
        if let (true, Ok(id)) = (verified, decoded.id()) {
            out.insert(id, decoded);
        }
    }
    out
}

/// A traceability problem with one row (H3 §5.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AuditProblem {
    /// `sidecar_ref` names no folded snapshot.
    SidecarNotFolded,
    /// The snapshot `sidecar_ref` names does not assert this location.
    SidecarLacksAssertion,
    /// A later folded snapshot asserts this location, or the row's
    /// `asserted_generation` is not its snapshot's.
    SidecarSuperseded,
    /// A live row has a `tombstone_ref`, or a tombstone naming it
    /// folded after its assertion.
    LiveRowTombstoned,
    /// A stale or deleted row has no `tombstone_ref`.
    TombstoneRefMissing,
    /// `tombstone_ref` names no folded tombstone.
    TombstoneNotFolded,
    /// The tombstone names another location.
    TombstoneTargetMismatch,
    /// The tombstone's kind does not give the row's state.
    TombstoneKindMismatch,
    /// The tombstone folded before the row's assertion.
    TombstoneBeforeAssertion,
    /// A later folded tombstone names this location.
    TombstoneSuperseded,
}

impl AuditProblem {
    /// A stable token for the problem.
    #[must_use]
    pub const fn token(self) -> &'static str {
        match self {
            Self::SidecarNotFolded => "sidecar_not_folded",
            Self::SidecarLacksAssertion => "sidecar_lacks_assertion",
            Self::SidecarSuperseded => "sidecar_superseded",
            Self::LiveRowTombstoned => "live_row_tombstoned",
            Self::TombstoneRefMissing => "tombstone_ref_missing",
            Self::TombstoneNotFolded => "tombstone_not_folded",
            Self::TombstoneTargetMismatch => "tombstone_target_mismatch",
            Self::TombstoneKindMismatch => "tombstone_kind_mismatch",
            Self::TombstoneBeforeAssertion => "tombstone_before_assertion",
            Self::TombstoneSuperseded => "tombstone_superseded",
        }
    }
}

/// One row that failed the audit.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct AuditFinding {
    /// The row's content id.
    pub content_id: String,
    /// The row's locator.
    pub locator: String,
    /// What was wrong.
    pub problem: AuditProblem,
}

/// What the folded records say about one location.
#[derive(Debug, Default)]
struct Trail {
    /// Generations of the snapshots asserting it.
    asserted: BTreeSet<u64>,
    /// Tombstones naming it, by fold position.
    tombstones: BTreeMap<EpochKey, TombstoneKind>,
}

/// A location's identity: its content id and locator, as strings.
type Identity = (String, String);

/// Checks every row against the records a sealed chain folded (H3
/// §5.2); an empty result means every row traces.
#[must_use]
pub fn audit(rows: &[VfsRow], folded: &BTreeMap<String, FoldRecord>) -> Vec<AuditFinding> {
    let mut trails: BTreeMap<(String, String), Trail> = BTreeMap::new();
    let mut asserts: BTreeMap<&str, (u64, BTreeSet<Identity>)> = BTreeMap::new();
    for (id, record) in folded {
        match record {
            FoldRecord::Snapshot(envelope) => {
                let generation = envelope.body.generation;
                let named: BTreeSet<(String, String)> = record
                    .identities()
                    .unwrap_or_default()
                    .iter()
                    .map(|(content_id, locator)| identity(content_id, locator))
                    .collect();
                for name in &named {
                    trails
                        .entry(name.clone())
                        .or_default()
                        .asserted
                        .insert(generation);
                }
                asserts.insert(id.as_str(), (generation, named));
            }
            FoldRecord::Tombstone(tombstone) => {
                let name = identity(&tombstone.body.content_id, &tombstone.body.locator);
                trails
                    .entry(name)
                    .or_default()
                    .tombstones
                    .insert(record.order(), tombstone.body.kind);
            }
        }
    }
    let empty = Trail::default();
    let mut findings = Vec::new();
    for row in rows {
        let name = (row.content_id.clone(), row.locator.clone());
        let trail = trails.get(&name).unwrap_or(&empty);
        let mut flag = |problem| {
            findings.push(AuditFinding {
                content_id: row.content_id.clone(),
                locator: row.locator.clone(),
                problem,
            });
        };
        let asserted_at = EpochKey::snapshot(row.asserted_generation);
        match asserts.get(row.sidecar_ref.as_str()) {
            None => flag(AuditProblem::SidecarNotFolded),
            Some((generation, named)) => {
                if !named.contains(&name) {
                    flag(AuditProblem::SidecarLacksAssertion);
                } else if *generation != row.asserted_generation
                    || trail.asserted.last() != Some(generation)
                {
                    flag(AuditProblem::SidecarSuperseded);
                }
            }
        }
        let later = trail
            .tombstones
            .range(asserted_at..)
            .next_back()
            .map(|(order, kind)| (*order, *kind));
        if is_live(row.state) {
            if row.tombstone_ref.is_some() || later.is_some() {
                flag(AuditProblem::LiveRowTombstoned);
            }
            continue;
        }
        let Some(tombstone_ref) = &row.tombstone_ref else {
            flag(AuditProblem::TombstoneRefMissing);
            continue;
        };
        let Some(FoldRecord::Tombstone(tombstone)) = folded.get(tombstone_ref) else {
            flag(AuditProblem::TombstoneNotFolded);
            continue;
        };
        if identity(&tombstone.body.content_id, &tombstone.body.locator) != name {
            flag(AuditProblem::TombstoneTargetMismatch);
            continue;
        }
        let order = EpochKey::tombstone(tombstone.body.basis_generation, tombstone.body.sequence);
        if order < asserted_at {
            flag(AuditProblem::TombstoneBeforeAssertion);
        }
        if later.is_some_and(|(last, _)| last > order) {
            flag(AuditProblem::TombstoneSuperseded);
        }
        let kind_ok = match (row.state, tombstone.body.kind) {
            (LocationState::Stale, TombstoneKind::Stale)
            | (LocationState::Deleted, TombstoneKind::Delete) => true,
            (LocationState::Deleted, TombstoneKind::Stale) => trail
                .tombstones
                .range(asserted_at..order)
                .any(|(_, kind)| *kind == TombstoneKind::Delete),
            _ => false,
        };
        if !kind_ok {
            flag(AuditProblem::TombstoneKindMismatch);
        }
    }
    findings.sort();
    findings
}
