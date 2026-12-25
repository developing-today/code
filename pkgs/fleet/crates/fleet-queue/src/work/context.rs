//! Versioned hydration manifest and result envelope — HYD-01
//! (developing-today/code#9458, slice of #9207, program #9196).
//!
//! This module is the offline manifest slice of the PM orchestration
//! design: the frozen `fleet.context-manifest/v1` shape of the HYD-01
//! record
//! (`doc/2026-11-25T18-52-28Z_design_hyd01_versioned_manifest_result_envelope/`,
//! §3), per-source completeness and the derived generation status
//! (§4), the hydration result envelope and its typed read errors
//! (§5), and the manifest's view of the generation lifecycle (§6). It
//! is pure types and validation: no I/O, no queue, no state — a
//! rejection is a typed error that mutates nothing.
//!
//! Wire rules (from `../architecture.md` via `contracts.rs`): field
//! names are snake_case; work identity is the `(authority_id,
//! work_id)` string pair ([`WorkRef`]); unsafe integers that act as
//! versions are canonical decimal strings; the manifest digest omits
//! only `integrity.manifest_digest` before RFC 8785 canonicalization,
//! hashes ASCII(domain) + one NUL byte + canonical UTF-8, and emits
//! `sha256:` plus lowercase hex. Hashing a manifest including its own
//! digest is not the contract.
//!
//! The honesty rule is mechanical here: a generation's `status` is
//! derived from its sources, never independently asserted. A
//! manifest that calls itself `complete` while any required source is
//! missing, not complete, or bound to a different PR head than its
//! siblings is rejected.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::contracts::{
    ContractError, DIGEST_DOMAIN_CONTEXT_MANIFEST, ResultError, WorkRef, digest,
    is_canonical_decimal, is_digest_string,
};

/// HYD-03 (#9460): immutable generations and atomic publication of
/// the current pointer, over the §6 storage contract.
pub mod publication;

/// Wire schema identifier of the hydration manifest.
pub const CONTEXT_MANIFEST_SCHEMA_VERSION: &str = "fleet.context-manifest/v1";

/// Longest artifact path the manifest accepts, in bytes.
pub const MAX_ARTIFACT_PATH_BYTES: usize = 512;

fn invalid(detail: impl Into<String>) -> ContractError {
    ContractError::InvalidSchema {
        detail: detail.into(),
    }
}

fn require_non_empty(field: &str, value: &str) -> Result<(), ContractError> {
    if value.is_empty() {
        Err(invalid(format!("{field} must not be empty")))
    } else {
        Ok(())
    }
}

/// Whether `path` is a safe bundle-relative artifact path: non-empty,
/// at most [`MAX_ARTIFACT_PATH_BYTES`], forward slashes only, no
/// leading slash, no empty, `.` or `..` segment, no NUL, no
/// backslash, and no `:` (which would admit a drive letter or a URL
/// scheme). A manifest names files inside its own bundle and nothing
/// else.
pub fn is_bundle_relative_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= MAX_ARTIFACT_PATH_BYTES
        && !path.contains(['\\', '\0', ':'])
        && path
            .split('/')
            .all(|segment| !segment.is_empty() && segment != "." && segment != "..")
}

fn require_bundle_path(field: &str, path: &str) -> Result<(), ContractError> {
    if is_bundle_relative_path(path) {
        Ok(())
    } else {
        Err(invalid(format!(
            "{field} is not a bundle-relative path: {path:?}"
        )))
    }
}

fn require_wire_digest(field: &str, value: &str) -> Result<(), ContractError> {
    if is_digest_string(value) {
        Ok(())
    } else {
        Err(invalid(format!("{field} is not a wire digest: {value:?}")))
    }
}

/// Aggregate manifest status (§4). Derived from the sources, never
/// asserted on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ManifestStatus {
    Complete,
    Partial,
    Failed,
}

impl ManifestStatus {
    /// The wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            ManifestStatus::Complete => "complete",
            ManifestStatus::Partial => "partial",
            ManifestStatus::Failed => "failed",
        }
    }
}

/// Per-source completeness status (§4). `not_applicable` is for
/// optional resources only; a required source may never carry it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceStatus {
    Complete,
    Partial,
    Unavailable,
    Forbidden,
    NotFound,
    Truncated,
    NotApplicable,
}

impl SourceStatus {
    /// The wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            SourceStatus::Complete => "complete",
            SourceStatus::Partial => "partial",
            SourceStatus::Unavailable => "unavailable",
            SourceStatus::Forbidden => "forbidden",
            SourceStatus::NotFound => "not_found",
            SourceStatus::Truncated => "truncated",
            SourceStatus::NotApplicable => "not_applicable",
        }
    }

    /// Statuses under which nothing was retrieved, so the entry must
    /// say why in `error`.
    fn is_absent(self) -> bool {
        matches!(
            self,
            SourceStatus::Unavailable | SourceStatus::Forbidden | SourceStatus::NotFound
        )
    }

    /// Statuses under which some remote data was read, so a
    /// PR-derived entry must bind to the PR head it read.
    fn read_remote_data(self) -> bool {
        matches!(
            self,
            SourceStatus::Complete | SourceStatus::Partial | SourceStatus::Truncated
        )
    }
}

/// One stored artifact reference: exact bytes, by hash and length.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactRef {
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
}

impl ArtifactRef {
    fn validate(&self) -> Result<(), ContractError> {
        require_bundle_path("artifact_ref.path", &self.path)?;
        require_wire_digest("artifact_ref.sha256", &self.sha256)
    }
}

/// The summary's location in the bundle. `summary.md` is navigation,
/// never evidence of completeness by itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SummaryRef {
    pub path: String,
    pub sha256: String,
}

impl SummaryRef {
    fn validate(&self) -> Result<(), ContractError> {
        require_bundle_path("summary_ref.path", &self.path)?;
        require_wire_digest("summary_ref.sha256", &self.sha256)
    }
}

