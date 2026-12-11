//! Immutable hydration generations with atomic publication — HYD-03
//! (developing-today/code#9460, slice of #9207, program #9196).
//!
//! This is the publisher of the HYD-03 record
//! (`doc/2026-11-25T22-15-00Z_design_hyd03_immutable_generation_atomic_publication/`):
//! the §4.1 publication steps in their durability order, the §4.2
//! pointer record (`fleet.context-pointer/v1`) and its
//! compare-and-swap on `publication_seq`, the §4.3 rule on which
//! generations may become current, the §5 resolution of a
//! checkpoint's [`HydrationRef`], and the §7 orphan classification.
//!
//! Storage is behind [`GenerationStore`], the §6 contract.
//! [`MemoryGenerationStore`] is a conforming single-process store for
//! tests and offline composition. The filesystem and broker-row
//! backends wait on the #9198 storage finding, which §6 leaves to
//! choose; nothing here picks one, touches `turso_queue.rs` or writes
//! outside the store it is given.
//!
//! The rules are enforced by order, not timing:
//!
//! - artifacts are staged first and the manifest is written last,
//!   built from the staged bytes and never from fetch state;
//! - the generation is made durable and moved to `generations/`
//!   before anything refers to it;
//! - it is validated again from `generations/`, and a generation that
//!   fails is marked rejected and never published;
//! - only then is the pointer swapped, in one store operation that
//!   also appends the publication log entry.
//!
//! A `failed` build writes nothing and leaves the pointer where it
//! is. Nothing in this module deletes anything.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fmt;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{
    ArtifactRef, CONTEXT_MANIFEST_SCHEMA_VERSION, ContextManifest, HydrationResult,
    ManifestIntegrity, ManifestRef, ManifestStatus, RequiredSource, SourceEntry, SourcePin,
    SummaryRef, is_bundle_relative_path, read_manifest,
};
use crate::work::contracts::{
    ContractError, WorkRef, cmp_canonical_decimal, is_canonical_decimal, is_digest_string,
};
use crate::work::journal::HydrationRef;

/// Wire schema identifier of the current-generation pointer (§4.2).
pub const CONTEXT_POINTER_SCHEMA_VERSION: &str = "fleet.context-pointer/v1";

/// The manifest's file name in a generation; written last (HYD-01).
pub const MANIFEST_FILE: &str = "manifest.json";

/// The rejection marker beside a generation that failed validation.
pub const REJECTED_FILE: &str = "rejected.json";

/// Longest generation identifier the publisher accepts, in bytes.
pub const MAX_GENERATION_ID_BYTES: usize = 128;

/// The publication sequence of a work item that was never published.
pub const NO_PUBLICATION_SEQ: &str = "0";

/// How many times a publisher re-reads a moved pointer before it
/// gives up. Each retry only happens when its own generation is
/// still the newer one, so the bound is a guard against livelock.
const MAX_PUBLISH_ATTEMPTS: usize = 8;

/// The generation the pointer names as current (§4.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CurrentGeneration {
    pub generation_id: String,
    pub manifest_digest: String,
    pub status: ManifestStatus,
    pub publication_seq: String,
}

/// The newest published generation whose status was `complete`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompleteGeneration {
    pub generation_id: String,
    pub manifest_digest: String,
    pub publication_seq: String,
}

/// The pointer record (`current.json`, or the equivalent row).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextPointer {
    pub schema_version: String,
    pub work: WorkRef,
    pub publication_seq: String,
    pub current: CurrentGeneration,
    #[serde(default)]
    pub last_complete: Option<CompleteGeneration>,
}

impl ContextPointer {
    /// Validate the record's shape and internal consistency.
    pub fn validate(&self) -> Result<(), ContractError> {
        if self.schema_version != CONTEXT_POINTER_SCHEMA_VERSION {
            return Err(invalid(format!(
                "unknown pointer schema_version {:?}",
                self.schema_version
            )));
        }
        self.work.validate()?;
        require_published_seq("publication_seq", &self.publication_seq)?;
        require_generation_id(&self.current.generation_id).map_err(invalid)?;
        require_digest("current.manifest_digest", &self.current.manifest_digest)?;
        if self.current.publication_seq != self.publication_seq {
            return Err(invalid(
                "current.publication_seq differs from the pointer's publication_seq",
            ));
        }
        if self.current.status == ManifestStatus::Failed {
            return Err(invalid("a failed generation is never current"));
        }
        if let Some(complete) = &self.last_complete {
            require_generation_id(&complete.generation_id).map_err(invalid)?;
            require_digest("last_complete.manifest_digest", &complete.manifest_digest)?;
            require_published_seq("last_complete.publication_seq", &complete.publication_seq)?;
            if cmp_canonical_decimal(&complete.publication_seq, &self.publication_seq)
                == Ordering::Greater
            {
                return Err(invalid("last_complete is newer than current"));
            }
        }
        if self.current.status == ManifestStatus::Complete {
            let matches_current = self.last_complete.as_ref().is_some_and(|complete| {
                complete.generation_id == self.current.generation_id
                    && complete.manifest_digest == self.current.manifest_digest
                    && complete.publication_seq == self.publication_seq
            });
            if !matches_current {
                return Err(invalid(
                    "a complete current generation must also be last_complete",
                ));
            }
        }
        Ok(())
    }

    /// Parse and validate pointer text; the schema version is checked
    /// before the body is decoded.
    pub fn from_json(text: &str) -> Result<Self, ContractError> {
        let value: serde_json::Value = serde_json::from_str(text)
            .map_err(|err| invalid(format!("pointer is not JSON: {err}")))?;
        match value
            .get("schema_version")
            .and_then(serde_json::Value::as_str)
        {
            Some(CONTEXT_POINTER_SCHEMA_VERSION) => {}
            other => {
                return Err(invalid(format!("unknown pointer schema_version {other:?}")));
            }
        }
        let pointer: Self = serde_json::from_value(value).map_err(|err| {
            invalid(format!(
                "pointer does not match {CONTEXT_POINTER_SCHEMA_VERSION}: {err}"
            ))
        })?;
        pointer.validate()?;
        Ok(pointer)
    }

    /// Serialize to JSON text.
    pub fn to_json(&self) -> Result<String, ContractError> {
        serde_json::to_string(self)
            .map_err(|err| invalid(format!("pointer is not JSON-serializable: {err}")))
    }
}

/// One line of the append-only publication log (§5, §6 rule 3):
/// which generation a publication sequence published.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicationLogEntry {
    pub publication_seq: String,
    pub generation_id: String,
    pub manifest_digest: String,
    pub status: ManifestStatus,
}

/// A failure inside the store. Whatever the failing call would have
/// done after the failure point did not happen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    /// The backend failed: I/O, a crash, a lost connection.
    Fault { detail: String },
    /// A write targeted an immutable generation or a name already
    /// written once.
    Immutable { detail: String },
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::Fault { detail } => write!(f, "store fault: {detail}"),
            StoreError::Immutable { detail } => write!(f, "immutable: {detail}"),
        }
    }
}

impl std::error::Error for StoreError {}

/// The §6 storage contract, scoped to one work item's `context/`
/// directory.
///
/// A conforming backend provides:
///
/// 1. immutable object writes with a durability point
///    ([`GenerationStore::promote`]), readable after it returns;
/// 2. an atomic pointer swap with compare-and-swap on
///    `publication_seq`, as one operation
///    ([`GenerationStore::publish_pointer`]);
/// 3. an append-only publication log, written in or before that
///    operation.
///
/// A backend that cannot compare-and-swap is not conforming and does
/// not publish.
pub trait GenerationStore {
    /// Write one file under `staging/<generation_id>/`. Refused once
    /// `generations/<generation_id>/` exists.
    fn write_staged(
        &mut self,
        generation_id: &str,
        path: &str,
        bytes: &[u8],
    ) -> Result<(), StoreError>;

    /// Read one file from `staging/<generation_id>/`.
    fn read_staged(&self, generation_id: &str, path: &str) -> Option<Vec<u8>>;

    /// Make every staged file durable and move
    /// `staging/<generation_id>/` to `generations/<generation_id>/`.
    /// On a filesystem: fsync each file, fsync the staging directory,
    /// rename, fsync both parents. Refused when the generation
    /// already exists.
    fn promote(&mut self, generation_id: &str) -> Result<(), StoreError>;

