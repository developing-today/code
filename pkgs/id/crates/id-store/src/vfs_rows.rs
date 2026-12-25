//! The `vfs_locations` serving projection (#18488, first slice).
//!
//! Design of record: `doc/2026-11-25T01-16-52Z_design_atlas_vfs_h2_tables_manifest_14178/note.md`
//! (H2, #14178), §2 and §3. It turns the per-scope
//! [`LocationIndex`] (#10255) into `vfs_locations` rows under the
//! `atlas.vfs-location/v1` profile ([`id_core::vfs_location`],
//! #18487), and gives the projection digest and the byte-exact
//! lookups the serving queries use.
//!
//! - **Presentation binding (§2).** A snapshot's complete view may
//!   carry [`VFS_METADATA_VIEW_KEY`]: an array of byte strings, each
//!   the canonical JSON bytes of one H1 Metadata object. An object
//!   attaches to the one assertion in the same view whose identity it
//!   names, and only when every core field equals that assertion's.
//!   Anything else is reported in a [`BindingReport`] and ignored; it
//!   never changes the index. An assertion with no object gets the H1
//!   projection of its core fields alone. [`PresentationTable`] keeps
//!   the presentation of the snapshot that last asserted each
//!   location, so the latest assertion wins and tombstones never
//!   change presentation.
//! - **Rows (§3).** [`project_rows`] gives one [`VfsRow`] per index
//!   entry that has an access class; a tombstone-only entry fails
//!   closed and has no row. Every §3 column is a field.
//! - **Digest (§4.3).** [`projection_digest`] is the SHA-256 of the
//!   canonical JSON array of rows sorted by primary key, each row an
//!   object of all §3 columns with SQL `NULL` as JSON `null`.
//! - **Lookups (§3).** [`ReadScope`] answers the content, filename,
//!   host and path-prefix queries the way the SQL does: scope first,
//!   visible access classes and `state != 'deleted'` before anything
//!   else, byte-exact comparison, and a path prefix as the half-open
//!   range up to [`prefix_successor`].
//!
//! The manifest (§4) and the rebuild walk (§5, §6) are later slices.

use std::collections::BTreeMap;

use serde_json::{Map, Value as Json};

use id_core::canonical_cbor::Value;
use id_core::id_shape::ContentId;
use id_core::location_ref::TypedLocator;
use id_core::vfs_location::{self, ArchiveMember, LocationView, SCHEMA_VERSION};

use crate::location_index::{
    AccessClass, LocationAssertion, LocationEntry, LocationIndex, LocationIndexError,
    LocationState, decode_assertions,
};
use crate::sidecar_snapshot::{SidecarEnvelopeV1, SnapshotId};

/// The view key under which a complete sidecar view carries its H1
/// Metadata objects (an array of byte strings).
pub const VFS_METADATA_VIEW_KEY: &str = "vfs_metadata";

/// Why a `vfs_metadata` entry was ignored (H2 §2). None of these
/// changes the assertion or the index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BindingProblem {
    /// `vfs_metadata` is present but not an array.
    NotAnArray,
    /// The entry is not a byte string.
    NotBytes,
    /// The bytes are not a JSON object.
    NotJson,
    /// The bytes are JSON but not its canonical form, so the
    /// artifact id would not be the hash of these bytes.
    NotCanonical,
    /// The object is not projectable under H1.
    NotProjectable,
    /// The object names no assertion in the view.
    NoAssertion,
    /// The object names an identity asserted more than once in the
    /// view.
    Ambiguous,
    /// The object names an assertion but a core field differs.
    CoreMismatch,
    /// Another object in the same view names the same assertion; none
    /// of them attaches.
    DuplicateObject,
}

impl BindingProblem {
    /// A stable token for logs and reports.
    #[must_use]
    pub const fn token(self) -> &'static str {
        match self {
            Self::NotAnArray => "not-an-array",
            Self::NotBytes => "not-bytes",
            Self::NotJson => "not-json",
            Self::NotCanonical => "not-canonical",
            Self::NotProjectable => "not-projectable",
            Self::NoAssertion => "no-assertion",
            Self::Ambiguous => "ambiguous",
            Self::CoreMismatch => "core-mismatch",
            Self::DuplicateObject => "duplicate-object",
        }
    }
}