/// The queue and lifecycle versions the bundle was hydrated against.
/// A bundle is evidence about this pinned state, not about whatever
/// the queue holds when it is read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourcePin {
    pub queue_version: String,
    pub lifecycle_version: String,
}

impl SourcePin {
    fn validate(&self) -> Result<(), ContractError> {
        for (field, value) in [
            ("source_pin.queue_version", &self.queue_version),
            ("source_pin.lifecycle_version", &self.lifecycle_version),
        ] {
            if !is_canonical_decimal(value) {
                return Err(invalid(format!(
                    "{field} is not a canonical decimal string: {value:?}"
                )));
            }
        }
        Ok(())
    }
}

/// The remote version a source entry read. PR-derived entries carry
/// the one captured `head_sha`; `etag` is whatever the endpoint
/// offered.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteVersion {
    #[serde(default)]
    pub head_sha: Option<String>,
    #[serde(default)]
    pub etag: Option<String>,
}

/// The pull request a source reference belongs to, as
/// `<prefix>/pulls/<n>`, or `None` for a source that is not
/// PR-derived. Every source under one PR shares the key, whatever
/// follows the number (`/files`, `/reviews`, ...).
pub fn pull_request_key(source_ref: &str) -> Option<&str> {
    let start = source_ref.find("/pulls/")? + "/pulls/".len();
    let digits = source_ref[start..]
        .bytes()
        .take_while(u8::is_ascii_digit)
        .count();
    if digits == 0 {
        return None;
    }
    let end = start + digits;
    match source_ref.as_bytes().get(end) {
        None | Some(b'/') => Some(&source_ref[..end]),
        Some(_) => None,
    }
}

/// One hydrated source entry (§3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceEntry {
    pub source_ref: String,
    pub endpoint: String,
    pub api_version: String,
    pub query_fingerprint: String,
    pub status: SourceStatus,
    pub fetched_at: String,
    #[serde(default)]
    pub source_updated_at: Option<String>,
    #[serde(default)]
    pub remote_version: RemoteVersion,
    pub pages_fetched: u64,
    pub records_seen: u64,
    pub records_persisted: u64,
    #[serde(default)]
    pub truncation_reason: Option<String>,
    #[serde(default)]
    pub artifact_refs: Vec<ArtifactRef>,
    #[serde(default)]
    pub error: Option<ResultError>,
}

impl SourceEntry {
    /// The `(source_ref, endpoint)` pair that names this source.
    pub fn key(&self) -> (&str, &str) {
        (&self.source_ref, &self.endpoint)
    }

    fn validate(&self) -> Result<(), ContractError> {
        require_non_empty("source_ref", &self.source_ref)?;
        require_non_empty("endpoint", &self.endpoint)?;
        require_non_empty("api_version", &self.api_version)?;
        require_non_empty("query_fingerprint", &self.query_fingerprint)?;
        require_non_empty("fetched_at", &self.fetched_at)?;
        let name = format!("{} {}", self.source_ref, self.endpoint);
        if self.records_persisted > self.records_seen {
            return Err(invalid(format!(
                "{name}: records_persisted exceeds records_seen"
            )));
        }
        match self.status {
            SourceStatus::Complete => {
                if self.records_persisted != self.records_seen {
                    return Err(invalid(format!(
                        "{name}: complete but not every record seen was persisted"
                    )));
                }
                if self.truncation_reason.is_some() {
                    return Err(invalid(format!(
                        "{name}: complete but carries a truncation_reason"
                    )));
                }
                if self.error.is_some() {
                    return Err(invalid(format!("{name}: complete but carries an error")));
                }
            }
            SourceStatus::Truncated => {
                if self.truncation_reason.as_deref().is_none_or(str::is_empty) {
                    return Err(invalid(format!(
                        "{name}: truncated without a truncation_reason"
                    )));
                }
            }
            status if status.is_absent() && self.error.is_none() => {
                return Err(invalid(format!(
                    "{name}: {} without an error saying why",
                    status.as_str()
                )));
            }
            _ => {}
        }
        if self.status.read_remote_data()
            && pull_request_key(&self.source_ref).is_some()
            && self
                .remote_version
                .head_sha
                .as_deref()
                .is_none_or(str::is_empty)
        {
            return Err(invalid(format!(
                "{name}: PR-derived source read data without binding a head_sha"
            )));
        }
        for artifact in &self.artifact_refs {
            artifact.validate()?;
        }
        Ok(())
    }
}

/// A source the caller's endpoint policy requires for a complete
/// bundle. The frozen manifest does not list its own requirements;
/// the reader supplies them, so a writer cannot drop a required
/// source and still claim completeness.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct RequiredSource {
    pub source_ref: String,
    pub endpoint: String,
}

impl RequiredSource {
    /// Name a required `(source_ref, endpoint)` pair.
    pub fn new(source_ref: impl Into<String>, endpoint: impl Into<String>) -> Self {
        RequiredSource {
            source_ref: source_ref.into(),
            endpoint: endpoint.into(),
        }
    }
}

/// Manifest integrity block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestIntegrity {
    pub algorithm: String,
    pub manifest_digest: String,
}

/// Versioned hydration manifest (`fleet.context-manifest/v1`, §3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContextManifest {
    pub schema_version: String,
    pub work: WorkRef,
    pub generation_id: String,
    pub created_at: String,
    pub status: ManifestStatus,
    pub source_pin: SourcePin,
    pub sources: Vec<SourceEntry>,
    #[serde(default)]
    pub summary_ref: Option<SummaryRef>,
    #[serde(default)]
    pub previous_generation: Option<String>,
    pub integrity: ManifestIntegrity,
}

impl ContextManifest {
    /// Validate shapes and self-consistency, treating every listed
    /// source as required (`not_applicable` entries are satisfied).
    /// Use [`ContextManifest::validate_against`] when the endpoint
    /// policy's required set is known, which also catches a required
    /// source missing from `sources`.
    pub fn validate(&self) -> Result<(), ContractError> {
        self.validate_shapes()?;
        let derived = self.listed_status();
        self.check_declared(derived)
    }