    /// Read one file from `generations/<generation_id>/`.
    fn read_generation(&self, generation_id: &str, path: &str) -> Option<Vec<u8>>;

    /// Write `rejected.json` beside a generation's manifest, once.
    fn write_rejection(&mut self, generation_id: &str, bytes: &[u8]) -> Result<(), StoreError>;

    /// The stored pointer text, if any.
    fn read_pointer(&self) -> Option<String>;

    /// The publication sequence the stored pointer is at, `"0"` when
    /// there is none. This is the value the swap compares.
    fn pointer_seq(&self) -> String;

    /// In one operation under exclusion: if the stored sequence still
    /// equals `expected_seq`, append `entry` to the publication log
    /// and replace the pointer with `pointer_json`, whose sequence is
    /// `entry.publication_seq`. Returns `Ok(false)`, having written
    /// nothing, when the sequence moved.
    ///
    /// A backend that appends the log entry before the swap may leave
    /// an entry the pointer never reached if it crashes between the
    /// two. Readers resolve each sequence to the last entry written
    /// for it, and ignore sequences beyond the pointer's.
    fn publish_pointer(
        &mut self,
        expected_seq: &str,
        entry: &PublicationLogEntry,
        pointer_json: &str,
    ) -> Result<bool, StoreError>;

    /// The publication log, oldest first.
    fn publication_log(&self) -> Vec<PublicationLogEntry>;

    /// Generation identifiers with a directory under `staging/`.
    fn staging_ids(&self) -> Vec<String>;

    /// Generation identifiers with a directory under `generations/`.
    fn generation_ids(&self) -> Vec<String>;
}

/// A conforming in-memory [`GenerationStore`] for one work item: a
/// single-process reference for tests and offline composition. Every
/// write is durable when it returns.
#[derive(Debug, Clone, Default)]
pub struct MemoryGenerationStore {
    staging: BTreeMap<String, BTreeMap<String, Vec<u8>>>,
    generations: BTreeMap<String, BTreeMap<String, Vec<u8>>>,
    pointer: Option<(String, String)>,
    log: Vec<PublicationLogEntry>,
}

impl MemoryGenerationStore {
    /// An empty store: nothing staged, never published.
    pub fn new() -> Self {
        Self::default()
    }
}

impl GenerationStore for MemoryGenerationStore {
    fn write_staged(
        &mut self,
        generation_id: &str,
        path: &str,
        bytes: &[u8],
    ) -> Result<(), StoreError> {
        if self.generations.contains_key(generation_id) {
            return Err(StoreError::Immutable {
                detail: format!("generation {generation_id} is already promoted"),
            });
        }
        self.staging
            .entry(generation_id.to_string())
            .or_default()
            .insert(path.to_string(), bytes.to_vec());
        Ok(())
    }

    fn read_staged(&self, generation_id: &str, path: &str) -> Option<Vec<u8>> {
        self.staging.get(generation_id)?.get(path).cloned()
    }

    fn promote(&mut self, generation_id: &str) -> Result<(), StoreError> {
        if self.generations.contains_key(generation_id) {
            return Err(StoreError::Immutable {
                detail: format!("generation {generation_id} is already promoted"),
            });
        }
        let files = self
            .staging
            .remove(generation_id)
            .ok_or_else(|| StoreError::Fault {
                detail: format!("nothing staged for {generation_id}"),
            })?;
        self.generations.insert(generation_id.to_string(), files);
        Ok(())
    }

    fn read_generation(&self, generation_id: &str, path: &str) -> Option<Vec<u8>> {
        self.generations.get(generation_id)?.get(path).cloned()
    }

    fn write_rejection(&mut self, generation_id: &str, bytes: &[u8]) -> Result<(), StoreError> {
        let files = self
            .generations
            .get_mut(generation_id)
            .ok_or_else(|| StoreError::Fault {
                detail: format!("generation {generation_id} does not exist"),
            })?;
        if files.contains_key(REJECTED_FILE) {
            return Err(StoreError::Immutable {
                detail: format!("{generation_id} is already marked rejected"),
            });
        }
        files.insert(REJECTED_FILE.to_string(), bytes.to_vec());
        Ok(())
    }

    fn read_pointer(&self) -> Option<String> {
        self.pointer.as_ref().map(|(_, text)| text.clone())
    }

    fn pointer_seq(&self) -> String {
        self.pointer
            .as_ref()
            .map_or_else(|| NO_PUBLICATION_SEQ.to_string(), |(seq, _)| seq.clone())
    }

    fn publish_pointer(
        &mut self,
        expected_seq: &str,
        entry: &PublicationLogEntry,
        pointer_json: &str,
    ) -> Result<bool, StoreError> {
        if self.pointer_seq() != expected_seq {
            return Ok(false);
        }
        self.log.push(entry.clone());
        self.pointer = Some((entry.publication_seq.clone(), pointer_json.to_string()));
        Ok(true)
    }

    fn publication_log(&self) -> Vec<PublicationLogEntry> {
        self.log.clone()
    }

    fn staging_ids(&self) -> Vec<String> {
        self.staging.keys().cloned().collect()
    }

    fn generation_ids(&self) -> Vec<String> {
        self.generations.keys().cloned().collect()
    }
}

/// A publisher failure. The pointer is unchanged unless the variant
/// says otherwise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublishError {
    /// The generation identifier is not `g-` plus one safe segment.
    InvalidGenerationId { detail: String },
    /// A path is not bundle-relative, or names a reserved file.
    InvalidPath { detail: String },
    /// A write targeted a generation that is already immutable.
    Immutable { detail: String },
    /// The manifest lists a file that was never staged.
    MissingArtifact { path: String },
    /// The sealed manifest does not validate.
    InvalidManifest { detail: String },
    /// The stored pointer does not validate; readers fall back to
    /// `last_complete` and repair is a fresh publication (§8).
    InvalidPointer { detail: String },
    /// A publication sequence the pointer never reached, or a digest
    /// that does not match the logged one.
    UnknownPublication { detail: String },
    /// The pointer kept moving to newer generations past the retry
    /// bound.
    Contended { detail: String },
    /// The store failed.
    Store(StoreError),
}

impl PublishError {
    /// The stable error code.
    pub fn code(&self) -> &'static str {
        match self {
            PublishError::InvalidGenerationId { .. } => "invalid_generation_id",
            PublishError::InvalidPath { .. } => "invalid_path",
            PublishError::Immutable { .. } | PublishError::Store(StoreError::Immutable { .. }) => {
                "immutable_generation"
            }
            PublishError::MissingArtifact { .. } => "missing_artifact",
            PublishError::InvalidManifest { .. } => "invalid_manifest",
            PublishError::InvalidPointer { .. } => "invalid_pointer",
            PublishError::UnknownPublication { .. } => "unknown_publication",
            PublishError::Contended { .. } => "contended",
            PublishError::Store(StoreError::Fault { .. }) => "store_fault",
        }
    }
}