/// One ignored `vfs_metadata` entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindingReport {
    /// The entry's position in the array; `None` when the whole key
    /// was unreadable.
    pub index: Option<usize>,
    /// The object's artifact id, when its bytes were canonical JSON.
    pub artifact_id: Option<String>,
    /// Why it was ignored.
    pub problem: BindingProblem,
}

/// The presentation columns of one row, and where they came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Presentation {
    /// The snapshot whose view supplied this presentation.
    pub snapshot_id: SnapshotId,
    /// `display_path`; `None` only for Drive with no supplied path.
    pub display_path: Option<String>,
    /// `filename`, derived from `display_path`.
    pub filename: Option<String>,
    /// `host`, derived from the locator.
    pub host: String,
    /// `produced_by`, from an attached object only.
    pub produced_by: Option<String>,
    /// `archive_member`, from an attached object only.
    pub archive_member: Option<ArchiveMember>,
    /// Artifact id of the attached object; `None` when derived.
    pub metadata_artifact_id: Option<String>,
}

/// Row key inside one scope: content id text, then tagged locator.
type RowKey = (String, String);

/// H1 identity: namespace, tenant scope, content id text, tagged
/// locator.
type Identity = (String, String, String, String);

/// The attached object (artifact id and projected view) per
/// assertion position.
type Attached = BTreeMap<usize, (String, LocationView)>;

fn row_key(content_id: &ContentId, locator: &str) -> RowKey {
    (content_id.to_string(), locator.to_owned())
}

/// The presentation of every location, from the snapshot that last
/// asserted it (H2 §2, "latest assertion wins").
///
/// Fold snapshots into it in the same order as into the
/// [`LocationIndex`]. Tombstones are never folded here: they do not
/// change presentation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PresentationTable {
    latest: BTreeMap<RowKey, Presentation>,
}

impl PresentationTable {
    /// An empty table.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Folds one snapshot: binds its `vfs_metadata` objects to its
    /// assertions and records the presentation of every assertion.
    ///
    /// # Errors
    ///
    /// [`LocationIndexError`] when the snapshot's id, view or
    /// assertions cannot be read; a bad `vfs_metadata` entry is a
    /// report, not an error.
    pub fn apply_snapshot(
        &mut self,
        envelope: &SidecarEnvelopeV1,
    ) -> Result<Vec<BindingReport>, LocationIndexError> {
        let snapshot_id = envelope.snapshot_id()?;
        let view = envelope.view()?;
        self.apply_view(snapshot_id, &view)
    }

    /// Folds one complete view whose snapshot id is already known.
    ///
    /// # Errors
    ///
    /// As [`PresentationTable::apply_snapshot`].
    pub fn apply_view(
        &mut self,
        snapshot_id: SnapshotId,
        view: &BTreeMap<String, Value>,
    ) -> Result<Vec<BindingReport>, LocationIndexError> {
        let assertions = decode_assertions(view)?;
        let (attached, reports) = bind(&assertions, view.get(VFS_METADATA_VIEW_KEY));
        for (position, assertion) in assertions.iter().enumerate() {
            let presentation = match attached.get(&position) {
                Some((artifact_id, object_view)) => {
                    presentation_from_view(snapshot_id, object_view, Some(artifact_id.clone()))
                }
                None => derived_presentation(snapshot_id, assertion),
            };
            let key = row_key(&assertion.content_id, &assertion.locator.to_tagged_string());
            self.latest.insert(key, presentation);
        }
        Ok(reports)
    }

    /// The presentation recorded for a location, if any.
    #[must_use]
    pub fn get(&self, entry: &LocationEntry) -> Option<&Presentation> {
        self.latest.get(&row_key(
            &entry.content_id,
            &entry.locator.to_tagged_string(),
        ))
    }

    /// Every recorded presentation, by row key (content id text,
    /// then tagged locator): the persisted form a store writes and
    /// [`PresentationTable::restore`] reads back.
    pub fn entries(&self) -> impl Iterator<Item = (&(String, String), &Presentation)> {
        self.latest.iter()
    }

    /// Records a presentation read back from a store, under the
    /// row key of its location. Restoring is how a persisted
    /// projection reloads; folding is how it advances.
    pub fn restore(&mut self, content_id: String, locator: String, presentation: Presentation) {
        self.latest.insert((content_id, locator), presentation);
    }