    /// Validate against the caller's required-source set: every
    /// required source must be listed and may not be
    /// `not_applicable`; a required source missing from `sources`
    /// derives `partial`.
    pub fn validate_against(&self, required: &[RequiredSource]) -> Result<(), ContractError> {
        self.validate_shapes()?;
        let derived = self.derive_status(required)?;
        self.check_declared(derived)
    }

    /// The generation status the sources support under the given
    /// required set (§4). Never `failed`: a failed generation is a
    /// fact about publication, not about sources.
    pub fn derive_status(
        &self,
        required: &[RequiredSource],
    ) -> Result<ManifestStatus, ContractError> {
        let mut status = self.listed_status();
        for need in required {
            match self
                .sources
                .iter()
                .find(|s| s.key() == (need.source_ref.as_str(), need.endpoint.as_str()))
            {
                None => status = ManifestStatus::Partial,
                Some(entry) if entry.status == SourceStatus::NotApplicable => {
                    return Err(invalid(format!(
                        "required source {} {} is marked not_applicable",
                        need.source_ref, need.endpoint
                    )));
                }
                Some(_) => {}
            }
        }
        Ok(status)
    }

    /// Status derived from the listed sources alone: `complete` only
    /// when there is at least one source, every source is `complete`
    /// or `not_applicable`, and no PR has sources bound to two
    /// different heads.
    fn listed_status(&self) -> ManifestStatus {
        let every_source_complete = !self.sources.is_empty()
            && self.sources.iter().all(|s| {
                matches!(
                    s.status,
                    SourceStatus::Complete | SourceStatus::NotApplicable
                )
            });
        if every_source_complete && self.heads_by_pull_request().values().all(|h| h.len() == 1) {
            ManifestStatus::Complete
        } else {
            ManifestStatus::Partial
        }
    }

    /// Every distinct head each PR's data-bearing sources were read
    /// at.
    fn heads_by_pull_request(&self) -> BTreeMap<&str, BTreeSet<&str>> {
        let mut heads: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for source in &self.sources {
            if !source.status.read_remote_data() {
                continue;
            }
            if let (Some(pr), Some(head)) = (
                pull_request_key(&source.source_ref),
                source.remote_version.head_sha.as_deref(),
            ) {
                heads.entry(pr).or_default().insert(head);
            }
        }
        heads
    }

    fn check_declared(&self, derived: ManifestStatus) -> Result<(), ContractError> {
        match (self.status, derived) {
            (ManifestStatus::Complete, ManifestStatus::Complete) => Ok(()),
            (ManifestStatus::Complete, _) => Err(invalid(
                "status is complete but a required source is missing, not complete, or read at a different PR head",
            )),
            (ManifestStatus::Partial, ManifestStatus::Complete) => Err(invalid(
                "status is partial but every required source is complete",
            )),
            _ => Ok(()),
        }
    }

    fn validate_shapes(&self) -> Result<(), ContractError> {
        if self.schema_version != CONTEXT_MANIFEST_SCHEMA_VERSION {
            return Err(ContractError::UnsupportedVersion {
                schema_version: self.schema_version.clone(),
            });
        }
        self.work.validate()?;
        require_non_empty("generation_id", &self.generation_id)?;
        require_non_empty("created_at", &self.created_at)?;
        self.source_pin.validate()?;
        if let Some(previous) = &self.previous_generation {
            require_non_empty("previous_generation", previous)?;
            if previous == &self.generation_id {
                return Err(invalid("previous_generation names this generation"));
            }
        }
        if let Some(summary) = &self.summary_ref {
            summary.validate()?;
        }
        if self.integrity.algorithm != "sha256" {
            return Err(invalid(format!(
                "integrity.algorithm must be sha256, got {:?}",
                self.integrity.algorithm
            )));
        }
        require_wire_digest("integrity.manifest_digest", &self.integrity.manifest_digest)?;
        let mut seen = BTreeSet::new();
        for source in &self.sources {
            source.validate()?;
            if !seen.insert(source.key()) {
                return Err(invalid(format!(
                    "duplicate source entry: {} {}",
                    source.source_ref, source.endpoint
                )));
            }
        }
        // Two complete sources for one PR at different heads would
        // combine an old diff with new head metadata.
        let mut complete_heads: BTreeMap<&str, &str> = BTreeMap::new();
        for source in &self.sources {
            if source.status != SourceStatus::Complete {
                continue;
            }
            if let (Some(pr), Some(head)) = (
                pull_request_key(&source.source_ref),
                source.remote_version.head_sha.as_deref(),
            ) {
                if let Some(other) = complete_heads.insert(pr, head) {
                    if other != head {
                        return Err(invalid(format!(
                            "complete sources for {pr} were read at two heads ({other}, {head})"
                        )));
                    }
                }
            }
        }
        Ok(())
    }

    /// Canonical JSON of the manifest with `integrity.manifest_digest`
    /// omitted — the exact bytes the digest covers.
    fn digest_dto(&self) -> Result<Value, ContractError> {
        let mut value = serde_json::to_value(self)
            .map_err(|err| invalid(format!("manifest is not JSON-serializable: {err}")))?;
        if let Some(integrity) = value.get_mut("integrity") {
            if let Some(map) = integrity.as_object_mut() {
                map.remove("manifest_digest");
            }
        }
        Ok(value)
    }

    /// Compute the manifest digest under `fleet.context-manifest/v1`.
    pub fn compute_digest(&self) -> Result<String, ContractError> {
        digest(DIGEST_DOMAIN_CONTEXT_MANIFEST, &self.digest_dto()?)
    }