impl fmt::Display for PublishError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PublishError::InvalidGenerationId { detail }
            | PublishError::InvalidPath { detail }
            | PublishError::Immutable { detail }
            | PublishError::InvalidManifest { detail }
            | PublishError::InvalidPointer { detail }
            | PublishError::UnknownPublication { detail }
            | PublishError::Contended { detail } => write!(f, "{}: {detail}", self.code()),
            PublishError::MissingArtifact { path } => {
                write!(f, "missing_artifact: {path} was never staged")
            }
            PublishError::Store(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for PublishError {}

impl From<StoreError> for PublishError {
    fn from(err: StoreError) -> Self {
        PublishError::Store(err)
    }
}

/// What HYD-04 hands the publisher for one staged generation. Source
/// entries name their artifacts by path; the publisher recomputes
/// every hash and size from the staged bytes and ignores the values
/// given here.
#[derive(Debug, Clone, PartialEq)]
pub struct GenerationDraft {
    pub work: WorkRef,
    pub generation_id: String,
    pub created_at: String,
    pub source_pin: SourcePin,
    pub sources: Vec<SourceEntry>,
    pub summary_path: Option<String>,
}

/// A generation that is durable under `generations/` and validated
/// from there, waiting for its pointer swap.
#[derive(Debug, Clone, PartialEq)]
pub struct SealedGeneration {
    pub manifest: ContextManifest,
    pub manifest_ref: ManifestRef,
    /// The envelope this generation reports once published.
    pub result: HydrationResult,
    /// The pointer sequence read before sealing: the CAS's expected
    /// value.
    pub expected_seq: String,
}

/// How sealing ended.
#[derive(Debug, Clone, PartialEq)]
pub enum SealOutcome {
    /// Durable, validated, ready for [`commit`].
    Sealed(Box<SealedGeneration>),
    /// Validation from `generations/` failed; `rejected.json` names
    /// the check and the generation is never published.
    Rejected {
        generation_id: String,
        check: String,
    },
}

/// How a publication ended.
#[derive(Debug, Clone, PartialEq)]
pub enum PublishOutcome {
    /// The pointer now names this generation.
    Published {
        pointer: ContextPointer,
        result: HydrationResult,
    },
    /// Validation failed; nothing was published.
    Rejected {
        generation_id: String,
        check: String,
    },
    /// A newer generation won the pointer; this one stays unpublished.
    Superseded {
        generation_id: String,
        current: ContextPointer,
    },
}

/// The `rejected.json` body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rejection {
    pub generation_id: String,
    pub check: String,
    pub detail: String,
}

/// The §7 class of one generation, from the store's contents alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum GenerationClass {
    /// Under `staging/` only; never readable.
    Staging,
    /// Under `generations/`, not rejected, never published.
    Unpublished,
    /// Under `generations/` with `rejected.json`.
    Rejected,
    /// Named in the publication log at or below the pointer.
    Published,
    /// Published and named by `current`, `last_complete` or a
    /// checkpoint's [`HydrationRef`].
    Pinned,
}

impl GenerationClass {
    /// Whether an approved collector may ever remove it (§7): never a
    /// published or pinned generation.
    pub fn collectable(self) -> bool {
        matches!(
            self,
            GenerationClass::Staging | GenerationClass::Unpublished | GenerationClass::Rejected
        )
    }
}

/// Stage one artifact for HYD-04 under
/// `staging/<generation_id>/<path>`, returning its reference. Paths
/// outside the generation, reserved names, and generations already
/// promoted are refused.
pub fn stage_artifact<S: GenerationStore + ?Sized>(
    store: &mut S,
    generation_id: &str,
    path: &str,
    bytes: &[u8],
) -> Result<ArtifactRef, PublishError> {
    require_generation_id(generation_id)
        .map_err(|detail| PublishError::InvalidGenerationId { detail })?;
    require_artifact_path(path)?;
    require_not_promoted(store, generation_id)?;
    store.write_staged(generation_id, path, bytes)?;
    Ok(ArtifactRef {
        path: path.to_string(),
        sha256: sha256_wire(bytes),
        bytes: byte_len(bytes),
    })
}

/// Read and validate the stored pointer. `None` means never
/// published: readers treat the work item as never hydrated.
pub fn read_pointer<S: GenerationStore + ?Sized>(
    store: &S,
) -> Result<Option<ContextPointer>, PublishError> {
    let Some(text) = store.read_pointer() else {
        return Ok(None);
    };
    let pointer = ContextPointer::from_json(&text).map_err(|err| PublishError::InvalidPointer {
        detail: err.to_string(),
    })?;
    if pointer.publication_seq != store.pointer_seq() {
        return Err(PublishError::InvalidPointer {
            detail: "pointer text disagrees with the store's sequence".to_string(),
        });
    }
    Ok(Some(pointer))
}

/// Steps 2–4 of §4.1: seal the staged generation (manifest built from
/// the staged bytes and written last), make it durable, and validate
/// it again from `generations/`.
pub fn seal<S: GenerationStore + ?Sized>(
    store: &mut S,
    draft: &GenerationDraft,
    required: &[RequiredSource],
) -> Result<SealOutcome, PublishError> {
    let generation_id = draft.generation_id.as_str();
    require_generation_id(generation_id)
        .map_err(|detail| PublishError::InvalidGenerationId { detail })?;
    require_not_promoted(store, generation_id)?;
    draft
        .work
        .validate()
        .map_err(|err| PublishError::InvalidManifest {
            detail: err.to_string(),
        })?;

    // The CAS's expected value is the pointer read before sealing.
    let prior = read_pointer(store)?;
    let expected_seq = prior.as_ref().map_or_else(
        || NO_PUBLICATION_SEQ.to_string(),
        |p| p.publication_seq.clone(),
    );
    if let Some(pointer) = &prior
        && pointer.work != draft.work
    {
        return Err(PublishError::InvalidManifest {
            detail: "the draft's work differs from the pointer's".to_string(),
        });
    }

    let mut sources = draft.sources.clone();
    for source in &mut sources {
        for artifact in &mut source.artifact_refs {
            require_artifact_path(&artifact.path)?;
            let bytes = staged_bytes(store, generation_id, &artifact.path)?;
            artifact.sha256 = sha256_wire(&bytes);
            artifact.bytes = byte_len(&bytes);
        }
    }
    let summary_ref = match &draft.summary_path {
        Some(path) => {
            require_artifact_path(path)?;
            let bytes = staged_bytes(store, generation_id, path)?;
            Some(SummaryRef {
                path: path.clone(),
                sha256: sha256_wire(&bytes),
            })
        }
        None => None,
    };

    let mut manifest = ContextManifest {
        schema_version: CONTEXT_MANIFEST_SCHEMA_VERSION.to_string(),
        work: draft.work.clone(),
        generation_id: generation_id.to_string(),
        created_at: draft.created_at.clone(),
        status: ManifestStatus::Partial,
        source_pin: draft.source_pin.clone(),
        sources,
        summary_ref,
        previous_generation: prior.as_ref().map(|p| p.current.generation_id.clone()),
        integrity: ManifestIntegrity {
            algorithm: "sha256".to_string(),
            manifest_digest: sha256_wire(b""),
        },
    };
    let manifest_error = |err: ContractError| PublishError::InvalidManifest {
        detail: err.to_string(),
    };
    manifest.status = manifest.derive_status(required).map_err(manifest_error)?;
    manifest.integrity.manifest_digest = manifest.compute_digest().map_err(manifest_error)?;
    manifest
        .validate_against(required)
        .map_err(manifest_error)?;
    let manifest_text = manifest.to_json().map_err(manifest_error)?;

    // The manifest is the last staged write, then the durability
    // point and the move to `generations/`.
    store.write_staged(generation_id, MANIFEST_FILE, manifest_text.as_bytes())?;
    store.promote(generation_id)?;

    match validate_generation(store, generation_id, required) {
        Ok((manifest, manifest_ref)) => {
            match HydrationResult::published(&manifest, manifest_ref.clone()) {
                Ok(result) => Ok(SealOutcome::Sealed(Box::new(SealedGeneration {
                    manifest,
                    manifest_ref,
                    result,
                    expected_seq,
                }))),
                Err(err) => reject(store, generation_id, "result_envelope", &err.to_string()),
            }
        }
        Err((check, detail)) => reject(store, generation_id, check, &detail),
    }
}