    /// How many locations have a presentation.
    #[must_use]
    pub fn len(&self) -> usize {
        self.latest.len()
    }

    /// Whether no location has a presentation.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.latest.is_empty()
    }
}

/// The H1 Metadata object holding only an assertion's core fields
/// (H2 §2): what an assertion with no attached object projects as.
#[must_use]
pub fn core_record(assertion: &LocationAssertion) -> Json {
    let mut fields = Map::new();
    fields.insert(
        "content_id".to_owned(),
        Json::from(assertion.content_id.to_string()),
    );
    fields.insert(
        "locator".to_owned(),
        Json::from(assertion.locator.to_tagged_string()),
    );
    fields.insert(
        "namespace".to_owned(),
        Json::from(assertion.namespace_id.as_str()),
    );
    fields.insert(
        "tenant_scope".to_owned(),
        Json::from(assertion.tenant_scope.as_str()),
    );
    fields.insert("observed_at".to_owned(), Json::from(assertion.observed_at));
    fields.insert(
        "access_class".to_owned(),
        Json::from(assertion.access_class.token()),
    );
    fields.insert("signer".to_owned(), Json::from(assertion.signer.as_str()));
    if let Some(reference) = &assertion.occurrence_ref {
        fields.insert("occurrence_ref".to_owned(), Json::from(reference.as_str()));
    }
    if let Some(reference) = &assertion.source_version_ref {
        fields.insert(
            "source_version_ref".to_owned(),
            Json::from(reference.as_str()),
        );
    }
    let mut record = Map::new();
    record.insert("schema_version".to_owned(), Json::from(SCHEMA_VERSION));
    record.insert("fields".to_owned(), Json::Object(fields));
    record.insert("extras".to_owned(), Json::Object(Map::new()));
    Json::Object(record)
}

/// The presentation of an assertion with no attached object: the H1
/// projection of [`core_record`]. Should the core-only record not be
/// projectable under H1's stricter labels, the same §5 derivations
/// are applied to the locator directly.
fn derived_presentation(snapshot_id: SnapshotId, assertion: &LocationAssertion) -> Presentation {
    let projection = vfs_location::project(&core_record(assertion));
    if projection.projectable
        && let Some(view) = &projection.view
    {
        return presentation_from_view(snapshot_id, view, None);
    }
    let display_path = vfs_location::default_display_path(&assertion.locator);
    Presentation {
        snapshot_id,
        filename: display_path
            .as_deref()
            .and_then(vfs_location::derive_filename),
        display_path,
        host: vfs_location::derive_host(&assertion.locator),
        produced_by: None,
        archive_member: None,
        metadata_artifact_id: None,
    }
}

fn presentation_from_view(
    snapshot_id: SnapshotId,
    view: &LocationView,
    metadata_artifact_id: Option<String>,
) -> Presentation {
    let host = view.host.clone().unwrap_or_else(|| {
        view.locator
            .as_ref()
            .map(vfs_location::derive_host)
            .unwrap_or_default()
    });
    Presentation {
        snapshot_id,
        display_path: view.display_path.clone(),
        filename: view.filename.clone(),
        host,
        produced_by: view.produced_by.clone(),
        archive_member: view.archive_member.clone(),
        metadata_artifact_id,
    }
}

/// One `vfs_metadata` object that read as canonical, projectable H1.
struct Candidate {
    index: usize,
    artifact_id: String,
    record: Json,
    view: LocationView,
}