    /// Verify `integrity.manifest_digest` matches the recomputed digest.
    pub fn verify_digest(&self) -> Result<(), ContractError> {
        let expected = self.compute_digest()?;
        if expected == self.integrity.manifest_digest {
            Ok(())
        } else {
            Err(invalid(format!(
                "manifest digest mismatch: expected {expected}, got {}",
                self.integrity.manifest_digest
            )))
        }
    }

    /// Parse JSON text and validate (schema version, shapes,
    /// completeness aggregation). Digest verification is a separate
    /// [`ContextManifest::verify_digest`] step so framing errors and
    /// digest mismatches stay distinct. Read and repair paths should
    /// use [`read_manifest`], which does both and returns a typed
    /// [`ManifestReadError`].
    pub fn from_json(text: &str) -> Result<Self, ContractError> {
        let value: Value = serde_json::from_str(text)
            .map_err(|err| invalid(format!("manifest is not JSON: {err}")))?;
        check_schema_version(&value)?;
        let manifest: Self = serde_json::from_value(value).map_err(|err| {
            invalid(format!(
                "manifest does not match {CONTEXT_MANIFEST_SCHEMA_VERSION}: {err}"
            ))
        })?;
        manifest.validate()?;
        Ok(manifest)
    }

    /// Serialize to JSON text.
    pub fn to_json(&self) -> Result<String, ContractError> {
        serde_json::to_string(self)
            .map_err(|err| invalid(format!("manifest is not JSON-serializable: {err}")))
    }
}

/// Reject an unknown `schema_version` before the body is decoded, so a
/// newer manifest is reported as a version the reader does not know,
/// not as a malformed v1 manifest.
fn check_schema_version(value: &Value) -> Result<(), ContractError> {
    match value.get("schema_version").and_then(Value::as_str) {
        Some(CONTEXT_MANIFEST_SCHEMA_VERSION) => Ok(()),
        Some(other) => Err(ContractError::UnsupportedVersion {
            schema_version: other.to_string(),
        }),
        None => Err(invalid("manifest has no string schema_version")),
    }
}

/// Typed errors for a presented manifest on a read or repair path
/// (§5): the conditions under which no per-source statement is
/// possible. Each is matchable by kind and by [`ManifestReadError::code`];
/// none is ever coerced to `complete` or to v1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManifestReadError {
    /// The manifest names a `schema_version` this reader does not
    /// know.
    UnsupportedVersion { schema_version: String },
    /// The manifest digest is malformed or does not match its bytes,
    /// or an artifact hash is not a wire digest.
    InvalidDigest { detail: String },
    /// An artifact or summary path escapes the bundle or is not a
    /// bundle-relative path.
    InvalidPath { detail: String },
    /// The work identity pair does not resolve to a valid reference.
    InvalidWorkIdentity { detail: String },
    /// Anything else that makes the manifest unreadable as v1:
    /// missing fields, bad shapes, or a status its sources do not
    /// support.
    Malformed { detail: String },
}

impl ManifestReadError {
    /// The stable wire error code.
    pub fn code(&self) -> &'static str {
        match self {
            ManifestReadError::UnsupportedVersion { .. } => "unsupported_version",
            ManifestReadError::InvalidDigest { .. } => "invalid_digest",
            ManifestReadError::InvalidPath { .. } => "invalid_path",
            ManifestReadError::InvalidWorkIdentity { .. } => "invalid_work_identity",
            ManifestReadError::Malformed { .. } => "invalid_schema",
        }
    }

    fn from_contract(error: ContractError) -> Self {
        match error {
            ContractError::UnsupportedVersion { schema_version } => {
                ManifestReadError::UnsupportedVersion { schema_version }
            }
            other => ManifestReadError::Malformed {
                detail: other.to_string(),
            },
        }
    }
}

impl fmt::Display for ManifestReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ManifestReadError::UnsupportedVersion { schema_version } => {
                write!(f, "unsupported_version: {schema_version}")
            }
            ManifestReadError::InvalidDigest { detail }
            | ManifestReadError::InvalidPath { detail }
            | ManifestReadError::InvalidWorkIdentity { detail }
            | ManifestReadError::Malformed { detail } => write!(f, "{}: {detail}", self.code()),
        }
    }
}

impl std::error::Error for ManifestReadError {}

/// Read a presented manifest: version first, then shape, work
/// identity, paths, digests, and the completeness aggregation. When
/// the endpoint policy's required set is known, pass it so a required
/// source missing from `sources` is caught; pass an empty slice to
/// check self-consistency only.
pub fn read_manifest(
    text: &str,
    required: &[RequiredSource],
) -> Result<ContextManifest, ManifestReadError> {
    let value: Value = serde_json::from_str(text).map_err(|err| ManifestReadError::Malformed {
        detail: format!("manifest is not JSON: {err}"),
    })?;
    check_schema_version(&value).map_err(ManifestReadError::from_contract)?;
    let manifest: ContextManifest =
        serde_json::from_value(value).map_err(|err| ManifestReadError::Malformed {
            detail: format!("manifest does not match {CONTEXT_MANIFEST_SCHEMA_VERSION}: {err}"),
        })?;
    manifest
        .work
        .validate()
        .map_err(|err| ManifestReadError::InvalidWorkIdentity {
            detail: err.to_string(),
        })?;
    let summary_path = manifest
        .summary_ref
        .iter()
        .map(|s| ("summary_ref.path", &s.path));
    let artifact_paths = manifest
        .sources
        .iter()
        .flat_map(|s| &s.artifact_refs)
        .map(|a| ("artifact_ref.path", &a.path));
    for (field, path) in summary_path.chain(artifact_paths) {
        require_bundle_path(field, path).map_err(|err| ManifestReadError::InvalidPath {
            detail: err.to_string(),
        })?;
    }
    let summary_hash = manifest
        .summary_ref
        .iter()
        .map(|s| ("summary_ref.sha256", &s.sha256));
    let artifact_hashes = manifest
        .sources
        .iter()
        .flat_map(|s| &s.artifact_refs)
        .map(|a| ("artifact_ref.sha256", &a.sha256));
    let manifest_digest = std::iter::once((
        "integrity.manifest_digest",
        &manifest.integrity.manifest_digest,
    ));
    for (field, value) in summary_hash.chain(artifact_hashes).chain(manifest_digest) {
        require_wire_digest(field, value).map_err(|err| ManifestReadError::InvalidDigest {
            detail: err.to_string(),
        })?;
    }
    manifest
        .validate_against(required)
        .map_err(ManifestReadError::from_contract)?;
    manifest
        .verify_digest()
        .map_err(|err| ManifestReadError::InvalidDigest {
            detail: err.to_string(),
        })?;
    Ok(manifest)
}