/// Step 5 of §4.1: compare-and-swap the pointer from the sequence
/// read before sealing. A publisher that loses re-reads the pointer
/// and retries only while its own generation is newer, by
/// `created_at` and source pins, than the one now current.
pub fn commit<S: GenerationStore + ?Sized>(
    store: &mut S,
    sealed: &SealedGeneration,
) -> Result<PublishOutcome, PublishError> {
    let generation_id = &sealed.manifest.generation_id;
    let mut expected = sealed.expected_seq.clone();
    for _ in 0..MAX_PUBLISH_ATTEMPTS {
        let prior = read_pointer(store)?;
        let prior_seq = prior.as_ref().map_or_else(
            || NO_PUBLICATION_SEQ.to_string(),
            |p| p.publication_seq.clone(),
        );
        if prior_seq != expected {
            let Some(current) = prior else {
                return Err(PublishError::InvalidPointer {
                    detail: "the pointer went backwards to none".to_string(),
                });
            };
            if current.current.generation_id == *generation_id {
                return Ok(PublishOutcome::Published {
                    pointer: current,
                    result: sealed.result.clone(),
                });
            }
            if !is_newer_than_current(store, &sealed.manifest, &current) {
                return Ok(PublishOutcome::Superseded {
                    generation_id: generation_id.clone(),
                    current,
                });
            }
            expected = prior_seq;
            continue;
        }

        let seq = next_seq(&expected);
        let digest = sealed.manifest.integrity.manifest_digest.clone();
        let status = sealed.manifest.status;
        let last_complete = if status == ManifestStatus::Complete {
            Some(CompleteGeneration {
                generation_id: generation_id.clone(),
                manifest_digest: digest.clone(),
                publication_seq: seq.clone(),
            })
        } else {
            prior.as_ref().and_then(|p| p.last_complete.clone())
        };
        let pointer = ContextPointer {
            schema_version: CONTEXT_POINTER_SCHEMA_VERSION.to_string(),
            work: sealed.manifest.work.clone(),
            publication_seq: seq.clone(),
            current: CurrentGeneration {
                generation_id: generation_id.clone(),
                manifest_digest: digest.clone(),
                status,
                publication_seq: seq.clone(),
            },
            last_complete,
        };
        pointer
            .validate()
            .map_err(|err| PublishError::InvalidPointer {
                detail: err.to_string(),
            })?;
        let pointer_json = pointer
            .to_json()
            .map_err(|err| PublishError::InvalidPointer {
                detail: err.to_string(),
            })?;
        let entry = PublicationLogEntry {
            publication_seq: seq,
            generation_id: generation_id.clone(),
            manifest_digest: digest,
            status,
        };
        if store.publish_pointer(&expected, &entry, &pointer_json)? {
            return Ok(PublishOutcome::Published {
                pointer,
                result: sealed.result.clone(),
            });
        }
    }
    Err(PublishError::Contended {
        detail: format!(
            "the pointer moved {MAX_PUBLISH_ATTEMPTS} times while publishing {generation_id}"
        ),
    })
}

/// The whole §4.1 sequence: seal, then commit.
pub fn publish<S: GenerationStore + ?Sized>(
    store: &mut S,
    draft: &GenerationDraft,
    required: &[RequiredSource],
) -> Result<PublishOutcome, PublishError> {
    match seal(store, draft, required)? {
        SealOutcome::Sealed(sealed) => commit(store, &sealed),
        SealOutcome::Rejected {
            generation_id,
            check,
        } => Ok(PublishOutcome::Rejected {
            generation_id,
            check,
        }),
    }
}

/// The envelope for a build that could not publish (§4.3): status
/// `failed`, naming the generation that stays current. Writes
/// nothing.
pub fn failed_result<S: GenerationStore + ?Sized>(
    store: &S,
    sources: Vec<SourceEntry>,
) -> Result<HydrationResult, PublishError> {
    let prior = match read_pointer(store)? {
        Some(pointer) => {
            let (manifest, manifest_ref) =
                validate_generation(store, &pointer.current.generation_id, &[]).map_err(
                    |(check, detail)| PublishError::InvalidPointer {
                        detail: format!("current generation fails {check}: {detail}"),
                    },
                )?;
            Some((manifest, manifest_ref))
        }
        None => None,
    };
    HydrationResult::failed(prior.as_ref().map(|(m, r)| (m, r.clone())), sources).map_err(|err| {
        PublishError::InvalidManifest {
            detail: err.to_string(),
        }
    })
}

/// The publication log as readers see it: for every sequence from 1
/// to the pointer's, the last entry written for it. Entries beyond
/// the pointer were never reached and are ignored (§6 rule 3).
pub fn effective_publications<S: GenerationStore + ?Sized>(
    store: &S,
) -> Result<BTreeMap<String, PublicationLogEntry>, PublishError> {
    let Some(pointer) = read_pointer(store)? else {
        return Ok(BTreeMap::new());
    };
    let mut effective = BTreeMap::new();
    for entry in store.publication_log() {
        if !is_canonical_decimal(&entry.publication_seq)
            || entry.publication_seq == NO_PUBLICATION_SEQ
        {
            continue;
        }
        if cmp_canonical_decimal(&entry.publication_seq, &pointer.publication_seq)
            == Ordering::Greater
        {
            continue;
        }
        effective.insert(entry.publication_seq.clone(), entry);
    }
    Ok(effective)
}

/// Resolve a checkpoint's [`HydrationRef`] (§5): `generation` is the
/// `publication_seq` of a published generation, and a recorded
/// `manifest_digest` must match the logged one.
pub fn resolve_hydration_ref<S: GenerationStore + ?Sized>(
    store: &S,
    reference: &HydrationRef,
) -> Result<PublicationLogEntry, PublishError> {
    if !is_canonical_decimal(&reference.generation) || reference.generation == NO_PUBLICATION_SEQ {
        return Err(PublishError::UnknownPublication {
            detail: format!(
                "generation {:?} is not a published sequence",
                reference.generation
            ),
        });
    }
    let entry = effective_publications(store)?
        .remove(&reference.generation)
        .ok_or_else(|| PublishError::UnknownPublication {
            detail: format!("publication {} was never reached", reference.generation),
        })?;
    if let Some(digest) = &reference.manifest_digest
        && *digest != entry.manifest_digest
    {
        return Err(PublishError::UnknownPublication {
            detail: format!(
                "publication {} published {}, not {digest}",
                reference.generation, entry.manifest_digest
            ),
        });
    }
    Ok(entry)
}

/// Classify every generation in the store (§7), from its contents and
/// the checkpoints' references alone. Deterministic: the same store
/// and references always give the same map.
pub fn classify_generations<S: GenerationStore + ?Sized>(
    store: &S,
    checkpoints: &[HydrationRef],
) -> Result<BTreeMap<String, GenerationClass>, PublishError> {
    let publications = effective_publications(store)?;
    let pointer = read_pointer(store)?;
    let mut pinned: Vec<String> = Vec::new();
    if let Some(pointer) = &pointer {
        pinned.push(pointer.current.generation_id.clone());
        if let Some(complete) = &pointer.last_complete {
            pinned.push(complete.generation_id.clone());
        }
    }
    for reference in checkpoints {
        if let Some(entry) = publications.get(&reference.generation) {
            pinned.push(entry.generation_id.clone());
        }
    }

    let mut classes = BTreeMap::new();
    for id in store.staging_ids() {
        classes.insert(id, GenerationClass::Staging);
    }
    for id in store.generation_ids() {
        let class = if pinned.contains(&id) {
            GenerationClass::Pinned
        } else if publications.values().any(|e| e.generation_id == id) {
            GenerationClass::Published
        } else if store.read_generation(&id, REJECTED_FILE).is_some() {
            GenerationClass::Rejected
        } else {
            GenerationClass::Unpublished
        };
        classes.insert(id, class);
    }
    Ok(classes)
}

/// Re-read a generation from `generations/` and check it whole:
/// manifest schema, digest and required sources (HYD-01), the
/// generation it names, and every listed file's hash and size.
/// Returns the failing check's name and detail.
fn validate_generation<S: GenerationStore + ?Sized>(
    store: &S,
    generation_id: &str,
    required: &[RequiredSource],
) -> Result<(ContextManifest, ManifestRef), (&'static str, String)> {
    let bytes = store.read_generation(generation_id, MANIFEST_FILE).ok_or((
        "manifest_missing",
        format!("{generation_id} has no manifest"),
    ))?;
    let text = std::str::from_utf8(&bytes).map_err(|err| {
        (
            "manifest_unreadable",
            format!("manifest is not UTF-8: {err}"),
        )
    })?;
    let manifest = read_manifest(text, required)
        .map_err(|err| ("manifest_invalid", format!("{}: {err}", err.code())))?;
    if manifest.generation_id != generation_id {
        return Err((
            "generation_mismatch",
            format!(
                "manifest names {} inside {generation_id}",
                manifest.generation_id
            ),
        ));
    }
    let listed = manifest
        .sources
        .iter()
        .flat_map(|s| &s.artifact_refs)
        .map(|a| (a.path.as_str(), a.sha256.as_str(), Some(a.bytes)))
        .chain(
            manifest
                .summary_ref
                .iter()
                .map(|s| (s.path.as_str(), s.sha256.as_str(), None)),
        );
    for (path, sha256, size) in listed {
        let file = store.read_generation(generation_id, path).ok_or((
            "artifact_missing",
            format!("{path} is not in {generation_id}"),
        ))?;
        if sha256_wire(&file) != sha256 {
            return Err((
                "artifact_hash_mismatch",
                format!("{path} does not match its hash"),
            ));
        }
        if let Some(size) = size
            && byte_len(&file) != size
        {
            return Err((
                "artifact_size_mismatch",
                format!("{path} does not match its size"),
            ));
        }
    }
    let manifest_ref = ManifestRef {
        path: MANIFEST_FILE.to_string(),
        sha256: sha256_wire(&bytes),
    };
    Ok((manifest, manifest_ref))
}