/// Binds `vfs_metadata` objects to assertions (H2 §2). Returns the
/// attached object for each assertion position, and a report for
/// every ignored entry.
fn bind(
    assertions: &[LocationAssertion],
    metadata: Option<&Value>,
) -> (Attached, Vec<BindingReport>) {
    let mut reports = Vec::new();
    let mut attached = BTreeMap::new();
    let Some(metadata) = metadata else {
        return (attached, reports);
    };
    let Value::Array(items) = metadata else {
        reports.push(BindingReport {
            index: None,
            artifact_id: None,
            problem: BindingProblem::NotAnArray,
        });
        return (attached, reports);
    };

    let mut by_identity: BTreeMap<Identity, Vec<usize>> = BTreeMap::new();
    for (position, assertion) in assertions.iter().enumerate() {
        by_identity
            .entry((
                assertion.namespace_id.clone(),
                assertion.tenant_scope.clone(),
                assertion.content_id.to_string(),
                assertion.locator.to_tagged_string(),
            ))
            .or_default()
            .push(position);
    }

    // Objects that passed every check, keyed by the assertion they
    // name; a second object for the same assertion disqualifies both.
    let mut claims: BTreeMap<usize, Vec<Candidate>> = BTreeMap::new();
    for (index, item) in items.iter().enumerate() {
        let candidate = match read_candidate(index, item) {
            Ok(candidate) => candidate,
            Err(report) => {
                reports.push(report);
                continue;
            }
        };
        let artifact_id = candidate.artifact_id.clone();
        let report = |problem| BindingReport {
            index: Some(index),
            artifact_id: Some(artifact_id.clone()),
            problem,
        };
        let identity = (
            candidate.view.namespace.clone().unwrap_or_default(),
            candidate.view.tenant_scope.clone().unwrap_or_default(),
            candidate.view.content_id.clone().unwrap_or_default(),
            candidate
                .view
                .locator
                .as_ref()
                .map(TypedLocator::to_tagged_string)
                .unwrap_or_default(),
        );
        match by_identity.get(&identity).map(Vec::as_slice) {
            None | Some([]) => reports.push(report(BindingProblem::NoAssertion)),
            Some([position]) => {
                if core_matches(&candidate.record, &assertions[*position]) {
                    claims.entry(*position).or_default().push(candidate);
                } else {
                    reports.push(report(BindingProblem::CoreMismatch));
                }
            }
            Some(_) => reports.push(report(BindingProblem::Ambiguous)),
        }
    }

    for (position, mut candidates) in claims {
        if candidates.len() == 1 {
            if let Some(candidate) = candidates.pop() {
                attached.insert(position, (candidate.artifact_id, candidate.view));
            }
        } else {
            for candidate in candidates {
                reports.push(BindingReport {
                    index: Some(candidate.index),
                    artifact_id: Some(candidate.artifact_id),
                    problem: BindingProblem::DuplicateObject,
                });
            }
        }
    }
    reports.sort_by_key(|report| report.index);
    (attached, reports)
}

/// Reads one `vfs_metadata` entry as canonical, projectable H1.
fn read_candidate(index: usize, item: &Value) -> Result<Candidate, BindingReport> {
    let fail = |artifact_id, problem| BindingReport {
        index: Some(index),
        artifact_id,
        problem,
    };
    let Value::Bytes(bytes) = item else {
        return Err(fail(None, BindingProblem::NotBytes));
    };
    let record: Json = match serde_json::from_slice(bytes) {
        Ok(record @ Json::Object(_)) => record,
        _ => return Err(fail(None, BindingProblem::NotJson)),
    };
    if vfs_location::canonical_json(&record).as_bytes() != bytes.as_slice() {
        return Err(fail(None, BindingProblem::NotCanonical));
    }
    let artifact_id = vfs_location::artifact_id(&record);
    let projection = vfs_location::project(&record);
    match projection.view {
        Some(view) if projection.projectable => Ok(Candidate {
            index,
            artifact_id,
            record,
            view,
        }),
        _ => Err(fail(Some(artifact_id), BindingProblem::NotProjectable)),
    }
}

/// Whether every H1 core field of `record` equals the assertion's,
/// with the same encodings: the required fields present and equal,
/// and each optional field present exactly when the assertion has it.
fn core_matches(record: &Json, assertion: &LocationAssertion) -> bool {
    let Some(fields) = record.get("fields").and_then(Json::as_object) else {
        return false;
    };
    let core = core_record(assertion);
    let Some(expected) = core.get("fields").and_then(Json::as_object) else {
        return false;
    };
    vfs_location::CORE_REQUIRED
        .iter()
        .chain(vfs_location::CORE_OPTIONAL.iter())
        .all(|key| fields.get(*key) == expected.get(*key))
}