/// Which manifest file a result describes: its bundle path and the
/// hash of its exact bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestRef {
    pub path: String,
    pub sha256: String,
}

impl ManifestRef {
    fn validate(&self) -> Result<(), ContractError> {
        require_bundle_path("manifest_ref.path", &self.path)?;
        require_wire_digest("manifest_ref.sha256", &self.sha256)
    }
}

/// The hydrate/refresh result (§5): the generation status of §4
/// verbatim and the per-source list verbatim, so the caller's view
/// and the persisted manifest are one fact. A `failed` result names
/// the still-current prior generation, or none.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HydrationResult {
    pub status: ManifestStatus,
    #[serde(default)]
    pub generation_id: Option<String>,
    #[serde(default)]
    pub manifest_ref: Option<ManifestRef>,
    pub sources: Vec<SourceEntry>,
}

impl HydrationResult {
    /// The result for a published generation: the manifest must
    /// validate and verify, and must not be `failed`.
    pub fn published(
        manifest: &ContextManifest,
        manifest_ref: ManifestRef,
    ) -> Result<Self, ContractError> {
        manifest.validate()?;
        manifest.verify_digest()?;
        if manifest.status == ManifestStatus::Failed {
            return Err(invalid("a failed generation is never published"));
        }
        let result = HydrationResult {
            status: manifest.status,
            generation_id: Some(manifest.generation_id.clone()),
            manifest_ref: Some(manifest_ref),
            sources: manifest.sources.clone(),
        };
        result.validate()?;
        Ok(result)
    }

    /// The result for a refresh that could not publish: status
    /// `failed`, naming the prior generation that stays current (if
    /// any) and reporting what each source attempt found.
    pub fn failed(
        prior: Option<(&ContextManifest, ManifestRef)>,
        sources: Vec<SourceEntry>,
    ) -> Result<Self, ContractError> {
        let (generation_id, manifest_ref) = match prior {
            Some((manifest, manifest_ref)) => {
                manifest.validate()?;
                (Some(manifest.generation_id.clone()), Some(manifest_ref))
            }
            None => (None, None),
        };
        let result = HydrationResult {
            status: ManifestStatus::Failed,
            generation_id,
            manifest_ref,
            sources,
        };
        result.validate()?;
        Ok(result)
    }