/// Mark a generation rejected, once, and report it.
fn reject<S: GenerationStore + ?Sized>(
    store: &mut S,
    generation_id: &str,
    check: &str,
    detail: &str,
) -> Result<SealOutcome, PublishError> {
    let rejection = Rejection {
        generation_id: generation_id.to_string(),
        check: check.to_string(),
        detail: detail.to_string(),
    };
    let text = serde_json::to_string(&rejection).map_err(|err| PublishError::InvalidManifest {
        detail: format!("rejection is not JSON-serializable: {err}"),
    })?;
    store.write_rejection(generation_id, text.as_bytes())?;
    Ok(SealOutcome::Rejected {
        generation_id: generation_id.to_string(),
        check: check.to_string(),
    })
}

/// Whether `candidate` is still newer than the generation `current`
/// names: strictly later `created_at`, and source pins no older. A
/// current generation that cannot be read is never overwritten
/// blindly.
fn is_newer_than_current<S: GenerationStore + ?Sized>(
    store: &S,
    candidate: &ContextManifest,
    current: &ContextPointer,
) -> bool {
    let Ok((current_manifest, _)) = validate_generation(store, &current.current.generation_id, &[])
    else {
        return false;
    };
    let (Some(candidate_at), Some(current_at)) = (
        utc_instant_key(&candidate.created_at),
        utc_instant_key(&current_manifest.created_at),
    ) else {
        return false;
    };
    let pins_not_older = [
        (
            &candidate.source_pin.queue_version,
            &current_manifest.source_pin.queue_version,
        ),
        (
            &candidate.source_pin.lifecycle_version,
            &current_manifest.source_pin.lifecycle_version,
        ),
    ]
    .iter()
    .all(|(mine, theirs)| cmp_canonical_decimal(mine, theirs) != Ordering::Less);
    candidate_at > current_at && pins_not_older
}

/// An RFC 3339 UTC instant (`YYYY-MM-DDTHH:MM:SS[.fraction]Z`) as a
/// comparable key: the seconds part and the fraction padded to nine
/// digits. Anything else is `None`.
fn utc_instant_key(value: &str) -> Option<(String, String)> {
    let body = value.strip_suffix('Z')?;
    let (seconds, fraction) = match body.split_once('.') {
        Some((seconds, fraction)) => (seconds, fraction),
        None => (body, ""),
    };
    let shape_ok = seconds.len() == 19
        && seconds.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            10 => b == b'T',
            13 | 16 => b == b':',
            _ => b.is_ascii_digit(),
        });
    if !shape_ok || fraction.len() > 9 || !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if body.contains('.') && fraction.is_empty() {
        return None;
    }
    Some((seconds.to_string(), format!("{fraction:0<9}")))
}

/// The next publication sequence after a canonical decimal.
fn next_seq(seq: &str) -> String {
    let mut digits: Vec<u8> = seq.bytes().collect();
    let mut index = digits.len();
    loop {
        if index == 0 {
            digits.insert(0, b'1');
            break;
        }
        index -= 1;
        match digits.get_mut(index) {
            Some(digit) if *digit == b'9' => *digit = b'0',
            Some(digit) => {
                *digit += 1;
                break;
            }
            None => break,
        }
    }
    digits.into_iter().map(char::from).collect()
}

/// A generation identifier is `g-` plus one bundle-safe segment.
fn require_generation_id(generation_id: &str) -> Result<(), String> {
    let rest = generation_id
        .strip_prefix("g-")
        .ok_or_else(|| format!("generation_id {generation_id:?} does not start with g-"))?;
    let safe = !rest.is_empty()
        && generation_id.len() <= MAX_GENERATION_ID_BYTES
        && rest
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        && !rest.contains("..");
    if safe {
        Ok(())
    } else {
        Err(format!(
            "generation_id {generation_id:?} is not one safe segment"
        ))
    }
}

/// An artifact path is bundle-relative and never a reserved name.
fn require_artifact_path(path: &str) -> Result<(), PublishError> {
    if !is_bundle_relative_path(path) {
        return Err(PublishError::InvalidPath {
            detail: format!("{path:?} is outside the staging directory"),
        });
    }
    if path == MANIFEST_FILE || path == REJECTED_FILE {
        return Err(PublishError::InvalidPath {
            detail: format!("{path:?} is reserved for the publisher"),
        });
    }
    Ok(())
}

fn require_not_promoted<S: GenerationStore + ?Sized>(
    store: &S,
    generation_id: &str,
) -> Result<(), PublishError> {
    if store.generation_ids().iter().any(|id| id == generation_id) {
        return Err(PublishError::Immutable {
            detail: format!("generation {generation_id} is already immutable"),
        });
    }
    Ok(())
}

fn require_published_seq(field: &str, value: &str) -> Result<(), ContractError> {
    if is_canonical_decimal(value) && value != NO_PUBLICATION_SEQ {
        Ok(())
    } else {
        Err(invalid(format!(
            "{field} is not a published sequence: {value:?}"
        )))
    }
}

fn require_digest(field: &str, value: &str) -> Result<(), ContractError> {
    if is_digest_string(value) {
        Ok(())
    } else {
        Err(invalid(format!(
            "{field} is not a sha256 digest: {value:?}"
        )))
    }
}

fn staged_bytes<S: GenerationStore + ?Sized>(
    store: &S,
    generation_id: &str,
    path: &str,
) -> Result<Vec<u8>, PublishError> {
    store
        .read_staged(generation_id, path)
        .ok_or_else(|| PublishError::MissingArtifact {
            path: path.to_string(),
        })
}