/// One `vfs_locations` row (H2 §3), every column a field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VfsRow {
    /// `namespace`.
    pub namespace: String,
    /// `tenant_scope`.
    pub tenant_scope: String,
    /// `content_id`, in its text form.
    pub content_id: String,
    /// `locator`, in its tagged text form.
    pub locator: String,
    /// `locator_type`, the locator's tag.
    pub locator_type: String,
    /// `display_path`; `None` only for Drive with no supplied path.
    pub display_path: Option<String>,
    /// `filename`.
    pub filename: Option<String>,
    /// `host`.
    pub host: String,
    /// `produced_by`.
    pub produced_by: Option<String>,
    /// `archive_member`, as canonical JSON `{length, offset, path}`.
    pub archive_member: Option<String>,
    /// `observed_at`: unix ms of the latest assertion or tombstone.
    pub observed_at: u64,
    /// `access_class`.
    pub access_class: AccessClass,
    /// `state`.
    pub state: LocationState,
    /// `occurrence_ref`.
    pub occurrence_ref: Option<String>,
    /// `source_version_ref`.
    pub source_version_ref: Option<String>,
    /// `signer` of the record that last set the state.
    pub signer: String,
    /// `metadata_artifact_id` of the attached H1 object; `None` if
    /// the presentation was derived.
    pub metadata_artifact_id: Option<String>,
    /// `sidecar_ref`: the snapshot that last asserted the location.
    pub sidecar_ref: String,
    /// `asserted_generation`.
    pub asserted_generation: u64,
    /// `tombstone_ref`: the tombstone that last set the state, if any.
    pub tombstone_ref: Option<String>,
}

impl VfsRow {
    /// The row as a JSON object of all §3 columns, SQL `NULL` as JSON
    /// `null` (the digest's row form, H2 §4.3).
    #[must_use]
    pub fn to_json(&self) -> Json {
        let text = |value: &Option<String>| value.as_deref().map_or(Json::Null, Json::from);
        let mut out = Map::new();
        out.insert("namespace".to_owned(), Json::from(self.namespace.as_str()));
        out.insert(
            "tenant_scope".to_owned(),
            Json::from(self.tenant_scope.as_str()),
        );
        out.insert(
            "content_id".to_owned(),
            Json::from(self.content_id.as_str()),
        );
        out.insert("locator".to_owned(), Json::from(self.locator.as_str()));
        out.insert(
            "locator_type".to_owned(),
            Json::from(self.locator_type.as_str()),
        );
        out.insert("display_path".to_owned(), text(&self.display_path));
        out.insert("filename".to_owned(), text(&self.filename));
        out.insert("host".to_owned(), Json::from(self.host.as_str()));
        out.insert("produced_by".to_owned(), text(&self.produced_by));
        out.insert("archive_member".to_owned(), text(&self.archive_member));
        out.insert("observed_at".to_owned(), Json::from(self.observed_at));
        out.insert(
            "access_class".to_owned(),
            Json::from(self.access_class.token()),
        );
        out.insert("state".to_owned(), Json::from(self.state.token()));
        out.insert("occurrence_ref".to_owned(), text(&self.occurrence_ref));
        out.insert(
            "source_version_ref".to_owned(),
            text(&self.source_version_ref),
        );
        out.insert("signer".to_owned(), Json::from(self.signer.as_str()));
        out.insert(
            "metadata_artifact_id".to_owned(),
            text(&self.metadata_artifact_id),
        );
        out.insert(
            "sidecar_ref".to_owned(),
            Json::from(self.sidecar_ref.as_str()),
        );
        out.insert(
            "asserted_generation".to_owned(),
            Json::from(self.asserted_generation),
        );
        out.insert("tombstone_ref".to_owned(), text(&self.tombstone_ref));
        Json::Object(out)
    }

    /// The primary key `(namespace, tenant_scope, content_id,
    /// locator)`, compared byte-exactly.
    #[must_use]
    pub fn primary_key(&self) -> (&str, &str, &str, &str) {
        (
            &self.namespace,
            &self.tenant_scope,
            &self.content_id,
            &self.locator,
        )
    }
}