    /// Validate the envelope: a published status names its
    /// generation and manifest; a failed one names both or neither;
    /// every source entry is well formed.
    pub fn validate(&self) -> Result<(), ContractError> {
        if let Some(generation) = &self.generation_id {
            require_non_empty("generation_id", generation)?;
        }
        if let Some(manifest_ref) = &self.manifest_ref {
            manifest_ref.validate()?;
        }
        match (self.status, &self.generation_id, &self.manifest_ref) {
            (ManifestStatus::Failed, None, None) | (_, Some(_), Some(_)) => {}
            (ManifestStatus::Failed, _, _) => {
                return Err(invalid(
                    "a failed result names both the prior generation and its manifest, or neither",
                ));
            }
            (status, _, _) => {
                return Err(invalid(format!(
                    "a {} result must name its generation and manifest",
                    status.as_str()
                )));
            }
        }
        for source in &self.sources {
            source.validate()?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const HEAD_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const HEAD_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const PR: &str = "github://owner/repo/pulls/231";

    fn wire_digest(fill: char) -> String {
        format!("sha256:{}", fill.to_string().repeat(64))
    }

    fn fixture_artifact() -> ArtifactRef {
        ArtifactRef {
            path: "pull_requests.json".to_string(),
            sha256: wire_digest('a'),
            bytes: 123,
        }
    }

    fn source(source_ref: &str, endpoint: &str, status: SourceStatus) -> SourceEntry {
        let mut entry = SourceEntry {
            source_ref: source_ref.to_string(),
            endpoint: endpoint.to_string(),
            api_version: "2022-11-28".to_string(),
            query_fingerprint: wire_digest('f'),
            status,
            fetched_at: "2026-12-02T00:00:00Z".to_string(),
            source_updated_at: Some("2026-12-01T00:00:00Z".to_string()),
            remote_version: RemoteVersion {
                head_sha: pull_request_key(source_ref).map(|_| HEAD_A.to_string()),
                etag: Some("\"etag-1\"".to_string()),
            },
            pages_fetched: 1,
            records_seen: 1,
            records_persisted: 1,
            truncation_reason: None,
            artifact_refs: vec![fixture_artifact()],
            error: None,
        };
        match status {
            SourceStatus::Truncated => {
                entry.truncation_reason = Some("page cap reached".to_string());
            }
            s if s.is_absent() => {
                entry.error = Some(ResultError {
                    code: "unavailable".to_string(),
                    message: "endpoint timed out".to_string(),
                });
                entry.records_seen = 0;
                entry.records_persisted = 0;
                entry.artifact_refs.clear();
            }
            _ => {}
        }
        entry
    }

    fn manifest_with(status: ManifestStatus, sources: Vec<SourceEntry>) -> ContextManifest {
        let mut manifest = ContextManifest {
            schema_version: CONTEXT_MANIFEST_SCHEMA_VERSION.to_string(),
            work: WorkRef::new("local", "842").unwrap(),
            generation_id: "g-fixture-2".to_string(),
            created_at: "2026-12-02T00:00:00Z".to_string(),
            status,
            source_pin: SourcePin {
                queue_version: "19".to_string(),
                lifecycle_version: "6".to_string(),
            },
            sources,
            summary_ref: Some(SummaryRef {
                path: "summary.md".to_string(),
                sha256: wire_digest('c'),
            }),
            previous_generation: Some("g-fixture-1".to_string()),
            integrity: ManifestIntegrity {
                algorithm: "sha256".to_string(),
                manifest_digest: wire_digest('0'),
            },
        };
        manifest.integrity.manifest_digest = manifest.compute_digest().unwrap();
        manifest
    }

    fn fixture_manifest(status: ManifestStatus, source_status: SourceStatus) -> ContextManifest {
        manifest_with(
            status,
            vec![source(PR, "pull-request-detail", source_status)],
        )
    }

    fn reseal(manifest: &mut ContextManifest) {
        manifest.integrity.manifest_digest = manifest.compute_digest().unwrap();
    }

    fn required_pr_and_reviews() -> Vec<RequiredSource> {
        vec![
            RequiredSource::new(PR, "pull-request-detail"),
            RequiredSource::new(PR, "reviews"),
        ]
    }

    /// HYD-01 oracle: a missing/unavailable required source can never
    /// be published as `complete`; it aggregates to `partial`.
    #[test]
    fn pmo_hyd_manifest_missing_required_source_is_partial() {
        // Unavailable source claimed complete: rejected.
        let bad = fixture_manifest(ManifestStatus::Complete, SourceStatus::Unavailable);
        assert!(matches!(
            bad.validate(),
            Err(ContractError::InvalidSchema { .. })
        ));

        // Same source reported partial: accepted.
        let partial = fixture_manifest(ManifestStatus::Partial, SourceStatus::Unavailable);
        partial.validate().unwrap();
        partial.verify_digest().unwrap();

        // All sources complete claimed complete: accepted.
        let complete = fixture_manifest(ManifestStatus::Complete, SourceStatus::Complete);
        complete.validate().unwrap();
        complete.verify_digest().unwrap();

        // A required source absent from `sources` derives partial, so
        // a manifest that drops it and claims complete is rejected
        // even though every listed source is complete.
        let required = required_pr_and_reviews();
        assert_eq!(
            complete.derive_status(&required).unwrap(),
            ManifestStatus::Partial
        );
        assert!(complete.validate_against(&required).is_err());
        let honest = fixture_manifest(ManifestStatus::Partial, SourceStatus::Complete);
        honest.validate_against(&required).unwrap();
        assert!(matches!(
            read_manifest(&complete.to_json().unwrap(), &required),
            Err(ManifestReadError::Malformed { .. })
        ));

        // Listing it complete makes the generation complete.
        let whole = manifest_with(
            ManifestStatus::Complete,
            vec![
                source(PR, "pull-request-detail", SourceStatus::Complete),
                source(PR, "reviews", SourceStatus::Complete),
            ],
        );
        whole.validate_against(&required).unwrap();
        read_manifest(&whole.to_json().unwrap(), &required).unwrap();

        // Digest covers the DTO without the digest field itself:
        // recomputing over the full JSON (digest included) differs.
        let full_value = serde_json::to_value(&complete).unwrap();
        let naive = digest(DIGEST_DOMAIN_CONTEXT_MANIFEST, &full_value).unwrap();
        assert_ne!(naive, complete.integrity.manifest_digest);
    }

    /// HYD-01 oracle: unknown schema versions are typed
    /// `UnsupportedVersion`, never coerced; digest framing is
    /// independent of the envelope.
    #[test]
    fn pmo_hyd_manifest_rejects_unknown_schema_version() {
        let mut manifest = fixture_manifest(ManifestStatus::Partial, SourceStatus::Unavailable);
        manifest.schema_version = "fleet.context-manifest/v999".to_string();
        assert!(matches!(
            manifest.validate(),
            Err(ContractError::UnsupportedVersion { .. })
        ));

        // from_json surfaces the same typed rejection.
        let mut value = serde_json::to_value(fixture_manifest(
            ManifestStatus::Partial,
            SourceStatus::Unavailable,
        ))
        .unwrap();
        value["schema_version"] = Value::String("fleet.context-manifest/v999".to_string());
        let text = serde_json::to_string(&value).unwrap();
        assert!(matches!(
            ContextManifest::from_json(&text),
            Err(ContractError::UnsupportedVersion { .. })
        ));

        // A newer manifest with fields v1 does not know is still an
        // unknown version, not a malformed v1 manifest.
        value["new_v2_field"] = Value::Bool(true);
        value.as_object_mut().unwrap().remove("source_pin");
        let text = serde_json::to_string(&value).unwrap();
        let err = read_manifest(&text, &[]).unwrap_err();
        assert_eq!(err.code(), "unsupported_version");
        assert!(matches!(
            err,
            ManifestReadError::UnsupportedVersion { ref schema_version }
                if schema_version == "fleet.context-manifest/v999"
        ));
    }

    #[test]
    fn pmo_hyd_manifest_round_trips_the_frozen_v1_shape() {
        let manifest = manifest_with(
            ManifestStatus::Partial,
            vec![
                source(PR, "pull-request-detail", SourceStatus::Complete),
                source(
                    &format!("{PR}/files"),
                    "pull-request-files",
                    SourceStatus::Truncated,
                ),
                source(
                    "github://owner/repo/issues/842",
                    "issue-detail",
                    SourceStatus::Complete,
                ),
                source(
                    "github://owner/repo/issues/842",
                    "timeline",
                    SourceStatus::Forbidden,
                ),
            ],
        );
        let text = manifest.to_json().unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        for field in [
            "schema_version",
            "work",
            "generation_id",
            "created_at",
            "status",
            "source_pin",
            "sources",
            "summary_ref",
            "previous_generation",
            "integrity",
        ] {
            assert!(value.get(field).is_some(), "manifest field {field} missing");
        }
        for field in [
            "source_ref",
            "endpoint",
            "api_version",
            "query_fingerprint",
            "status",
            "fetched_at",
            "source_updated_at",
            "remote_version",
            "pages_fetched",
            "records_seen",
            "records_persisted",
            "truncation_reason",
            "artifact_refs",
            "error",
        ] {
            assert!(
                value["sources"][0].get(field).is_some(),
                "source field {field} missing"
            );
        }
        assert_eq!(value["work"]["work_id"], Value::String("842".to_string()));
        assert_eq!(value["sources"][3]["status"], "forbidden");
        let back = read_manifest(&text, &[]).unwrap();
        assert_eq!(back, manifest);
    }

    #[test]
    fn pmo_hyd_manifest_rejects_invalid_digest() {
        let mut manifest = fixture_manifest(ManifestStatus::Complete, SourceStatus::Complete);

        // A digest that does not match the bytes.
        manifest.integrity.manifest_digest = wire_digest('e');
        let err = read_manifest(&manifest.to_json().unwrap(), &[]).unwrap_err();
        assert_eq!(err.code(), "invalid_digest");
        assert!(manifest.verify_digest().is_err());

        // A change to any covered field after sealing.
        let mut tampered = fixture_manifest(ManifestStatus::Complete, SourceStatus::Complete);
        tampered.source_pin.queue_version = "20".to_string();
        assert!(matches!(
            read_manifest(&tampered.to_json().unwrap(), &[]),
            Err(ManifestReadError::InvalidDigest { .. })
        ));

        // A digest that is not even a wire digest.
        let mut malformed = fixture_manifest(ManifestStatus::Complete, SourceStatus::Complete);
        malformed.integrity.manifest_digest = "md5:abc".to_string();
        assert!(matches!(
            read_manifest(&malformed.to_json().unwrap(), &[]),
            Err(ManifestReadError::InvalidDigest { .. })
        ));

        // An artifact hash that is not a wire digest.
        let mut artifact = fixture_manifest(ManifestStatus::Complete, SourceStatus::Complete);
        artifact.sources[0].artifact_refs[0].sha256 = "deadbeef".to_string();
        reseal(&mut artifact);
        assert!(matches!(
            read_manifest(&artifact.to_json().unwrap(), &[]),
            Err(ManifestReadError::InvalidDigest { .. })
        ));
    }

    #[test]
    fn pmo_hyd_manifest_rejects_paths_outside_the_bundle() {
        for bad in [
            "",
            "/etc/passwd",
            "../escape.json",
            "diffs/../../escape.patch",
            "diffs//pr-1.patch",
            "./summary.md",
            "C:/windows.json",
            "https://example.invalid/a.json",
            "diffs\\pr-1.patch",
            "nul\0byte",
        ] {
            assert!(!is_bundle_relative_path(bad), "{bad:?} accepted");
            let mut manifest = fixture_manifest(ManifestStatus::Complete, SourceStatus::Complete);
            manifest.sources[0].artifact_refs[0].path = bad.to_string();
            reseal(&mut manifest);
            assert!(manifest.validate().is_err());
            assert!(matches!(
                read_manifest(&manifest.to_json().unwrap(), &[]),
                Err(ManifestReadError::InvalidPath { .. })
            ));
        }
        let long = "a".repeat(MAX_ARTIFACT_PATH_BYTES + 1);
        assert!(!is_bundle_relative_path(&long));
        for good in ["summary.md", "diffs/pr-231.patch", "a.b/c-d_e.json"] {
            assert!(is_bundle_relative_path(good), "{good:?} rejected");
        }
        let mut summary = fixture_manifest(ManifestStatus::Complete, SourceStatus::Complete);
        summary.summary_ref = Some(SummaryRef {
            path: "../summary.md".to_string(),
            sha256: wire_digest('c'),
        });
        reseal(&mut summary);
        assert!(matches!(
            read_manifest(&summary.to_json().unwrap(), &[]),
            Err(ManifestReadError::InvalidPath { .. })
        ));
    }

    #[test]
    fn pmo_hyd_manifest_rejects_invalid_work_identity() {
        let manifest = fixture_manifest(ManifestStatus::Complete, SourceStatus::Complete);
        let mut value = serde_json::to_value(&manifest).unwrap();
        value["work"]["work_id"] = Value::String("0842".to_string());
        let err = read_manifest(&serde_json::to_string(&value).unwrap(), &[]).unwrap_err();
        assert_eq!(err.code(), "invalid_work_identity");
    }

    #[test]
    fn pmo_hyd_manifest_source_entries_state_their_own_honesty() {
        // Complete with records left unpersisted.
        let mut lossy = source(PR, "pull-request-detail", SourceStatus::Complete);
        lossy.records_seen = 3;
        lossy.records_persisted = 2;
        assert!(lossy.validate().is_err());

        // Complete with a truncation reason or an error.
        let mut truncated_complete = source(PR, "pull-request-detail", SourceStatus::Complete);
        truncated_complete.truncation_reason = Some("cap".to_string());
        assert!(truncated_complete.validate().is_err());
        let mut errored_complete = source(PR, "pull-request-detail", SourceStatus::Complete);
        errored_complete.error = Some(ResultError {
            code: "x".to_string(),
            message: "y".to_string(),
        });
        assert!(errored_complete.validate().is_err());

        // Truncated with no reason.
        let mut silent_truncation = source(PR, "files", SourceStatus::Truncated);
        silent_truncation.truncation_reason = None;
        assert!(silent_truncation.validate().is_err());

        // Missing data with no error saying why.
        for status in [
            SourceStatus::Unavailable,
            SourceStatus::Forbidden,
            SourceStatus::NotFound,
        ] {
            let mut silent = source(PR, "reviews", status);
            silent.error = None;
            assert!(silent.validate().is_err(), "{} accepted", status.as_str());
        }

        // More persisted than seen.
        let mut inflated = source(PR, "reviews", SourceStatus::Partial);
        inflated.records_seen = 1;
        inflated.records_persisted = 2;
        assert!(inflated.validate().is_err());

        // Duplicate source entries.
        let dup = manifest_with(
            ManifestStatus::Complete,
            vec![
                source(PR, "pull-request-detail", SourceStatus::Complete),
                source(PR, "pull-request-detail", SourceStatus::Complete),
            ],
        );
        assert!(dup.validate().is_err());

        // A complete manifest with no sources says nothing.
        let empty = manifest_with(ManifestStatus::Complete, vec![]);
        assert!(empty.validate().is_err());
    }

    #[test]
    fn pmo_hyd_manifest_binds_one_head_per_pull_request() {
        assert_eq!(pull_request_key(PR), Some(PR));
        assert_eq!(pull_request_key(&format!("{PR}/files")), Some(PR));
        assert_eq!(pull_request_key("github://owner/repo/pulls/231x"), None);
        assert_eq!(pull_request_key("github://owner/repo/issues/231"), None);

        // A PR-derived source that read data must name its head.
        let mut headless = source(PR, "pull-request-detail", SourceStatus::Complete);
        headless.remote_version.head_sha = None;
        assert!(headless.validate().is_err());

        // The head moved between the detail and the diff: the old
        // diff and the new head may not be combined as complete.
        let mut moved = source(
            &format!("{PR}/files"),
            "pull-request-files",
            SourceStatus::Complete,
        );
        moved.remote_version.head_sha = Some(HEAD_B.to_string());
        let mixed = manifest_with(
            ManifestStatus::Complete,
            vec![
                source(PR, "pull-request-detail", SourceStatus::Complete),
                moved.clone(),
            ],
        );
        assert!(mixed.validate().is_err());

        // Marking the stale-head source partial is the honest record.
        moved.status = SourceStatus::Partial;
        let honest = manifest_with(
            ManifestStatus::Partial,
            vec![
                source(PR, "pull-request-detail", SourceStatus::Complete),
                moved,
            ],
        );
        honest.validate().unwrap();
        assert_eq!(honest.derive_status(&[]).unwrap(), ManifestStatus::Partial);
    }

    #[test]
    fn pmo_hyd_manifest_not_applicable_is_for_optional_sources_only() {
        let manifest = manifest_with(
            ManifestStatus::Complete,
            vec![
                source(PR, "pull-request-detail", SourceStatus::Complete),
                source(PR, "checks", SourceStatus::NotApplicable),
            ],
        );
        manifest
            .validate_against(&[RequiredSource::new(PR, "pull-request-detail")])
            .unwrap();
        assert!(matches!(
            manifest.validate_against(&[RequiredSource::new(PR, "checks")]),
            Err(ContractError::InvalidSchema { .. })
        ));
    }

    #[test]
    fn pmo_hyd_manifest_pins_versions_as_canonical_decimals() {
        let mut manifest = fixture_manifest(ManifestStatus::Complete, SourceStatus::Complete);
        manifest.source_pin.queue_version = "019".to_string();
        reseal(&mut manifest);
        assert!(manifest.validate().is_err());
        let mut manifest = fixture_manifest(ManifestStatus::Complete, SourceStatus::Complete);
        manifest.previous_generation = Some(manifest.generation_id.clone());
        reseal(&mut manifest);
        assert!(manifest.validate().is_err());
    }

    #[test]
    fn pmo_hyd_result_envelope_repeats_the_manifest() {
        let manifest_ref = ManifestRef {
            path: "manifest.json".to_string(),
            sha256: wire_digest('d'),
        };
        let manifest = manifest_with(
            ManifestStatus::Partial,
            vec![
                source(PR, "pull-request-detail", SourceStatus::Complete),
                source(PR, "reviews", SourceStatus::Unavailable),
            ],
        );
        let result = HydrationResult::published(&manifest, manifest_ref.clone()).unwrap();
        assert_eq!(result.status, ManifestStatus::Partial);
        assert_eq!(result.sources, manifest.sources);
        assert_eq!(result.generation_id.as_deref(), Some("g-fixture-2"));
        // Errors stay per-source data, not one top-level failure.
        assert!(result.sources[1].error.is_some());

        // A tampered manifest is never reported as a result.
        let mut tampered = manifest.clone();
        tampered.source_pin.lifecycle_version = "7".to_string();
        assert!(HydrationResult::published(&tampered, manifest_ref.clone()).is_err());

        // A failed refresh names the prior generation that stays
        // current, and still reports each source attempt.
        let failed = HydrationResult::failed(
            Some((&manifest, manifest_ref.clone())),
            vec![source(PR, "pull-request-detail", SourceStatus::Unavailable)],
        )
        .unwrap();
        assert_eq!(failed.status, ManifestStatus::Failed);
        assert_eq!(failed.generation_id.as_deref(), Some("g-fixture-2"));
        let first = HydrationResult::failed(None, vec![]).unwrap();
        assert!(first.generation_id.is_none() && first.manifest_ref.is_none());

        // A published status without a generation is malformed.
        let orphan = HydrationResult {
            status: ManifestStatus::Complete,
            generation_id: None,
            manifest_ref: None,
            sources: vec![],
        };
        assert!(orphan.validate().is_err());
        let half = HydrationResult {
            status: ManifestStatus::Failed,
            generation_id: Some("g-1".to_string()),
            manifest_ref: None,
            sources: vec![],
        };
        assert!(half.validate().is_err());
        let escaping = HydrationResult {
            status: ManifestStatus::Failed,
            generation_id: Some("g-1".to_string()),
            manifest_ref: Some(ManifestRef {
                path: "../manifest.json".to_string(),
                sha256: wire_digest('d'),
            }),
            sources: vec![],
        };
        assert!(escaping.validate().is_err());
    }
}