fn sha256_wire(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(7 + 64);
    out.push_str("sha256:");
    for byte in digest {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn byte_len(bytes: &[u8]) -> u64 {
    u64::try_from(bytes.len()).unwrap_or(u64::MAX)
}

fn invalid(detail: impl Into<String>) -> ContractError {
    ContractError::InvalidSchema {
        detail: detail.into(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::super::{RemoteVersion, SourceStatus};
    use super::*;

    const ISSUE: &str = "github://owner/repo/issues/9";

    /// Where a test store fails.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Fault {
        /// The nth staged write (1-based) fails before writing.
        StagedWrite(usize),
        /// The durability point fails before the move.
        Promote,
        /// Corrupt this file right after the move, before validation.
        TamperAfterPromote(&'static str),
        /// Append the log entry, then crash before the swap.
        BeforeSwap,
        /// Swap, then crash before the caller hears back.
        AfterSwap,
    }

    /// The order of durability points, as the store saw them.
    #[derive(Debug, Clone, PartialEq, Eq)]
    enum Event {
        Staged(String, String),
        Promoted(String),
        Swapped(String),
    }

    /// A [`MemoryGenerationStore`] that records durability points and
    /// fails where told.
    #[derive(Default)]
    struct Harness {
        inner: MemoryGenerationStore,
        events: Vec<Event>,
        fault: Option<Fault>,
        staged_writes: usize,
    }

    impl Harness {
        fn crash(&mut self, at: &str) -> StoreError {
            self.fault = None;
            StoreError::Fault {
                detail: format!("injected crash {at}"),
            }
        }
    }

    impl GenerationStore for Harness {
        fn write_staged(
            &mut self,
            generation_id: &str,
            path: &str,
            bytes: &[u8],
        ) -> Result<(), StoreError> {
            self.staged_writes += 1;
            if self.fault == Some(Fault::StagedWrite(self.staged_writes)) {
                return Err(self.crash("during a staged write"));
            }
            self.inner.write_staged(generation_id, path, bytes)?;
            self.events
                .push(Event::Staged(generation_id.to_string(), path.to_string()));
            Ok(())
        }

        fn read_staged(&self, generation_id: &str, path: &str) -> Option<Vec<u8>> {
            self.inner.read_staged(generation_id, path)
        }

        fn promote(&mut self, generation_id: &str) -> Result<(), StoreError> {
            if self.fault == Some(Fault::Promote) {
                return Err(self.crash("before the durability point"));
            }
            self.inner.promote(generation_id)?;
            self.events.push(Event::Promoted(generation_id.to_string()));
            if let Some(Fault::TamperAfterPromote(path)) = self.fault {
                self.fault = None;
                let files = self.inner.generations.get_mut(generation_id).unwrap();
                files.get_mut(path).unwrap().push(b'!');
            }
            Ok(())
        }

        fn read_generation(&self, generation_id: &str, path: &str) -> Option<Vec<u8>> {
            self.inner.read_generation(generation_id, path)
        }

        fn write_rejection(&mut self, generation_id: &str, bytes: &[u8]) -> Result<(), StoreError> {
            self.inner.write_rejection(generation_id, bytes)
        }

        fn read_pointer(&self) -> Option<String> {
            self.inner.read_pointer()
        }

        fn pointer_seq(&self) -> String {
            self.inner.pointer_seq()
        }

        fn publish_pointer(
            &mut self,
            expected_seq: &str,
            entry: &PublicationLogEntry,
            pointer_json: &str,
        ) -> Result<bool, StoreError> {
            if self.fault == Some(Fault::BeforeSwap) && self.inner.pointer_seq() == expected_seq {
                self.inner.log.push(entry.clone());
                return Err(self.crash("between the log append and the swap"));
            }
            let swapped = self
                .inner
                .publish_pointer(expected_seq, entry, pointer_json)?;
            if swapped {
                self.events
                    .push(Event::Swapped(entry.publication_seq.clone()));
                if self.fault == Some(Fault::AfterSwap) {
                    return Err(self.crash("after the swap"));
                }
            }
            Ok(swapped)
        }

        fn publication_log(&self) -> Vec<PublicationLogEntry> {
            self.inner.publication_log()
        }

        fn staging_ids(&self) -> Vec<String> {
            self.inner.staging_ids()
        }

        fn generation_ids(&self) -> Vec<String> {
            self.inner.generation_ids()
        }
    }

    fn work() -> WorkRef {
        WorkRef::new("local", "842").unwrap()
    }

    fn source(endpoint: &str, status: SourceStatus) -> SourceEntry {
        let partial = status == SourceStatus::Partial;
        SourceEntry {
            source_ref: ISSUE.to_string(),
            endpoint: endpoint.to_string(),
            api_version: "2022-11-28".to_string(),
            query_fingerprint: sha256_wire(endpoint.as_bytes()),
            status,
            fetched_at: "2026-12-09T00:00:00Z".to_string(),
            source_updated_at: None,
            remote_version: RemoteVersion::default(),
            pages_fetched: 1,
            records_seen: 2,
            records_persisted: if partial { 1 } else { 2 },
            truncation_reason: None,
            artifact_refs: vec![ArtifactRef {
                path: format!("{endpoint}.json"),
                sha256: sha256_wire(b"ignored"),
                bytes: 0,
            }],
            error: None,
        }
    }

    fn required() -> Vec<RequiredSource> {
        vec![
            RequiredSource::new(ISSUE, "issue-detail"),
            RequiredSource::new(ISSUE, "comments"),
        ]
    }

    /// Stage both artifacts and the summary of a generation, as
    /// HYD-04 would, and return its draft.
    fn stage<S: GenerationStore + ?Sized>(
        store: &mut S,
        generation_id: &str,
        created_at: &str,
        comments: SourceStatus,
    ) -> Result<GenerationDraft, PublishError> {
        let body = format!("{generation_id} body");
        stage_artifact(store, generation_id, "issue-detail.json", body.as_bytes())?;
        stage_artifact(store, generation_id, "comments.json", b"[1,2]")?;
        stage_artifact(store, generation_id, "summary.md", b"# summary")?;
        Ok(GenerationDraft {
            work: work(),
            generation_id: generation_id.to_string(),
            created_at: created_at.to_string(),
            source_pin: SourcePin {
                queue_version: "19".to_string(),
                lifecycle_version: "6".to_string(),
            },
            sources: vec![
                source("issue-detail", SourceStatus::Complete),
                source("comments", comments),
            ],
            summary_path: Some("summary.md".to_string()),
        })
    }

    fn publish_one<S: GenerationStore + ?Sized>(
        store: &mut S,
        generation_id: &str,
        created_at: &str,
        comments: SourceStatus,
    ) -> PublishOutcome {
        let draft = stage(store, generation_id, created_at, comments).unwrap();
        publish(store, &draft, &required()).unwrap()
    }

    fn sealed(outcome: SealOutcome) -> SealedGeneration {
        match outcome {
            SealOutcome::Sealed(sealed) => *sealed,
            other => panic!("expected a sealed generation, got {other:?}"),
        }
    }

    fn current_id<S: GenerationStore + ?Sized>(store: &S) -> String {
        read_pointer(store).unwrap().unwrap().current.generation_id
    }

    #[test]
    fn pmo_hyd_publish_crash_never_points_to_partial_generation() {
        // Each staged write is numbered: the old generation takes
        // writes 1-4 (three files and its manifest); the new one's
        // artifacts are 5-7 and its manifest is 8.
        let crash_points = [
            (Fault::StagedWrite(6), GenerationClass::Staging),
            (Fault::StagedWrite(8), GenerationClass::Staging),
            (Fault::Promote, GenerationClass::Staging),
            (Fault::BeforeSwap, GenerationClass::Unpublished),
            (Fault::AfterSwap, GenerationClass::Pinned),
        ];
        for (fault, class_after) in crash_points {
            let mut store = Harness::default();
            publish_one(
                &mut store,
                "g-old",
                "2026-12-09T00:00:00Z",
                SourceStatus::Complete,
            );
            let old = read_pointer(&store).unwrap().unwrap();
            store.fault = Some(fault);

            let attempt = stage(
                &mut store,
                "g-new",
                "2026-12-09T01:00:00Z",
                SourceStatus::Complete,
            )
            .and_then(|draft| publish(&mut store, &draft, &required()));
            assert!(
                matches!(attempt, Err(PublishError::Store(StoreError::Fault { .. }))),
                "{fault:?}: {attempt:?}"
            );

            let pointer = read_pointer(&store).unwrap().unwrap();
            if pointer.current.generation_id == "g-old" {
                assert_eq!(pointer, old, "{fault:?}: the old pointer is untouched");
            } else {
                assert_eq!(pointer.current.generation_id, "g-new", "{fault:?}");
                assert_eq!(fault, Fault::AfterSwap);
                // The generation the pointer moved to is whole.
                let (manifest, _) = validate_generation(&store, "g-new", &required()).unwrap();
                assert_eq!(
                    manifest.integrity.manifest_digest,
                    pointer.current.manifest_digest
                );
            }
            let classes = classify_generations(&store, &[]).unwrap();
            assert_eq!(classes.get("g-new"), Some(&class_after), "{fault:?}");
            assert_eq!(
                classes
                    .get("g-old")
                    .copied()
                    .map(GenerationClass::collectable),
                Some(false)
            );

            // A rerun mints a new generation and publishes on top of
            // whatever is current, never reusing the interrupted one.
            let rerun = publish_one(
                &mut store,
                "g-rerun",
                "2026-12-09T02:00:00Z",
                SourceStatus::Complete,
            );
            let PublishOutcome::Published { pointer: after, .. } = rerun else {
                panic!("{fault:?}: rerun did not publish: {rerun:?}");
            };
            assert_eq!(after.current.generation_id, "g-rerun");
            assert_eq!(
                after.publication_seq,
                next_seq(&pointer.publication_seq),
                "{fault:?}: exactly one sequence step"
            );
            // A stray log entry the pointer never reached is
            // overridden by the real publication of that sequence.
            let resolved = resolve_hydration_ref(
                &store,
                &HydrationRef {
                    generation: after.publication_seq.clone(),
                    manifest_digest: Some(after.current.manifest_digest.clone()),
                },
            )
            .unwrap();
            assert_eq!(resolved.generation_id, "g-rerun", "{fault:?}");
        }
    }

    #[test]
    fn pmo_hyd_pointer_never_written_before_manifest_durable() {
        let mut store = Harness::default();
        publish_one(
            &mut store,
            "g-one",
            "2026-12-09T00:00:00Z",
            SourceStatus::Complete,
        );
        let position = |wanted: &Event| store.events.iter().position(|e| e == wanted).unwrap();
        let manifest = position(&Event::Staged("g-one".into(), MANIFEST_FILE.into()));
        let promoted = position(&Event::Promoted("g-one".into()));
        let swapped = position(&Event::Swapped("1".into()));
        for path in ["issue-detail.json", "comments.json", "summary.md"] {
            assert!(position(&Event::Staged("g-one".into(), path.into())) < manifest);
        }
        assert!(
            manifest < promoted,
            "manifest is staged before the durability point"
        );
        assert!(promoted < swapped, "the swap follows the durability point");
        assert_eq!(swapped, store.events.len() - 1);
    }

    #[test]
    fn pmo_hyd_concurrent_publishers_one_wins() {
        // The loser is older: it stays unpublished.
        let mut store = MemoryGenerationStore::new();
        let early = stage(
            &mut store,
            "g-early",
            "2026-12-09T00:00:00Z",
            SourceStatus::Complete,
        )
        .unwrap();
        let late = stage(
            &mut store,
            "g-late",
            "2026-12-09T00:00:01Z",
            SourceStatus::Complete,
        )
        .unwrap();
        let early = sealed(seal(&mut store, &early, &required()).unwrap());
        let late = sealed(seal(&mut store, &late, &required()).unwrap());
        assert_eq!(early.expected_seq, late.expected_seq);

        let won = commit(&mut store, &late).unwrap();
        assert!(matches!(won, PublishOutcome::Published { .. }));
        let lost = commit(&mut store, &early).unwrap();
        let PublishOutcome::Superseded { current, .. } = lost else {
            panic!("the older publisher must not overwrite: {lost:?}");
        };
        assert_eq!(current.current.generation_id, "g-late");
        assert_eq!(store.pointer_seq(), "1");
        assert_eq!(store.publication_log().len(), 1);
        let classes = classify_generations(&store, &[]).unwrap();
        assert_eq!(classes["g-early"], GenerationClass::Unpublished);

        // The loser is newer: it re-reads the moved pointer and
        // publishes one step on.
        let mut store = MemoryGenerationStore::new();
        let older = stage(
            &mut store,
            "g-older",
            "2026-12-09T00:00:00Z",
            SourceStatus::Complete,
        )
        .unwrap();
        let newer = stage(
            &mut store,
            "g-newer",
            "2026-12-09T00:00:00.5Z",
            SourceStatus::Complete,
        )
        .unwrap();
        let older = sealed(seal(&mut store, &older, &required()).unwrap());
        let newer = sealed(seal(&mut store, &newer, &required()).unwrap());
        assert!(matches!(
            commit(&mut store, &older).unwrap(),
            PublishOutcome::Published { .. }
        ));
        let PublishOutcome::Published { pointer, .. } = commit(&mut store, &newer).unwrap() else {
            panic!("the newer publisher should publish after re-reading");
        };
        assert_eq!(pointer.publication_seq, "2");
        assert_eq!(pointer.current.generation_id, "g-newer");
        assert_eq!(store.publication_log().len(), 2);
    }

    #[test]
    fn pmo_hyd_failed_build_leaves_pointer_untouched() {
        let mut store = MemoryGenerationStore::new();
        let none = failed_result(&store, vec![]).unwrap();
        assert_eq!(none.status, ManifestStatus::Failed);
        assert_eq!(none.generation_id, None);

        publish_one(
            &mut store,
            "g-one",
            "2026-12-09T00:00:00Z",
            SourceStatus::Complete,
        );
        let pointer = store.read_pointer();
        let log = store.publication_log();
        let generations = store.generation_ids();

        let mut attempt = source("comments", SourceStatus::Unavailable);
        attempt.records_seen = 0;
        attempt.records_persisted = 0;
        attempt.artifact_refs.clear();
        attempt.error = Some(crate::work::contracts::ResultError {
            code: "unavailable".to_string(),
            message: "endpoint timed out".to_string(),
        });
        let result = failed_result(&store, vec![attempt]).unwrap();
        assert_eq!(result.status, ManifestStatus::Failed);
        assert_eq!(result.generation_id.as_deref(), Some("g-one"));
        assert_eq!(store.read_pointer(), pointer);
        assert_eq!(store.publication_log(), log);
        assert_eq!(store.generation_ids(), generations);
    }

    #[test]
    fn pmo_hyd_partial_publishes_but_keeps_last_complete() {
        let mut store = MemoryGenerationStore::new();
        publish_one(
            &mut store,
            "g-a",
            "2026-12-09T00:00:00Z",
            SourceStatus::Complete,
        );
        let PublishOutcome::Published { pointer, result } = publish_one(
            &mut store,
            "g-b",
            "2026-12-09T01:00:00Z",
            SourceStatus::Partial,
        ) else {
            panic!("a partial generation publishes");
        };
        assert_eq!(result.status, ManifestStatus::Partial);
        assert_eq!(pointer.current.generation_id, "g-b");
        assert_eq!(pointer.current.status, ManifestStatus::Partial);
        let complete = pointer.last_complete.clone().unwrap();
        assert_eq!(
            (
                complete.generation_id.as_str(),
                complete.publication_seq.as_str()
            ),
            ("g-a", "1")
        );

        let PublishOutcome::Published { pointer, .. } = publish_one(
            &mut store,
            "g-c",
            "2026-12-09T02:00:00Z",
            SourceStatus::Complete,
        ) else {
            panic!("a complete generation publishes");
        };
        let complete = pointer.last_complete.unwrap();
        assert_eq!(
            (
                complete.generation_id.as_str(),
                complete.publication_seq.as_str()
            ),
            ("g-c", "3")
        );
    }

    #[test]
    fn pmo_hyd_rejected_generation_never_published() {
        let mut store = Harness::default();
        publish_one(
            &mut store,
            "g-one",
            "2026-12-09T00:00:00Z",
            SourceStatus::Complete,
        );
        let before = store.read_pointer();
        store.fault = Some(Fault::TamperAfterPromote("comments.json"));
        let outcome = publish_one(
            &mut store,
            "g-bad",
            "2026-12-09T01:00:00Z",
            SourceStatus::Complete,
        );
        assert_eq!(
            outcome,
            PublishOutcome::Rejected {
                generation_id: "g-bad".to_string(),
                check: "artifact_hash_mismatch".to_string(),
            }
        );
        assert_eq!(store.read_pointer(), before);
        let rejection: Rejection =
            serde_json::from_slice(&store.read_generation("g-bad", REJECTED_FILE).unwrap())
                .unwrap();
        assert_eq!(rejection.check, "artifact_hash_mismatch");
        assert_eq!(
            classify_generations(&store, &[]).unwrap()["g-bad"],
            GenerationClass::Rejected
        );
        // rejected.json is written once.
        assert!(matches!(
            store.write_rejection("g-bad", b"{}"),
            Err(StoreError::Immutable { .. })
        ));
    }

    #[test]
    fn pmo_hyd_published_generation_is_immutable() {
        let mut store = MemoryGenerationStore::new();
        publish_one(
            &mut store,
            "g-one",
            "2026-12-09T00:00:00Z",
            SourceStatus::Complete,
        );
        let manifest = store.read_generation("g-one", MANIFEST_FILE);

        let staged = stage_artifact(&mut store, "g-one", "comments.json", b"[]");
        assert_eq!(staged.unwrap_err().code(), "immutable_generation");
        let draft = GenerationDraft {
            work: work(),
            generation_id: "g-one".to_string(),
            created_at: "2026-12-09T05:00:00Z".to_string(),
            source_pin: SourcePin {
                queue_version: "19".to_string(),
                lifecycle_version: "6".to_string(),
            },
            sources: vec![],
            summary_path: None,
        };
        assert_eq!(
            seal(&mut store, &draft, &required()).unwrap_err().code(),
            "immutable_generation"
        );
        assert!(matches!(
            store.write_staged("g-one", "comments.json", b"[]"),
            Err(StoreError::Immutable { .. })
        ));
        assert!(matches!(
            store.promote("g-one"),
            Err(StoreError::Immutable { .. })
        ));
        assert_eq!(store.read_generation("g-one", MANIFEST_FILE), manifest);
        assert_eq!(store.staging_ids(), Vec::<String>::new());
    }

    #[test]
    fn pmo_hyd_hydration_ref_resolves_to_published_generation() {
        let mut store = MemoryGenerationStore::new();
        publish_one(
            &mut store,
            "g-one",
            "2026-12-09T00:00:00Z",
            SourceStatus::Complete,
        );
        let PublishOutcome::Published { pointer, .. } = publish_one(
            &mut store,
            "g-two",
            "2026-12-09T01:00:00Z",
            SourceStatus::Complete,
        ) else {
            panic!("second publication");
        };
        let first = resolve_hydration_ref(
            &store,
            &HydrationRef {
                generation: "1".to_string(),
                manifest_digest: None,
            },
        )
        .unwrap();
        assert_eq!(first.generation_id, "g-one");
        let second = resolve_hydration_ref(
            &store,
            &HydrationRef {
                generation: "2".to_string(),
                manifest_digest: Some(pointer.current.manifest_digest.clone()),
            },
        )
        .unwrap();
        assert_eq!(second.generation_id, "g-two");

        for (generation, digest) in [
            ("2", Some(first.manifest_digest.clone())),
            ("3", None),
            ("0", None),
            ("01", None),
            ("g-one", None),
        ] {
            let err = resolve_hydration_ref(
                &store,
                &HydrationRef {
                    generation: generation.to_string(),
                    manifest_digest: digest,
                },
            )
            .unwrap_err();
            assert_eq!(err.code(), "unknown_publication", "{generation}");
        }
    }

    #[test]
    fn pmo_hyd_orphans_classify_deterministically() {
        let mut store = Harness::default();
        // Published at 1, then superseded: history, not pinned.
        publish_one(
            &mut store,
            "g-history",
            "2026-12-09T00:00:00Z",
            SourceStatus::Complete,
        );
        // Published at 2, named by a checkpoint.
        publish_one(
            &mut store,
            "g-checkpoint",
            "2026-12-09T01:00:00Z",
            SourceStatus::Complete,
        );
        // Published at 3: complete, so last_complete.
        publish_one(
            &mut store,
            "g-complete",
            "2026-12-09T02:00:00Z",
            SourceStatus::Complete,
        );
        // Published at 4: partial, current.
        publish_one(
            &mut store,
            "g-current",
            "2026-12-09T03:00:00Z",
            SourceStatus::Partial,
        );
        // Sealed, never committed.
        let draft = stage(
            &mut store,
            "g-unpublished",
            "2026-12-09T04:00:00Z",
            SourceStatus::Complete,
        )
        .unwrap();
        sealed(seal(&mut store, &draft, &required()).unwrap());
        // Tampered after the move.
        store.fault = Some(Fault::TamperAfterPromote("summary.md"));
        publish_one(
            &mut store,
            "g-rejected",
            "2026-12-09T05:00:00Z",
            SourceStatus::Complete,
        );
        // Staged only.
        stage(
            &mut store,
            "g-staging",
            "2026-12-09T06:00:00Z",
            SourceStatus::Complete,
        )
        .unwrap();

        let checkpoints = [HydrationRef {
            generation: "2".to_string(),
            manifest_digest: None,
        }];
        let classes = classify_generations(&store, &checkpoints).unwrap();
        let expected: BTreeMap<String, GenerationClass> = [
            ("g-history", GenerationClass::Published),
            ("g-checkpoint", GenerationClass::Pinned),
            ("g-complete", GenerationClass::Pinned),
            ("g-current", GenerationClass::Pinned),
            ("g-unpublished", GenerationClass::Unpublished),
            ("g-rejected", GenerationClass::Rejected),
            ("g-staging", GenerationClass::Staging),
        ]
        .into_iter()
        .map(|(id, class)| (id.to_string(), class))
        .collect();
        assert_eq!(classes, expected);
        assert_eq!(classify_generations(&store, &checkpoints).unwrap(), classes);
        let collectable: Vec<&str> = classes
            .iter()
            .filter(|(_, class)| class.collectable())
            .map(|(id, _)| id.as_str())
            .collect();
        assert_eq!(collectable, ["g-rejected", "g-staging", "g-unpublished"]);
        // Classifying deleted nothing.
        assert_eq!(store.generation_ids().len(), 6);
        assert_eq!(current_id(&store), "g-current");
    }

    #[test]
    fn pmo_hyd_publisher_rejects_paths_outside_staging() {
        let mut store = MemoryGenerationStore::new();
        for path in [
            "",
            "/etc/passwd",
            "../escape.json",
            "a/../../b",
            "a//b",
            "./a",
            "c:\\x",
            "a\0b",
            MANIFEST_FILE,
            REJECTED_FILE,
        ] {
            let err = stage_artifact(&mut store, "g-one", path, b"x").unwrap_err();
            assert_eq!(err.code(), "invalid_path", "{path:?}");
        }
        for generation_id in ["", "g-", "one", "g-../up", "g-a/b", "g-a b", "g-.."] {
            let err = stage_artifact(&mut store, generation_id, "a.json", b"x").unwrap_err();
            assert_eq!(err.code(), "invalid_generation_id", "{generation_id:?}");
        }
        assert!(store.staging_ids().is_empty());

        // A draft cannot smuggle an outside path past staging either.
        let mut draft = stage(
            &mut store,
            "g-one",
            "2026-12-09T00:00:00Z",
            SourceStatus::Complete,
        )
        .unwrap();
        draft.sources[0].artifact_refs[0].path = "../outside.json".to_string();
        assert_eq!(
            seal(&mut store, &draft, &required()).unwrap_err().code(),
            "invalid_path"
        );
        // And a listed file that was never staged is missing, not
        // trusted from the draft's hash.
        draft.sources[0].artifact_refs[0].path = "never-staged.json".to_string();
        assert_eq!(
            seal(&mut store, &draft, &required()).unwrap_err().code(),
            "missing_artifact"
        );
        assert!(store.generation_ids().is_empty());
        assert!(store.read_pointer().is_none());
    }

    #[test]
    fn pmo_hyd_pointer_record_validates() {
        let mut store = MemoryGenerationStore::new();
        let PublishOutcome::Published { pointer, .. } = publish_one(
            &mut store,
            "g-one",
            "2026-12-09T00:00:00Z",
            SourceStatus::Complete,
        ) else {
            panic!("publishes");
        };
        let text = pointer.to_json().unwrap();
        assert_eq!(ContextPointer::from_json(&text).unwrap(), pointer);

        let mut newer_schema = pointer.clone();
        newer_schema.schema_version = "fleet.context-pointer/v2".to_string();
        assert!(ContextPointer::from_json(&newer_schema.to_json().unwrap()).is_err());

        let mut failed = pointer.clone();
        failed.current.status = ManifestStatus::Failed;
        assert!(failed.validate().is_err());

        let mut complete_not_last = pointer.clone();
        complete_not_last.last_complete = None;
        assert!(complete_not_last.validate().is_err());

        let mut zero = pointer;
        zero.publication_seq = "0".to_string();
        zero.current.publication_seq = "0".to_string();
        assert!(zero.validate().is_err());

        assert_eq!(next_seq("0"), "1");
        assert_eq!(next_seq("9"), "10");
        assert_eq!(next_seq("199"), "200");
        assert!(
            utc_instant_key("2026-12-09T00:00:00.5Z") > utc_instant_key("2026-12-09T00:00:00Z")
        );
        assert_eq!(utc_instant_key("2026-12-09 00:00:00Z"), None);
        assert_eq!(utc_instant_key("2026-12-09T00:00:00.Z"), None);
    }
}