/// The `vfs_locations` rows of one scope (H2 §3), sorted by primary
/// key.
///
/// Each index entry with an access class becomes one row, deleted
/// rows included. Its presentation is the one `presentations`
/// recorded from the entry's `asserted_by` snapshot; if the table
/// holds none from that snapshot, the core-only derivation is used,
/// so presentation can never come from a snapshot the index did not
/// fold. An entry with no access class (tombstone only) or no
/// asserting snapshot has no row.
#[must_use]
pub fn project_rows(index: &LocationIndex, presentations: &PresentationTable) -> Vec<VfsRow> {
    let mut rows: Vec<VfsRow> = index
        .entries()
        .filter_map(|entry| row_for(index, entry, presentations))
        .collect();
    rows.sort_by(|a, b| a.primary_key().cmp(&b.primary_key()));
    rows
}

/// The row for one location, exactly as [`project_rows`] would produce
/// it, or `None` when the location has no row.
///
/// Projecting only the
/// locations a fold touched is what lets a view stay current from
/// diffs instead of re-projecting the whole scope (IDEA-0540, #22863).
#[must_use]
pub fn project_row(
    index: &LocationIndex,
    presentations: &PresentationTable,
    content_id: &ContentId,
    locator: &TypedLocator,
) -> Option<VfsRow> {
    index
        .entry(content_id, locator)
        .and_then(|entry| row_for(index, entry, presentations))
}

fn row_for(
    index: &LocationIndex,
    entry: &LocationEntry,
    presentations: &PresentationTable,
) -> Option<VfsRow> {
    let access_class = entry.access_class?;
    let asserted_by = entry.asserted_by?;
    let asserted_generation = entry.asserted_generation?;
    let presentation = presentations
        .get(entry)
        .filter(|presentation| presentation.snapshot_id == asserted_by)
        .cloned()
        .unwrap_or_else(|| locator_presentation(asserted_by, entry));
    Some(VfsRow {
        namespace: index.namespace_id().to_owned(),
        tenant_scope: index.tenant_scope().to_owned(),
        content_id: entry.content_id.to_string(),
        locator: entry.locator.to_tagged_string(),
        locator_type: entry.locator.kind().tag().to_owned(),
        display_path: presentation.display_path,
        filename: presentation.filename,
        host: presentation.host,
        produced_by: presentation.produced_by,
        archive_member: presentation
            .archive_member
            .as_ref()
            .map(|member| vfs_location::canonical_json(&member.to_json())),
        observed_at: entry.observed_at,
        access_class,
        state: entry.state,
        occurrence_ref: entry.occurrence_ref.clone(),
        source_version_ref: entry.source_version_ref.clone(),
        signer: entry.signer.clone(),
        metadata_artifact_id: presentation.metadata_artifact_id,
        sidecar_ref: asserted_by.content_id().to_string(),
        asserted_generation,
        tombstone_ref: entry
            .tombstoned_by
            .map(|tombstone| tombstone.content_id().to_string()),
    })
}

/// The §5 derivations from the locator alone, for an entry whose
/// asserting snapshot left no presentation in the table.
fn locator_presentation(snapshot_id: SnapshotId, entry: &LocationEntry) -> Presentation {
    let display_path = vfs_location::default_display_path(&entry.locator);
    Presentation {
        snapshot_id,
        filename: display_path
            .as_deref()
            .and_then(vfs_location::derive_filename),
        display_path,
        host: vfs_location::derive_host(&entry.locator),
        produced_by: None,
        archive_member: None,
        metadata_artifact_id: None,
    }
}

/// The projection's row count and digest (H2 §4.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectionSummary {
    /// Number of rows, deleted rows included.
    pub rows: usize,
    /// `"sha256:" + hex` of the canonical JSON array of rows sorted
    /// by primary key.
    pub digest: String,
}

/// The digest of a projection: the SHA-256 of the canonical JSON
/// array of `rows` sorted by primary key, whatever order they come
/// in.
#[must_use]
pub fn projection_digest(rows: &[VfsRow]) -> ProjectionSummary {
    let mut sorted: Vec<&VfsRow> = rows.iter().collect();
    sorted.sort_by(|a, b| a.primary_key().cmp(&b.primary_key()));
    let array = Json::Array(sorted.iter().map(|row| row.to_json()).collect());
    ProjectionSummary {
        rows: rows.len(),
        digest: vfs_location::artifact_id(&array),
    }
}

/// The exclusive upper bound of a path-prefix range (H2 §3).
///
/// It is the prefix with its last code point replaced by the next
/// one. A trailing U+10FFFF has no successor, so it is dropped and the step
/// repeats; a prefix made only of U+10FFFF (or empty) has no upper
/// bound and gives `None`. The surrogate block is skipped, since no
/// string holds a surrogate.
#[must_use]
pub fn prefix_successor(prefix: &str) -> Option<String> {
    let mut chars: Vec<char> = prefix.chars().collect();
    while let Some(last) = chars.pop() {
        let next = match u32::from(last) + 1 {
            0xD800 => Some('\u{E000}'),
            code => char::from_u32(code),
        };
        if let Some(next) = next {
            chars.push(next);
            return Some(chars.into_iter().collect());
        }
    }
    None
}

/// Whether `path` lies in the half-open range `[prefix,
/// prefix_successor(prefix))`, which is exactly the paths starting
/// with `prefix` under byte (`BINARY`) order.
#[must_use]
pub fn in_prefix_range(path: &str, prefix: &str) -> bool {
    path >= prefix && prefix_successor(prefix).is_none_or(|upper| path < upper.as_str())
}

/// The caller's read scope for the §3 lookups: the scope it is
/// authorized for and the access classes it may see.
#[derive(Debug, Clone, Copy)]
pub struct ReadScope<'a> {
    /// The caller's namespace.
    pub namespace: &'a str,
    /// The caller's tenant scope.
    pub tenant_scope: &'a str,
    /// The access classes the caller may see.
    pub visible: &'a [AccessClass],
}

impl ReadScope<'_> {
    /// The rows this caller may see at all: its scope, a visible
    /// access class, and not deleted. Every lookup filters this first,
    /// before any limit or count.
    fn readable(self, rows: &[VfsRow]) -> Vec<&VfsRow> {
        rows.iter()
            .filter(|row| {
                row.namespace == self.namespace
                    && row.tenant_scope == self.tenant_scope
                    && self.visible.contains(&row.access_class)
                    && row.state != LocationState::Deleted
            })
            .collect()
    }

    /// Rows holding `content_id` (its text form), in primary-key
    /// order.
    #[must_use]
    pub fn by_content<'r>(self, rows: &'r [VfsRow], content_id: &str) -> Vec<&'r VfsRow> {
        sorted_by_key(
            self.readable(rows)
                .into_iter()
                .filter(|row| row.content_id == content_id)
                .collect(),
        )
    }

    /// Rows whose `filename` equals `filename` byte for byte.
    #[must_use]
    pub fn by_filename<'r>(self, rows: &'r [VfsRow], filename: &str) -> Vec<&'r VfsRow> {
        sorted_by_key(
            self.readable(rows)
                .into_iter()
                .filter(|row| row.filename.as_deref() == Some(filename))
                .collect(),
        )
    }

    /// Rows whose `host` equals `host` byte for byte.
    #[must_use]
    pub fn by_host<'r>(self, rows: &'r [VfsRow], host: &str) -> Vec<&'r VfsRow> {
        sorted_by_key(
            self.readable(rows)
                .into_iter()
                .filter(|row| row.host == host)
                .collect(),
        )
    }

    /// Rows whose `display_path` starts with `prefix`, as the
    /// half-open range of [`in_prefix_range`], ordered by
    /// `(display_path, content_id, locator)` and cut at `limit`.
    #[must_use]
    pub fn by_path_prefix<'r>(
        self,
        rows: &'r [VfsRow],
        prefix: &str,
        limit: usize,
    ) -> Vec<&'r VfsRow> {
        let mut found: Vec<&VfsRow> = self
            .readable(rows)
            .into_iter()
            .filter(|row| {
                row.display_path
                    .as_deref()
                    .is_some_and(|path| in_prefix_range(path, prefix))
            })
            .collect();
        found.sort_by(|a, b| {
            (&a.display_path, &a.content_id, &a.locator).cmp(&(
                &b.display_path,
                &b.content_id,
                &b.locator,
            ))
        });
        found.truncate(limit);
        found
    }
}

fn sorted_by_key(mut rows: Vec<&VfsRow>) -> Vec<&VfsRow> {
    rows.sort_by(|a, b| a.primary_key().cmp(&b.primary_key()));
    rows
}
