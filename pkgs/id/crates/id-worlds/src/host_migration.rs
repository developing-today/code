//! Atomic live world migration between hosts (#20627, hosted worlds v3 R1).
//!
//! Moves a world between two data roots (laptop <-> home server <-> public
//! host) while preserving world identity, journal bytes, capability grants,
//! and directory sidecars, using only the signed `id-world-export/1` segment
//! set ([`crate::world_export`]) and durable per-root `.migrations/` records.
//!
//! ## Handoff atomicity (#20627, decided)
//!
//! **Single-writer cutover head:** The source host stops accepting writes at
//! the exact drained journal head `(head_entries, journal_digest)` produced
//! by quiescing the live source world via `WorldHandle::shutdown()` *before*
//! taking the signed `id-world-export/1` snapshot. While a migration is
//! prepared, wake-on-connect is fenced (`WakeMode::Operator`) so a serving
//! node (`id serve --world-host`) cannot reopen the source world mid-handoff.
//!
//! **Three-phase handoff protocol:**
//! 1. **Phase 1 — Prepare:** Fence wake-on-connect, drain any `Live` source
//!    to `Asleep`, export from a private unexposed `WorldService`, verify
//!    on-disk `journal.jsonl` parity against the manifest, and atomically
//!    persist `<source>/.migrations/<world>.json` (`Prepared`) with
//!    [`MigrationReceipt`]. Any Phase 1 error unwinds wake and restarts `Live`.
//! 2. **Phase 2 — Apply:** Pre-verify the signed export under the pinned
//!    `source_key` via [`verify_export_set`], enforce Q1 collision=REJECT
//!    (#20644) and `#18856` tombstone refusal, stage uncommitted
//!    `<target>/.migrations/<world>.inbound.json`, restore and re-hash on
//!    disk, adopt unpinned (`pinned: false`, #20660), persist
//!    `inbound.json` (`committed: true`), and optionally start on target
//!    (rolling back adopt, directory, and marker atomically on failure).
//! 3. **Phase 3 — Commit, Rollback, or Crash-Recovery Resume:**
//!    - *Commit:* Verify source is not `Live`, not `RolledBack`, and journal
//!      matches `(head_entries, journal_digest)`; restore prior wake;
//!      archive source (`Asleep -> Archived`); mark record `Committed`.
//!    - *Rollback:* Refuse `Archived`, `TargetCommitted`, or `Committed`
//!      (preventing split-brain); verify digest; restore prior wake and
//!      restart `Live` when `source_prior_state == Live`; mark `RolledBack`.
//!    - *Resume:* Idempotently recovers crashes after Phase 1, mid-Phase 2,
//!      or between Phase 2 and Phase 3 using `inbound.json` keyed by
//!      `migration_id`, while always refusing genuine Q1 collisions.
//!
//! ## Membership re-pointing and local-first symmetry (#1240, #20660)
//!
//! Member capability grants travel inside signed journal frames and
//! directory facts travel in signed `Directory` sidecars (#20660), so
//! members retain valid grants on the target with zero separate ACL artefact
//! and zero central coordinator or public arbiter service.

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use ed25519_dalek::SigningKey;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[cfg(unix)]
use crate::host::HostLifecycle;
use crate::host::{
    HostFile, LifecycleState, Supervisor, WakeMode, check_operator_actor,
    open_in_root_with_jurisdiction, restore_export_dir, validate_name,
};
use crate::world_export::{
    ExportSetKind, VerifiedExportSet, export_world_to_file, journal_digest_bytes, verify_export_set,
};
#[cfg(unix)]
use crate::world_hub::WorldHub;
use crate::world_replication_net::fresh_session_nonce;
use crate::world_session::{decode_hex, encode_hex};
use crate::world_storage::JOURNAL_FILE;

/// Hidden directory inside a data root storing durable migration records,
/// default export bundles, and target inbound handoff markers.
///
/// Reserved by `host::validate_name` and skipped by [`HostFile::rebuild`]
/// (which ignores directories without `journal.jsonl`).
pub const MIGRATION_DIR_NAME: &str = ".migrations";

/// Schema version for [`MigrationReceipt`] and [`InboundMigrationMarker`].
pub const MIGRATION_RECEIPT_VERSION: u32 = 1;

/// Structured errors for live and offline world migration (#20627).
#[derive(Debug, Error)]
pub enum MigrationError {
    /// Invalid world name, actor, receipt version, or path argument.
    #[error("invalid migration input: {0}")]
    InvalidInput(String),
    /// Source host has no Ed25519 signing key configured for exports.
    #[error("source host has no signing key for migration exports")]
    NoSigningKey,
    /// Source host does not record the named world.
    #[error("unknown world {world:?} in source data root")]
    UnknownWorld {
        /// World name.
        world: String,
    },
    /// World is in a lifecycle state incompatible with the requested step.
    #[error("world {world:?} is {state}: {reason}")]
    InvalidState {
        /// World name.
        world: String,
        /// Observed lifecycle state.
        state: LifecycleState,
        /// Explanation and operator remedy.
        reason: String,
    },
    /// An active (`Prepared` or `TargetCommitted`) migration already exists
    /// for this world on the source host.
    #[error(
        "world {world:?} already has an active migration {migration_id} in phase {phase}: resume or roll it back first"
    )]
    PendingMigrationExists {
        /// World name.
        world: String,
        /// Identifier of the active migration.
        migration_id: String,
        /// Current phase of the active migration.
        phase: MigrationPhase,
    },
    /// No migration record exists on the source host to resume.
    #[error("no pending migration record exists for world {world:?}")]
    NoPendingMigration {
        /// World name.
        world: String,
    },
    /// Q1 collision refusal (#20644): target already holds this world ID.
    #[error("target collision for world {world:?}: {reason}")]
    Collision {
        /// World name.
        world: String,
        /// Why the target rejected the import.
        reason: String,
    },
    /// Deletion tombstone refusal (#18856): target deleted this world at or
    /// above the export's journal head.
    #[error(
        "target tombstone refusal for world {world:?}: deleted at head {tombstone_head}, export covers head {export_head}"
    )]
    Tombstoned {
        /// World name.
        world: String,
        /// Tombstone's recorded journal head.
        tombstone_head: u64,
        /// Export's journal entry count.
        export_head: u64,
    },
    /// Export failed cryptographic or structural verification.
    #[error("tampered or invalid migration export: {0}")]
    TamperedExport(String),
    /// Exported or restored journal digest disagreed with the receipt.
    #[error("journal digest mismatch for world {world:?}: expected {expected}, got {actual}")]
    DigestMismatch {
        /// World name.
        world: String,
        /// Expected digest from receipt.
        expected: String,
        /// Observed digest.
        actual: String,
    },
    /// Exported or restored journal entry count disagreed with the receipt.
    #[error("journal entry count mismatch for world {world:?}: expected {expected}, got {actual}")]
    EntriesMismatch {
        /// World name.
        world: String,
        /// Expected entry count from receipt.
        expected: u64,
        /// Observed entry count.
        actual: u64,
    },
    /// Source world's on-disk journal diverged from the Phase 1 receipt.
    #[error(
        "source journal diverged for world {world:?}: expected ({expected_entries}, {expected_digest}), found ({actual_entries}, {actual_digest})"
    )]
    SourceDiverged {
        /// World name.
        world: String,
        /// Expected entry count from receipt.
        expected_entries: u64,
        /// Expected digest from receipt.
        expected_digest: String,
        /// Observed entry count on disk.
        actual_entries: u64,
        /// Observed digest on disk.
        actual_digest: String,
    },
    /// Rollback was requested for a migration that has already committed.
    #[error(
        "migration for world {world:?} is already committed (archived): refusing rollback to prevent split-brain"
    )]
    AlreadyCommitted {
        /// World name.
        world: String,
    },
    /// Target imported the world, failed to start it, and rolled target
    /// back atomically.
    #[error("target failed to start world {world:?} (rolled back target): {reason}")]
    TargetStartFailed {
        /// World name.
        world: String,
        /// Underlying replay/start error.
        reason: String,
    },
    /// Target phase failed and bringing the source back to `Live` also
    /// failed; the source remains safely `Asleep` with its journal intact.
    #[error(
        "migration for world {world:?} failed ({cause}) and source rollback also failed ({rollback_error}); source journal remains intact asleep"
    )]
    RollbackFailed {
        /// World name.
        world: String,
        /// Target-side cause that triggered rollback.
        cause: String,
        /// Error returned while restarting the source.
        rollback_error: String,
    },
    /// Filesystem I/O failure.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// Other host or storage error.
    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

/// Lifecycle phase of one world migration recorded on the source host.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MigrationPhase {
    /// Phase 1 complete: source drained/fenced, signed export written,
    /// awaiting target apply + commit or rollback.
    Prepared,
    /// Phase 2 complete on target; source archival is the only remaining
    /// step.
    TargetCommitted,
    /// Phase 3a complete: target holds the world and source is `Archived`.
    Committed,
    /// Phase 3b complete: target failed before commit and source was
    /// restored to its prior state.
    RolledBack,
}

impl fmt::Display for MigrationPhase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Prepared => write!(f, "prepared"),
            Self::TargetCommitted => write!(f, "target_committed"),
            Self::Committed => write!(f, "committed"),
            Self::RolledBack => write!(f, "rolled_back"),
        }
    }
}

/// Pinned, self-describing handoff receipt produced by Phase 1 (#20627).
///
/// Binds the exact drained journal head (`head_entries`, `journal_digest`),
/// signing key (`source_key`), export session nonce (`export_nonce`), and
/// source rollback metadata (`source_prior_state`, `source_prior_wake`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MigrationReceipt {
    /// Schema version ([`MIGRATION_RECEIPT_VERSION`]).
    pub version: u32,
    /// Unique 32-char lowercase hex identifier for this migration attempt.
    pub migration_id: String,
    /// World ID (must match the export manifest and `Created` header).
    pub world: String,
    /// Exact number of journal entries at the drained cutover head.
    pub head_entries: u64,
    /// Lowercase hex blake3 digest of the drained `journal.jsonl` bytes.
    pub journal_digest: String,
    /// Lowercase hex Ed25519 verifying key that signed the export frames.
    pub source_key: String,
    /// Journal header version from the export manifest.
    pub header_version: u32,
    /// Lowercase hex session nonce binding every frame in the export file.
    pub export_nonce: String,
    /// Absolute path to the signed `id-world-export/1` archive.
    pub export_path: PathBuf,
    /// Source lifecycle state prior to Phase 1 (`Live` or `Asleep`), used
    /// to restore the exact prior state on rollback.
    pub source_prior_state: LifecycleState,
    /// Source wake mode prior to Phase 1, restored on rollback or commit.
    pub source_prior_wake: WakeMode,
    /// Unix seconds (UTC) when Phase 1 completed.
    pub created_at_secs: u64,
}

/// Durable source-side migration state stored at
/// `<source_root>/.migrations/<world>.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MigrationRecord {
    /// The Phase 1 receipt.
    pub receipt: MigrationReceipt,
    /// Current phase of the migration.
    pub phase: MigrationPhase,
    /// Optional target root path recorded when migrating on one machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_root: Option<PathBuf>,
    /// Operator actor recorded for this migration.
    pub actor: String,
    /// Unix seconds (UTC) of the last phase update.
    pub updated_at_secs: u64,
    /// Last error recorded if Phase 2 or rollback failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

/// Durable target-side marker stored at
/// `<target_root>/.migrations/<world>.inbound.json`.
///
/// Keyed by `migration_id` so crash-recovery resume can distinguish an
/// already-landed Phase 2 (even after target starts and accepts new writes)
/// from a genuine Q1 (#20644) collision with an unrelated resident world.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InboundMigrationMarker {
    /// Schema version ([`MIGRATION_RECEIPT_VERSION`]).
    pub version: u32,
    /// Unique identifier from [`MigrationReceipt::migration_id`].
    pub migration_id: String,
    /// World ID.
    pub world: String,
    /// Expected entry count from Phase 1.
    pub head_entries: u64,
    /// Expected blake3 journal digest from Phase 1.
    pub journal_digest: String,
    /// Pinned hex Ed25519 source key from Phase 1.
    pub source_key: String,
    /// `true` once Phase 2 has completed restore, verification, and adoption
    /// (persisted immediately before any optional target start, and unwound
    /// atomically if a fresh target start fails).
    pub committed: bool,
    /// Unix seconds (UTC) when this marker was written or updated.
    pub at_secs: u64,
}

/// Options controlling an end-to-end or resumed migration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MigrationOptions {
    /// When `true`, start the imported world on the target supervisor before
    /// committing Phase 3.
    pub start_on_target: bool,
    /// Optional caller-chosen export bundle path. When `None`, defaults to
    /// `<source_root>/.migrations/<world>-<migration_id>.idexport`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub export_path: Option<PathBuf>,
    /// Operator actor recorded in both source and target host files.
    pub actor: String,
}

impl Default for MigrationOptions {
    fn default() -> Self {
        Self {
            start_on_target: false,
            export_path: None,
            actor: "operator".to_owned(),
        }
    }
}

/// Result of a completed or resumed end-to-end migration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MigrationOutcome {
    /// Receipt pinned at Phase 1.
    pub receipt: MigrationReceipt,
    /// Final migration phase (always [`MigrationPhase::Committed`] on `Ok`).
    pub phase: MigrationPhase,
    /// Final lifecycle state on the source host (`Archived`).
    pub source_state: LifecycleState,
    /// Final lifecycle state on the target host (`Asleep` or `Live`).
    pub target_state: LifecycleState,
    /// `true` when completed via crash-recovery resume.
    pub resumed: bool,
}

/// Result of Phase 2 target apply (`MigrateApply`, #20627).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplyOutcome {
    /// World ID.
    pub world: String,
    /// Unique migration identifier from [`MigrationReceipt::migration_id`].
    pub migration_id: String,
    /// Final target lifecycle state (`Asleep` or `Live`).
    pub state: LifecycleState,
    /// Verified journal entry count at cutover head.
    pub entries: u64,
    /// Verified blake3 journal digest at cutover head.
    pub journal_digest: String,
    /// `true` when resume recognized this migration had already landed.
    pub already_landed: bool,
}

impl ApplyOutcome {
    fn from_receipt(
        receipt: &MigrationReceipt,
        state: LifecycleState,
        already_landed: bool,
    ) -> Self {
        Self {
            world: receipt.world.clone(),
            migration_id: receipt.migration_id.clone(),
            state,
            entries: receipt.head_entries,
            journal_digest: receipt.journal_digest.clone(),
            already_landed,
        }
    }
}

/// Result of Phase 3a source commit (`MigrateCommit`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommitResult {
    /// World ID.
    pub world: String,
    /// Final source lifecycle state (`Archived`).
    pub state: LifecycleState,
    /// Verified journal digest.
    pub journal_digest: String,
    /// Verified journal entry count.
    pub head_entries: u64,
    /// `true` if the source was already archived for this receipt.
    pub already_committed: bool,
}

/// Result of Phase 3b source rollback (`MigrateRollback`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RollbackResult {
    /// World ID.
    pub world: String,
    /// Restored source lifecycle state (`Live` or `Asleep`).
    pub state: LifecycleState,
    /// Always `true` on successful rollback.
    pub rolled_back: bool,
}

/// Generate a fresh 32-character lowercase hex migration identifier backed by
/// a 128-bit cryptographic random nonce.
#[must_use]
pub fn fresh_migration_id() -> String {
    encode_hex(&fresh_session_nonce())
}

/// Path to `<root>/.migrations`.
#[must_use]
pub fn migrations_dir(root: &Path) -> PathBuf {
    root.join(MIGRATION_DIR_NAME)
}

/// Path to `<root>/.migrations/<world>.json`.
#[must_use]
pub fn source_record_path(root: &Path, world: &str) -> PathBuf {
    migrations_dir(root).join(format!("{world}.json"))
}

/// Path to `<root>/.migrations/<world>.inbound.json`.
#[must_use]
pub fn inbound_marker_path(root: &Path, world: &str) -> PathBuf {
    migrations_dir(root).join(format!("{world}.inbound.json"))
}

/// Default path `<root>/.migrations/<world>-<migration_id>.idexport`.
#[must_use]
pub fn default_export_path(root: &Path, world: &str, migration_id: &str) -> PathBuf {
    migrations_dir(root).join(format!("{world}-{migration_id}.idexport"))
}

/// Parse a 64-hex-digit Ed25519 verifying key into 32 raw bytes.
///
/// # Errors
/// Fails with [`MigrationError::InvalidInput`] if not 32 hex bytes.
pub fn parse_source_key(source_hex: &str) -> Result<[u8; 32], MigrationError> {
    decode_hex(source_hex)
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or_else(|| {
            MigrationError::InvalidInput(format!("source key {source_hex:?} is not 64 hex digits"))
        })
}

/// Compute `(entries, blake3_hex_digest)` from `<world_dir>/journal.jsonl`.
///
/// # Errors
/// Fails with [`MigrationError::Io`] if the journal cannot be read.
pub fn read_journal_head(world_dir: &Path) -> Result<(u64, String), MigrationError> {
    let bytes = std::fs::read(world_dir.join(JOURNAL_FILE))?;
    let entries = bytes
        .iter()
        .fold(0u64, |acc, &b| acc + u64::from(b == b'\n'));
    Ok((entries, journal_digest_bytes(&bytes)))
}

/// Read `<root>/.migrations/<world>.json` if present.
///
/// # Errors
/// Fails on I/O or JSON parse error.
pub fn read_migration_record(
    root: &Path,
    world: &str,
) -> Result<Option<MigrationRecord>, MigrationError> {
    read_json_optional(&source_record_path(root, world))
}

/// Read `<root>/.migrations/<world>.inbound.json` if present.
///
/// # Errors
/// Fails on I/O or JSON parse error.
pub fn read_inbound_marker(
    root: &Path,
    world: &str,
) -> Result<Option<InboundMigrationMarker>, MigrationError> {
    read_json_optional(&inbound_marker_path(root, world))
}

/// Atomically persist `<root>/.migrations/<world>.inbound.json`.
///
/// # Errors
/// Fails on serialization or filesystem sync/rename errors.
pub fn write_inbound_marker(
    root: &Path,
    marker: &InboundMigrationMarker,
) -> Result<(), MigrationError> {
    write_json_atomic(&inbound_marker_path(root, &marker.world), marker)
}

/// Remove `<root>/.migrations/<world>.inbound.json` if present (best effort).
pub fn remove_inbound_marker(root: &Path, world: &str) {
    let _ = std::fs::remove_file(inbound_marker_path(root, world));
}

/// Atomically write a [`MigrationReceipt`] JSON file for staged handoffs.
///
/// # Errors
/// Fails on serialization or filesystem sync/rename errors.
pub fn write_receipt_file(path: &Path, receipt: &MigrationReceipt) -> Result<(), MigrationError> {
    write_json_atomic(path, receipt)
}

/// Read and validate a [`MigrationReceipt`] JSON file.
///
/// # Errors
/// Fails on I/O, JSON parse error, unsupported version, or invalid fields.
pub fn read_receipt_file(path: &Path) -> Result<MigrationReceipt, MigrationError> {
    let bytes = std::fs::read(path)?;
    let receipt: MigrationReceipt = serde_json::from_slice(&bytes).map_err(|error| {
        MigrationError::InvalidInput(format!("parsing receipt {}: {error}", path.display()))
    })?;
    validate_receipt(&receipt)?;
    Ok(receipt)
}

/// Pre-verify the signed export file named by `receipt` under
/// `receipt.source_key` before touching any target state.
///
/// Verifies every signed frame via [`verify_export_set`] and checks that
/// `set_kind == Snapshot`, `world`, `header_version`, `nonce`, `entries`,
/// and `journal_digest` match `receipt` exactly.
///
/// # Errors
///
/// Fails with [`MigrationError::TamperedExport`],
/// [`MigrationError::EntriesMismatch`], [`MigrationError::DigestMismatch`],
/// or [`MigrationError::InvalidInput`].
pub async fn verify_receipt_against_export(
    receipt: &MigrationReceipt,
) -> Result<VerifiedExportSet, MigrationError> {
    validate_receipt(receipt)?;
    let pinned_source = parse_source_key(&receipt.source_key)?;
    let file = tokio::fs::File::open(&receipt.export_path)
        .await
        .map_err(|error| {
            MigrationError::TamperedExport(format!(
                "opening export {}: {error}",
                receipt.export_path.display()
            ))
        })?;
    let mut reader = tokio::io::BufReader::new(file);
    let verified = verify_export_set(&mut reader, pinned_source)
        .await
        .map_err(|error| MigrationError::TamperedExport(format!("{error:#}")))?;
    let manifest = &verified.manifest;
    if manifest.set_kind != ExportSetKind::Snapshot {
        return Err(MigrationError::TamperedExport(
            "migration export must be a full snapshot set, not incremental".to_owned(),
        ));
    }
    if manifest.world != receipt.world {
        return Err(MigrationError::TamperedExport(format!(
            "export names world {:?}, receipt expects {:?}",
            manifest.world, receipt.world
        )));
    }
    if manifest.nonce != receipt.export_nonce {
        return Err(MigrationError::TamperedExport(format!(
            "export nonce {:?} does not match receipt {:?}",
            manifest.nonce, receipt.export_nonce
        )));
    }
    if manifest.header_version != receipt.header_version {
        return Err(MigrationError::TamperedExport(format!(
            "export header version {} does not match receipt {}",
            manifest.header_version, receipt.header_version
        )));
    }
    check_head_pair(
        &receipt.world,
        receipt.head_entries,
        &receipt.journal_digest,
        manifest.entries,
        &manifest.journal_digest,
    )?;
    Ok(verified)
}

/// Phase 1 (Supervisor): drain a source world, fence wake-on-connect, write
/// its pinned signed export archive, and persist `.migrations/<world>.json`.
///
/// # Errors
///
/// Refuses invalid names/actors, missing signing key, unknown or `Archived`
/// worlds, active pending migrations, export errors, or disk I/O errors.
pub async fn prepare_source(
    source: &mut Supervisor,
    world: &str,
    export_path: Option<&Path>,
    actor: &str,
) -> Result<MigrationReceipt, MigrationError> {
    validate_name_and_actor(world, actor)?;
    let signing_key = source
        .signing_key()
        .cloned()
        .ok_or(MigrationError::NoSigningKey)?;
    let (prior_state, prior_wake, jurisdiction) =
        check_source_eligible(source.root(), source.file(), world)?;
    let migration_id = fresh_migration_id();
    let export_path = resolve_export_path(source.root(), world, &migration_id, export_path)?;

    if prior_state == LifecycleState::Live {
        source.stop(world, actor).await?;
    }
    if prior_wake != WakeMode::Operator
        && let Err(error) = source.set_wake(world, WakeMode::Operator)
    {
        if prior_state == LifecycleState::Live {
            let _ = source.start(world, actor).await;
        }
        return Err(MigrationError::Other(error));
    }

    match export_and_persist_source_record(
        source.root(),
        world,
        jurisdiction.as_deref(),
        &signing_key,
        migration_id,
        export_path,
        prior_state,
        prior_wake,
        actor,
    )
    .await
    {
        Ok(receipt) => Ok(receipt),
        Err(error) => {
            if prior_wake != WakeMode::Operator {
                let _ = source.set_wake(world, prior_wake);
            }
            if prior_state == LifecycleState::Live {
                let _ = source.start(world, actor).await;
            }
            Err(error)
        }
    }
}

/// Phase 1 (Offline root): export an `Asleep` world from a stopped data
/// root, fence wake-on-connect, and persist `.migrations/<world>.json`.
///
/// # Errors
///
/// Refuses invalid names/actors, unknown/`Live`/`Archived` worlds, active
/// pending migrations, or export/I/O errors.
pub async fn prepare_offline(
    source_root: &Path,
    world: &str,
    signing_key: &SigningKey,
    export_path: Option<&Path>,
    actor: &str,
) -> Result<MigrationReceipt, MigrationError> {
    validate_name_and_actor(world, actor)?;
    let mut file = HostFile::read_or_rebuild(source_root)?;
    let (prior_state, prior_wake, jurisdiction) = check_source_eligible(source_root, &file, world)?;
    if prior_state == LifecycleState::Live {
        return Err(invalid_state(
            world,
            LifecycleState::Live,
            "world is recorded live in host.json: migrate via the running host or stop it first",
        ));
    }
    let migration_id = fresh_migration_id();
    let export_path = resolve_export_path(source_root, world, &migration_id, export_path)?;

    if prior_wake != WakeMode::Operator {
        file.set_wake(world, WakeMode::Operator)?;
        file.save(source_root)?;
    }

    match export_and_persist_source_record(
        source_root,
        world,
        jurisdiction.as_deref(),
        signing_key,
        migration_id,
        export_path,
        prior_state,
        prior_wake,
        actor,
    )
    .await
    {
        Ok(receipt) => Ok(receipt),
        Err(error) => {
            if prior_wake != WakeMode::Operator {
                let _ = file.set_wake(world, prior_wake);
                let _ = file.save(source_root);
            }
            Err(error)
        }
    }
}

/// Phase 2 (Supervisor): verify, restore, adopt unpinned (`#20660`), mark
/// `inbound.json` committed, and optionally start on `target` (rolling
/// target back atomically if start or marker write fails).
///
/// # Errors
///
/// Returns structured [`MigrationError`] leaving `target` clean on failure.
pub async fn apply_to_supervisor(
    target: &mut Supervisor,
    receipt: &MigrationReceipt,
    start_on_target: bool,
    actor: &str,
) -> Result<LifecycleState, MigrationError> {
    validate_name_and_actor(&receipt.world, actor)?;
    let mut marker = stage_and_verify_target_import(target.root(), target.file(), receipt).await?;

    if let Err(error) = target.adopt(&receipt.world, actor) {
        cleanup_staged_target(target.root(), &receipt.world);
        return Err(MigrationError::Other(error));
    }
    // Persist committed=true after adopt and BEFORE start so post-start live
    // writes never wedge crash-recovery resume.
    if let Err(error) = commit_inbound_marker(target.root(), &mut marker) {
        let _ = target.remove_uncommitted_adopt(&receipt.world);
        cleanup_staged_target(target.root(), &receipt.world);
        return Err(error);
    }
    if start_on_target {
        if let Err(error) = target.start(&receipt.world, actor).await {
            let _ = target.remove_uncommitted_adopt(&receipt.world);
            cleanup_staged_target(target.root(), &receipt.world);
            return Err(MigrationError::TargetStartFailed {
                world: receipt.world.clone(),
                reason: format!("{error:#}"),
            });
        }
        Ok(LifecycleState::Live)
    } else {
        Ok(LifecycleState::Asleep)
    }
}

/// Phase 2 (Supervisor, resumable): apply `receipt` to `target` with
/// optional start and idempotent crash-recovery resume (`ControlRequest::MigrateApply`).
///
/// # Errors
///
/// Returns structured [`MigrationError`] without clobbering any foreign
/// world or foreign migration marker.
pub async fn apply_to_supervisor_resumable(
    target: &mut Supervisor,
    receipt: &MigrationReceipt,
    start_on_target: bool,
    resume: bool,
    actor: &str,
) -> Result<ApplyOutcome, MigrationError> {
    if !resume {
        let state = apply_to_supervisor(target, receipt, start_on_target, actor).await?;
        return Ok(ApplyOutcome::from_receipt(receipt, state, false));
    }
    validate_name_and_actor(&receipt.world, actor)?;
    validate_receipt(receipt)?;
    let world = &receipt.world;
    match classify_resume_target(target.root(), target.file(), receipt)? {
        ResumeTargetAction::FreshApply => {
            let state = apply_to_supervisor(target, receipt, start_on_target, actor).await?;
            Ok(ApplyOutcome::from_receipt(receipt, state, false))
        }
        ResumeTargetAction::AlreadyPresent {
            uncommitted_marker,
            needs_adopt,
        } => {
            if needs_adopt {
                if uncommitted_marker.is_some() {
                    sync_dir_unix(target.root())?;
                }
                target.adopt(world, actor)?;
            }
            if let Some(mut marker) = uncommitted_marker {
                commit_inbound_marker(target.root(), &mut marker)?;
            }
            let state =
                ensure_target_started_if_requested(target, world, start_on_target, actor).await?;
            Ok(ApplyOutcome::from_receipt(receipt, state, true))
        }
    }
}

/// Phase 2 (Offline target root): verify, restore, and adopt a migration
/// export into a stopped root.
///
/// # Errors
/// Returns structured [`MigrationError`] leaving `target_root` clean on failure.
pub async fn apply_offline(
    target_root: &Path,
    receipt: &MigrationReceipt,
    actor: &str,
) -> Result<LifecycleState, MigrationError> {
    validate_name_and_actor(&receipt.world, actor)?;
    let mut file = HostFile::read_or_rebuild(target_root)?;
    let mut marker = stage_and_verify_target_import(target_root, &file, receipt).await?;

    if let Err(error) = file
        .adopt(target_root, &receipt.world, actor)
        .and_then(|()| file.save(target_root))
    {
        cleanup_staged_target(target_root, &receipt.world);
        return Err(MigrationError::Other(error));
    }
    if let Err(error) = commit_inbound_marker(target_root, &mut marker) {
        file.worlds.remove(&receipt.world);
        let _ = file.save(target_root);
        cleanup_staged_target(target_root, &receipt.world);
        return Err(error);
    }
    Ok(LifecycleState::Asleep)
}

/// Phase 2 (Offline resumable): apply `receipt` to `target_root`
/// idempotently, returning `(target_state, already_landed)`.
///
/// # Errors
/// Returns [`MigrationError::Collision`] on foreign resident worlds, or any
/// error from [`apply_offline`].
pub async fn apply_offline_resumable(
    target_root: &Path,
    receipt: &MigrationReceipt,
    actor: &str,
) -> Result<(LifecycleState, bool), MigrationError> {
    validate_name_and_actor(&receipt.world, actor)?;
    validate_receipt(receipt)?;
    let mut file = HostFile::read_or_rebuild(target_root)?;
    let world = &receipt.world;
    match classify_resume_target(target_root, &file, receipt)? {
        ResumeTargetAction::FreshApply => {
            Ok((apply_offline(target_root, receipt, actor).await?, false))
        }
        ResumeTargetAction::AlreadyPresent {
            uncommitted_marker,
            needs_adopt,
        } => {
            if needs_adopt {
                if uncommitted_marker.is_some() {
                    sync_dir_unix(target_root)?;
                }
                file.adopt(target_root, world, actor)?;
                file.save(target_root)?;
            }
            if let Some(mut marker) = uncommitted_marker {
                commit_inbound_marker(target_root, &mut marker)?;
            }
            let state = file
                .worlds
                .get(world)
                .map_or(LifecycleState::Asleep, |r| r.state);
            Ok((state, true))
        }
    }
}

/// Phase 3a (Supervisor): archive the drained source world after verifying
/// its on-disk journal still matches `(head_entries, journal_digest)`.
///
/// # Errors
/// Refuses unknown, `Live`, or rolled-back migrations and any journal divergence.
pub fn commit_source(
    source: &mut Supervisor,
    world: &str,
    journal_digest: &str,
    head_entries: u64,
    actor: &str,
) -> Result<CommitResult, MigrationError> {
    validate_name_and_actor(world, actor)?;
    let root = source.root().to_path_buf();
    let file = source.file().clone();
    run_commit(
        &root,
        &file,
        world,
        journal_digest,
        head_entries,
        "source world is live: prepare/drain before committing migration",
        |wake| {
            if let Some(w) = wake {
                source.set_wake(world, w)?;
            }
            source.archive(world, actor)?;
            Ok(())
        },
    )
}

/// Phase 3a (Offline root): archive the drained source world in `host.json`
/// and mark its `.migrations/<world>.json` record `Committed`.
///
/// # Errors
/// Refuses unknown, `Live`, or rolled-back migrations and any journal divergence.
pub fn commit_offline(
    source_root: &Path,
    world: &str,
    journal_digest: &str,
    head_entries: u64,
    actor: &str,
) -> Result<CommitResult, MigrationError> {
    validate_name_and_actor(world, actor)?;
    let mut file = HostFile::read_or_rebuild(source_root)?;
    let snapshot = file.clone();
    run_commit(
        source_root,
        &snapshot,
        world,
        journal_digest,
        head_entries,
        "source world is live: commit via the running host or stop it first",
        |wake| {
            if let Some(w) = wake {
                file.set_wake(world, w)?;
            }
            file.archive_offline(world, actor)?;
            file.save(source_root)?;
            Ok(())
        },
    )
}

/// Phase 3b (Supervisor): roll back a prepared migration after target
/// failure, restoring the source's prior wake mode and restarting it to
/// `Live` when `restart_live` is `true`.
///
/// Refuses to roll back an already-`Archived`, `TargetCommitted`, or
/// `Committed` source.
///
/// # Errors
///
/// Returns [`MigrationError::AlreadyCommitted`],
/// [`MigrationError::SourceDiverged`], or [`MigrationError::RollbackFailed`].
pub async fn rollback_source(
    source: &mut Supervisor,
    world: &str,
    journal_digest: &str,
    restart_live: bool,
    actor: &str,
) -> Result<RollbackResult, MigrationError> {
    rollback_source_with_cause(source, world, journal_digest, restart_live, actor, None).await
}

async fn rollback_source_with_cause(
    source: &mut Supervisor,
    world: &str,
    journal_digest: &str,
    restart_live: bool,
    actor: &str,
    cause: Option<&str>,
) -> Result<RollbackResult, MigrationError> {
    validate_name_and_actor(world, actor)?;
    let (mut pending, record) =
        validate_rollback_preconditions(source.root(), source.file(), world, journal_digest)?;

    if let Some(ref existing) = pending
        && record.wake != existing.receipt.source_prior_wake
    {
        source.set_wake(world, existing.receipt.source_prior_wake)?;
    }

    let final_state = if restart_live && record.state == LifecycleState::Asleep {
        if let Err(error) = source.start(world, actor).await {
            let rollback_err = format!("{error:#}");
            record_rollback_failure(source.root(), world, pending.as_mut(), cause, &rollback_err);
            return Err(MigrationError::RollbackFailed {
                world: world.to_owned(),
                cause: cause.unwrap_or("operator rollback").to_owned(),
                rollback_error: rollback_err,
            });
        }
        LifecycleState::Live
    } else {
        record.state
    };

    finalize_rollback_record(source.root(), world, pending, final_state, cause)
}

/// Phase 3b (Offline root): roll back a prepared offline migration,
/// restoring the source's prior wake mode and marking the record
/// `RolledBack`. Refuses if already `Archived`, `TargetCommitted`, or
/// `Committed`.
///
/// # Errors
///
/// Returns [`MigrationError::AlreadyCommitted`] or
/// [`MigrationError::SourceDiverged`].
pub fn rollback_offline(
    source_root: &Path,
    world: &str,
    journal_digest: &str,
    actor: &str,
) -> Result<RollbackResult, MigrationError> {
    rollback_offline_with_cause(source_root, world, journal_digest, actor, None)
}

fn rollback_offline_with_cause(
    source_root: &Path,
    world: &str,
    journal_digest: &str,
    actor: &str,
    cause: Option<&str>,
) -> Result<RollbackResult, MigrationError> {
    validate_name_and_actor(world, actor)?;
    let mut file = HostFile::read_or_rebuild(source_root)?;
    let (pending, record) =
        validate_rollback_preconditions(source_root, &file, world, journal_digest)?;

    if let Some(ref existing) = pending
        && record.wake != existing.receipt.source_prior_wake
    {
        file.set_wake(world, existing.receipt.source_prior_wake)?;
        file.save(source_root)?;
    }
    finalize_rollback_record(source_root, world, pending, record.state, cause)
}

/// Persist [`MigrationPhase::TargetCommitted`] and bind `target_root` on
/// `<source_root>/.migrations/<world>.json` immediately after Phase 2 succeeds
/// on target (#20627).
///
/// Once persisted, manual rollback is refused so a Phase 3 failure cannot
/// revive the source into split-brain while the world is already live on target.
///
/// # Errors
///
/// Returns [`MigrationError::InvalidInput`] on an invalid world name, equal
/// roots, or conflicting `target_root`; [`MigrationError::NoPendingMigration`]
/// if no source migration record exists for `world`;
/// [`MigrationError::InvalidState`] if the migration was already rolled back;
/// [`MigrationError::AlreadyCommitted`] if it is already committed; or an I/O
/// error if persisting the record fails.
pub fn record_target_committed(
    source_root: &Path,
    world: &str,
    target_root: &Path,
) -> Result<(), MigrationError> {
    validate_name(world).map_err(|error| MigrationError::InvalidInput(format!("{error:#}")))?;
    check_distinct_roots(source_root, target_root)?;
    let Some(mut record) = read_migration_record(source_root, world)? else {
        return Err(MigrationError::NoPendingMigration {
            world: world.to_owned(),
        });
    };
    match record.phase {
        MigrationPhase::RolledBack => {
            return Err(invalid_state(
                world,
                record.receipt.source_prior_state,
                format!(
                    "migration {} was already rolled back: prepare a fresh migration before recording target commit",
                    record.receipt.migration_id
                ),
            ));
        }
        MigrationPhase::Committed => {
            return Err(MigrationError::AlreadyCommitted {
                world: world.to_owned(),
            });
        }
        MigrationPhase::Prepared | MigrationPhase::TargetCommitted => {
            check_bound_target_root(&record, target_root)?;
        }
    }
    record.target_root = Some(target_root.to_path_buf());
    record.phase = MigrationPhase::TargetCommitted;
    record.updated_at_secs = now_secs();
    write_json_atomic(&source_record_path(source_root, world), &record)
}

/// Verify that `target_root` matches any destination root already bound on
/// `record` (#20627).
///
/// # Errors
///
/// Returns [`MigrationError::InvalidInput`] if `record.target_root` is set to
/// a different normalized path than `target_root`.
pub fn check_bound_target_root(
    record: &MigrationRecord,
    target_root: &Path,
) -> Result<(), MigrationError> {
    if let Some(ref existing) = record.target_root {
        let (exp_norm, act_norm) = (
            normalize_root_path(existing),
            normalize_root_path(target_root),
        );
        if act_norm != exp_norm {
            let binding = if record.phase == MigrationPhase::TargetCommitted {
                "committed on"
            } else {
                "already bound to"
            };
            return Err(MigrationError::InvalidInput(format!(
                "migration {} for world {:?} is {binding} target root {}, not {}",
                record.receipt.migration_id,
                record.receipt.world,
                exp_norm.display(),
                act_norm.display()
            )));
        }
    }
    Ok(())
}

/// Verify that `target_root` / `target_file` genuinely holds the world for
/// a [`MigrationPhase::TargetCommitted`] source migration record (#20627).
///
/// # Errors
///
/// Returns [`MigrationError::InvalidInput`] or [`MigrationError::Collision`]
/// if `target_root` does not match or does not hold the committed world.
pub fn verify_target_committed_destination(
    target_root: &Path,
    target_file: &HostFile,
    record: &MigrationRecord,
) -> Result<LifecycleState, MigrationError> {
    let world = &record.receipt.world;
    let id = &record.receipt.migration_id;
    check_bound_target_root(record, target_root)?;
    let Some(target_world) = target_file.worlds.get(world) else {
        return Err(MigrationError::InvalidInput(format!(
            "target root {} does not record world {world:?} for target_committed migration {id}",
            target_root.display()
        )));
    };
    if !target_root.join(world).is_dir() {
        return Err(MigrationError::InvalidInput(format!(
            "target world directory {} is missing for target_committed migration {id}",
            target_root.join(world).display()
        )));
    }
    let Some(marker) = read_inbound_marker(target_root, world)? else {
        return Err(collision(
            world,
            format!(
                "target root {} has no committed inbound marker for {world:?} (migration {id})",
                target_root.display()
            ),
        ));
    };
    if !marker.committed || !marker.matches_receipt(&record.receipt) {
        return Err(collision(
            world,
            format!("target inbound marker for {world:?} does not match committed migration {id}"),
        ));
    }
    Ok(target_world.state)
}

/// Execute a full 3-phase atomic migration between two [`Supervisor`] hosts.
///
/// # Errors
///
/// Returns the target failure after rolling back `source` (or
/// [`MigrationError::RollbackFailed`] if rollback itself fails).
pub async fn migrate_between_supervisors(
    source: &mut Supervisor,
    target: &mut Supervisor,
    world: &str,
    options: &MigrationOptions,
) -> Result<MigrationOutcome, MigrationError> {
    check_distinct_roots(source.root(), target.root())?;
    let receipt = prepare_source(
        source,
        world,
        options.export_path.as_deref(),
        &options.actor,
    )
    .await?;
    let target_buf = target.root().to_path_buf();
    update_source_record(source.root(), world, |r| r.target_root = Some(target_buf))?;

    match apply_to_supervisor(target, &receipt, options.start_on_target, &options.actor).await {
        Ok(target_state) => {
            record_target_committed(source.root(), world, target.root())?;
            commit_source(
                source,
                world,
                &receipt.journal_digest,
                receipt.head_entries,
                &options.actor,
            )?;
            Ok(committed_outcome(receipt, target_state, false))
        }
        Err(phase2_err) => {
            let cause = format!("{phase2_err}");
            let restart_live = receipt.source_prior_state == LifecycleState::Live;
            rollback_source_with_cause(
                source,
                world,
                &receipt.journal_digest,
                restart_live,
                &options.actor,
                Some(&cause),
            )
            .await?;
            Err(phase2_err)
        }
    }
}

/// Crash-recovery idempotent resume between two [`Supervisor`] instances.
///
/// # Errors
///
/// Refuses missing/rolled-back records, live/diverged sources, conflicting
/// bound target roots, or genuine Q1 collisions on target.
pub async fn resume_between_supervisors(
    source: &mut Supervisor,
    target: &mut Supervisor,
    world: &str,
    options: &MigrationOptions,
) -> Result<MigrationOutcome, MigrationError> {
    let record = match load_resume_state(
        source.root(),
        target.root(),
        source.file(),
        target.file(),
        world,
        &options.actor,
    )? {
        ResumeLoad::AlreadyCommitted(outcome) => return Ok(outcome),
        ResumeLoad::Pending(record) => record,
    };
    let receipt = record.receipt.clone();
    let target_state = if record.phase == MigrationPhase::TargetCommitted {
        let _ = verify_target_committed_destination(target.root(), target.file(), &record)?;
        ensure_target_started_if_requested(target, world, options.start_on_target, &options.actor)
            .await?
    } else {
        let applied = apply_to_supervisor_resumable(
            target,
            &receipt,
            options.start_on_target,
            true,
            &options.actor,
        )
        .await?;
        record_target_committed(source.root(), world, target.root())?;
        applied.state
    };
    commit_source(
        source,
        world,
        &receipt.journal_digest,
        receipt.head_entries,
        &options.actor,
    )?;
    Ok(committed_outcome(receipt, target_state, true))
}

/// Execute a full 3-phase atomic offline migration between two stopped data
/// roots (`Asleep` on source -> `Asleep` on target, source `Archived`).
///
/// # Errors
///
/// Returns the Phase 2 failure after rolling back the source wake fence.
pub async fn migrate_between_roots(
    source_root: &Path,
    target_root: &Path,
    world: &str,
    signing_key: &SigningKey,
    options: &MigrationOptions,
) -> Result<MigrationOutcome, MigrationError> {
    check_distinct_roots(source_root, target_root)?;
    let receipt = prepare_offline(
        source_root,
        world,
        signing_key,
        options.export_path.as_deref(),
        &options.actor,
    )
    .await?;
    let target_buf = target_root.to_path_buf();
    update_source_record(source_root, world, |r| r.target_root = Some(target_buf))?;

    match apply_offline(target_root, &receipt, &options.actor).await {
        Ok(target_state) => {
            record_target_committed(source_root, world, target_root)?;
            commit_offline(
                source_root,
                world,
                &receipt.journal_digest,
                receipt.head_entries,
                &options.actor,
            )?;
            Ok(committed_outcome(receipt, target_state, false))
        }
        Err(phase2_err) => {
            let cause = format!("{phase2_err}");
            rollback_offline_with_cause(
                source_root,
                world,
                &receipt.journal_digest,
                &options.actor,
                Some(&cause),
            )?;
            Err(phase2_err)
        }
    }
}

/// Crash-recovery idempotent resume between two offline data roots.
///
/// # Errors
///
/// Refuses missing/rolled-back records, live/diverged sources, conflicting
/// bound target roots, or genuine Q1 collisions on target.
pub async fn resume_between_roots(
    source_root: &Path,
    target_root: &Path,
    world: &str,
    options: &MigrationOptions,
) -> Result<MigrationOutcome, MigrationError> {
    let source_file = HostFile::read_or_rebuild(source_root)?;
    let target_file = HostFile::read_or_rebuild(target_root)?;
    let record = match load_resume_state(
        source_root,
        target_root,
        &source_file,
        &target_file,
        world,
        &options.actor,
    )? {
        ResumeLoad::AlreadyCommitted(outcome) => return Ok(outcome),
        ResumeLoad::Pending(record) => record,
    };
    let receipt = record.receipt.clone();
    let target_state = if record.phase == MigrationPhase::TargetCommitted {
        verify_target_committed_destination(target_root, &target_file, &record)?
    } else {
        let (state, _already_landed) =
            apply_offline_resumable(target_root, &receipt, &options.actor).await?;
        record_target_committed(source_root, world, target_root)?;
        state
    };
    commit_offline(
        source_root,
        world,
        &receipt.journal_digest,
        receipt.head_entries,
        &options.actor,
    )?;
    Ok(committed_outcome(receipt, target_state, true))
}

/// Phase 1 for [`crate::node_control::NodeControl`] (`id serve --world-host`).
#[cfg(unix)]
pub(crate) async fn prepare_node_control(
    host: &HostLifecycle,
    hub: &WorldHub,
    signing_key: Option<&SigningKey>,
    world: &str,
    export_path: Option<&Path>,
    actor: &str,
) -> Result<MigrationReceipt, MigrationError> {
    validate_name_and_actor(world, actor)?;
    let signing_key = signing_key.ok_or(MigrationError::NoSigningKey)?;
    let initial_snapshot = host.snapshot();
    let (_initial_state, prior_wake, jurisdiction) =
        check_source_eligible(host.root(), &initial_snapshot, world)?;
    let migration_id = fresh_migration_id();
    let export_path = resolve_export_path(host.root(), world, &migration_id, export_path)?;

    // Fence wake-on-connect FIRST, then re-snapshot live state to close any TOCTOU window.
    if prior_wake != WakeMode::Operator {
        host.set_wake(world, WakeMode::Operator)?;
    }
    let prior_state = match host.snapshot().worlds.get(world).map(|r| r.state) {
        Some(LifecycleState::Archived) => {
            if prior_wake != WakeMode::Operator {
                let _ = host.set_wake(world, prior_wake);
            }
            return Err(invalid_state(
                world,
                LifecycleState::Archived,
                "restore it to asleep before migrating",
            ));
        }
        Some(state) => state,
        None => return Err(unknown_world(world)),
    };

    if prior_state == LifecycleState::Live
        && let Err(error) =
            host.operator_transition(world, LifecycleState::Live, LifecycleState::Asleep, actor)
    {
        if prior_wake != WakeMode::Operator {
            let _ = host.set_wake(world, prior_wake);
        }
        return Err(MigrationError::Other(error));
    }
    if let Err(error) = hub.close(world).await {
        unwind_node_control_prepare(host, hub, world, prior_state, prior_wake, actor).await;
        return Err(MigrationError::Other(error));
    }

    match export_and_persist_source_record(
        host.root(),
        world,
        jurisdiction.as_deref(),
        signing_key,
        migration_id,
        export_path,
        prior_state,
        prior_wake,
        actor,
    )
    .await
    {
        Ok(receipt) => Ok(receipt),
        Err(error) => {
            unwind_node_control_prepare(host, hub, world, prior_state, prior_wake, actor).await;
            Err(error)
        }
    }
}

/// Phase 2 for [`crate::node_control::NodeControl`] (`id serve --world-host`):
/// atomically verifies, restores, adopts, marks `inbound.json` committed, and
/// optionally starts the world in `WorldHub`, rolling back the uncommitted
/// adopt, directory, and marker on any start or marker-write failure.
#[cfg(unix)]
pub(crate) async fn apply_node_control(
    host: &HostLifecycle,
    hub: &WorldHub,
    receipt: &MigrationReceipt,
    start_on_target: bool,
    resume: bool,
    actor: &str,
) -> Result<ApplyOutcome, MigrationError> {
    validate_name_and_actor(&receipt.world, actor)?;
    validate_receipt(receipt)?;
    let world = &receipt.world;

    if resume {
        let snapshot = host.snapshot();
        if let ResumeTargetAction::AlreadyPresent {
            uncommitted_marker,
            needs_adopt,
        } = classify_resume_target(host.root(), &snapshot, receipt)?
        {
            if needs_adopt {
                if uncommitted_marker.is_some() {
                    sync_dir_unix(host.root())?;
                }
                host.adopt(world, actor)?;
            }
            if let Some(mut marker) = uncommitted_marker {
                commit_inbound_marker(host.root(), &mut marker)?;
            }
            let state =
                ensure_node_target_started_if_requested(host, hub, world, start_on_target, actor)
                    .await?;
            return Ok(ApplyOutcome::from_receipt(receipt, state, true));
        }
    }

    let snapshot = host.snapshot();
    let mut marker = stage_and_verify_target_import(host.root(), &snapshot, receipt).await?;
    if let Err(error) = host.adopt(world, actor) {
        cleanup_staged_target(host.root(), world);
        return Err(MigrationError::Other(error));
    }
    if let Err(error) = commit_inbound_marker(host.root(), &mut marker) {
        let _ = host.remove_uncommitted_adopt(world);
        cleanup_staged_target(host.root(), world);
        return Err(error);
    }
    let final_state = if start_on_target {
        match start_on_node_control(host, hub, world, actor).await {
            Ok(state) => state,
            Err(error) => {
                let _ = host.remove_uncommitted_adopt(world);
                cleanup_staged_target(host.root(), world);
                return Err(error);
            }
        }
    } else {
        LifecycleState::Asleep
    };
    Ok(ApplyOutcome::from_receipt(receipt, final_state, false))
}

/// Phase 3a for [`crate::node_control::NodeControl`].
#[cfg(unix)]
pub(crate) fn commit_node_control(
    host: &HostLifecycle,
    world: &str,
    journal_digest: &str,
    head_entries: u64,
    actor: &str,
) -> Result<CommitResult, MigrationError> {
    validate_name_and_actor(world, actor)?;
    let snapshot = host.snapshot();
    run_commit(
        host.root(),
        &snapshot,
        world,
        journal_digest,
        head_entries,
        "source world is live: prepare/drain before committing migration",
        |wake| {
            if let Some(w) = wake {
                host.set_wake(world, w)?;
            }
            host.operator_transition(
                world,
                LifecycleState::Asleep,
                LifecycleState::Archived,
                actor,
            )?;
            Ok(())
        },
    )
}

/// Phase 3b for [`crate::node_control::NodeControl`].
#[cfg(unix)]
pub(crate) async fn rollback_node_control(
    host: &HostLifecycle,
    hub: &WorldHub,
    world: &str,
    journal_digest: &str,
    restart_live: bool,
    actor: &str,
) -> Result<RollbackResult, MigrationError> {
    validate_name_and_actor(world, actor)?;
    let snapshot = host.snapshot();
    let (mut pending, record) =
        validate_rollback_preconditions(host.root(), &snapshot, world, journal_digest)?;

    if let Some(ref existing) = pending
        && record.wake != existing.receipt.source_prior_wake
    {
        host.set_wake(world, existing.receipt.source_prior_wake)?;
    }

    let final_state = if restart_live && record.state == LifecycleState::Asleep {
        match start_on_node_control(host, hub, world, actor).await {
            Ok(state) => state,
            Err(MigrationError::TargetStartFailed { reason, .. }) => {
                record_rollback_failure(host.root(), world, pending.as_mut(), None, &reason);
                return Err(MigrationError::RollbackFailed {
                    world: world.to_owned(),
                    cause: "operator rollback".to_owned(),
                    rollback_error: reason,
                });
            }
            Err(error) => return Err(error),
        }
    } else {
        record.state
    };

    finalize_rollback_record(host.root(), world, pending, final_state, None)
}

#[cfg(unix)]
async fn unwind_node_control_prepare(
    host: &HostLifecycle,
    hub: &WorldHub,
    world: &str,
    prior_state: LifecycleState,
    prior_wake: WakeMode,
    actor: &str,
) {
    if prior_wake != WakeMode::Operator {
        let _ = host.set_wake(world, prior_wake);
    }
    if prior_state == LifecycleState::Live
        && host
            .operator_transition(world, LifecycleState::Asleep, LifecycleState::Live, actor)
            .is_ok()
        && hub.lease(Some(world), None).await.is_err()
    {
        let _ = host.undo_start(world, actor);
    }
}

#[cfg(unix)]
async fn start_on_node_control(
    host: &HostLifecycle,
    hub: &WorldHub,
    world: &str,
    actor: &str,
) -> Result<LifecycleState, MigrationError> {
    host.operator_transition(world, LifecycleState::Asleep, LifecycleState::Live, actor)
        .map_err(|error| MigrationError::TargetStartFailed {
            world: world.to_owned(),
            reason: format!("{error:#}"),
        })?;
    match hub.lease(Some(world), None).await {
        Ok(lease) => {
            drop(lease);
            Ok(LifecycleState::Live)
        }
        Err(error) => {
            let _ = host.undo_start(world, actor);
            Err(MigrationError::TargetStartFailed {
                world: world.to_owned(),
                reason: error.message().to_owned(),
            })
        }
    }
}

#[cfg(unix)]
async fn ensure_node_target_started_if_requested(
    host: &HostLifecycle,
    hub: &WorldHub,
    world: &str,
    start_on_target: bool,
    actor: &str,
) -> Result<LifecycleState, MigrationError> {
    let state = host
        .snapshot()
        .worlds
        .get(world)
        .map(|r| r.state)
        .ok_or_else(|| {
            MigrationError::InvalidInput(format!(
                "target root {} does not record world {world:?}",
                host.root().display()
            ))
        })?;
    if start_on_target && state == LifecycleState::Asleep {
        return start_on_node_control(host, hub, world, actor).await;
    }
    Ok(state)
}

impl InboundMigrationMarker {
    /// Construct a target-side inbound marker from a Phase 1 receipt.
    #[must_use]
    pub fn from_receipt(receipt: &MigrationReceipt, committed: bool) -> Self {
        Self {
            version: MIGRATION_RECEIPT_VERSION,
            migration_id: receipt.migration_id.clone(),
            world: receipt.world.clone(),
            head_entries: receipt.head_entries,
            journal_digest: receipt.journal_digest.clone(),
            source_key: receipt.source_key.clone(),
            committed,
            at_secs: now_secs(),
        }
    }

    /// Whether this inbound marker proves ownership of `receipt`'s handoff.
    #[must_use]
    pub fn matches_receipt(&self, receipt: &MigrationReceipt) -> bool {
        self.version == MIGRATION_RECEIPT_VERSION
            && self.migration_id == receipt.migration_id
            && self.world == receipt.world
            && self.head_entries == receipt.head_entries
            && self.journal_digest == receipt.journal_digest
            && self.source_key == receipt.source_key
    }
}

fn validate_name_and_actor(world: &str, actor: &str) -> Result<(), MigrationError> {
    validate_name(world).map_err(|error| MigrationError::InvalidInput(format!("{error:#}")))?;
    check_operator_actor(actor)
        .map_err(|error| MigrationError::InvalidInput(format!("{error:#}")))?;
    Ok(())
}

fn validate_receipt(receipt: &MigrationReceipt) -> Result<(), MigrationError> {
    if receipt.version != MIGRATION_RECEIPT_VERSION {
        return Err(MigrationError::InvalidInput(format!(
            "unsupported migration receipt version {} (expected {MIGRATION_RECEIPT_VERSION})",
            receipt.version
        )));
    }
    if receipt.migration_id.is_empty() {
        return Err(MigrationError::InvalidInput(
            "migration receipt has empty migration_id".to_owned(),
        ));
    }
    if receipt.journal_digest.is_empty() {
        return Err(MigrationError::InvalidInput(
            "migration receipt has empty journal_digest".to_owned(),
        ));
    }
    validate_name(&receipt.world)
        .map_err(|error| MigrationError::InvalidInput(format!("{error:#}")))?;
    let _ = parse_source_key(&receipt.source_key)?;
    Ok(())
}

fn collision(world: &str, reason: impl Into<String>) -> MigrationError {
    MigrationError::Collision {
        world: world.to_owned(),
        reason: reason.into(),
    }
}

fn invalid_state(world: &str, state: LifecycleState, reason: impl Into<String>) -> MigrationError {
    MigrationError::InvalidState {
        world: world.to_owned(),
        state,
        reason: reason.into(),
    }
}

fn unknown_world(world: &str) -> MigrationError {
    MigrationError::UnknownWorld {
        world: world.to_owned(),
    }
}

const fn committed_outcome(
    receipt: MigrationReceipt,
    target_state: LifecycleState,
    resumed: bool,
) -> MigrationOutcome {
    MigrationOutcome {
        receipt,
        phase: MigrationPhase::Committed,
        source_state: LifecycleState::Archived,
        target_state,
        resumed,
    }
}

fn check_head_pair(
    world: &str,
    expected_entries: u64,
    expected_digest: &str,
    actual_entries: u64,
    actual_digest: &str,
) -> Result<(), MigrationError> {
    if actual_entries != expected_entries {
        return Err(MigrationError::EntriesMismatch {
            world: world.to_owned(),
            expected: expected_entries,
            actual: actual_entries,
        });
    }
    if actual_digest.is_empty() || actual_digest != expected_digest {
        return Err(MigrationError::DigestMismatch {
            world: world.to_owned(),
            expected: expected_digest.to_owned(),
            actual: actual_digest.to_owned(),
        });
    }
    Ok(())
}

fn check_source_eligible(
    source_root: &Path,
    file: &HostFile,
    world: &str,
) -> Result<(LifecycleState, WakeMode, Option<String>), MigrationError> {
    let record = file.worlds.get(world).ok_or_else(|| unknown_world(world))?;
    if record.state == LifecycleState::Archived {
        return Err(invalid_state(
            world,
            LifecycleState::Archived,
            "restore it to asleep before migrating",
        ));
    }
    if let Some(existing) = read_migration_record(source_root, world)?
        && matches!(
            existing.phase,
            MigrationPhase::Prepared | MigrationPhase::TargetCommitted
        )
    {
        return Err(MigrationError::PendingMigrationExists {
            world: world.to_owned(),
            migration_id: existing.receipt.migration_id,
            phase: existing.phase,
        });
    }
    Ok((
        record.state,
        record.wake,
        record.jurisdiction().map(str::to_owned),
    ))
}

fn check_target_admission(
    target_root: &Path,
    target_file: &HostFile,
    receipt: &MigrationReceipt,
) -> Result<(), MigrationError> {
    let world = &receipt.world;
    if target_file.worlds.contains_key(world) {
        return Err(collision(
            world,
            format!(
                "world {world:?} is already recorded in target data root {}",
                target_root.display()
            ),
        ));
    }
    if target_root.join(world).exists() {
        return Err(collision(
            world,
            format!(
                "world directory {} already exists in target data root",
                target_root.join(world).display()
            ),
        ));
    }
    let staging = target_root.join(format!(".{world}.importing"));
    if staging.exists() {
        return Err(collision(
            world,
            format!(
                "staging directory {} already exists in target data root",
                staging.display()
            ),
        ));
    }
    if let Some(existing) = read_inbound_marker(target_root, world)?
        && existing.migration_id != receipt.migration_id
    {
        return Err(collision(
            world,
            format!(
                "inbound migration marker for world {world:?} belongs to another migration {}",
                existing.migration_id
            ),
        ));
    }
    if let Some(tombstone) =
        crate::host_drill::tombstone_refusal(target_root, world, receipt.head_entries)?
    {
        return Err(MigrationError::Tombstoned {
            world: world.clone(),
            tombstone_head: tombstone.journal_head,
            export_head: receipt.head_entries,
        });
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn export_and_persist_source_record(
    source_root: &Path,
    world: &str,
    jurisdiction: Option<&str>,
    signing_key: &SigningKey,
    migration_id: String,
    export_path: PathBuf,
    prior_state: LifecycleState,
    prior_wake: WakeMode,
    actor: &str,
) -> Result<MigrationReceipt, MigrationError> {
    let manifest =
        export_quiesced_world(source_root, world, jurisdiction, signing_key, &export_path).await?;
    let receipt = match build_verified_receipt(
        source_root,
        world,
        migration_id,
        &manifest,
        export_path.clone(),
        prior_state,
        prior_wake,
    ) {
        Ok(receipt) => receipt,
        Err(error) => {
            let _ = std::fs::remove_file(&export_path);
            return Err(error);
        }
    };
    let record = MigrationRecord {
        receipt: receipt.clone(),
        phase: MigrationPhase::Prepared,
        target_root: None,
        actor: actor.to_owned(),
        updated_at_secs: receipt.created_at_secs,
        last_error: None,
    };
    if let Err(error) = write_json_atomic(&source_record_path(source_root, world), &record) {
        let _ = std::fs::remove_file(&export_path);
        return Err(error);
    }
    Ok(receipt)
}

async fn stage_and_verify_target_import(
    target_root: &Path,
    target_file: &HostFile,
    receipt: &MigrationReceipt,
) -> Result<InboundMigrationMarker, MigrationError> {
    verify_receipt_against_export(receipt).await?;
    check_target_admission(target_root, target_file, receipt)?;
    let pinned_source = parse_source_key(&receipt.source_key)?;
    let marker = InboundMigrationMarker::from_receipt(receipt, false);
    write_inbound_marker(target_root, &marker)?;

    let manifest = match restore_export_dir(
        target_root,
        target_file,
        &receipt.export_path,
        pinned_source,
    )
    .await
    {
        Ok(manifest) => manifest,
        Err(error) => {
            remove_inbound_marker(target_root, &receipt.world);
            return Err(classify_restore_error(&receipt.world, &error));
        }
    };
    if let Err(error) = verify_restored_target(target_root, receipt, &manifest) {
        cleanup_staged_target(target_root, &receipt.world);
        return Err(error);
    }
    if let Err(error) = sync_dir_unix(target_root) {
        cleanup_staged_target(target_root, &receipt.world);
        return Err(error);
    }
    Ok(marker)
}

fn cleanup_staged_target(target_root: &Path, world: &str) {
    let _ = std::fs::remove_dir_all(target_root.join(world));
    remove_inbound_marker(target_root, world);
}

enum ResumeTargetAction {
    FreshApply,
    AlreadyPresent {
        uncommitted_marker: Option<InboundMigrationMarker>,
        needs_adopt: bool,
    },
}

fn classify_resume_target(
    target_root: &Path,
    target_file: &HostFile,
    receipt: &MigrationReceipt,
) -> Result<ResumeTargetAction, MigrationError> {
    let world = &receipt.world;
    let matching = read_inbound_marker(target_root, world)?.filter(|m| m.matches_receipt(receipt));
    let in_host_file = target_file.worlds.contains_key(world);
    let dir_exists = target_root.join(world).exists();
    match (in_host_file || dir_exists, matching) {
        (false, m) => {
            cleanup_orphaned_staging_if_safe(target_root, world, m.is_some())?;
            Ok(ResumeTargetAction::FreshApply)
        }
        (true, Some(m)) => {
            if !dir_exists {
                return Err(collision(
                    world,
                    "target host file records world without directory",
                ));
            }
            let uncommitted_marker = if m.committed {
                None
            } else {
                verify_disk_head_matches_receipt(target_root, receipt)?;
                Some(m)
            };
            Ok(ResumeTargetAction::AlreadyPresent {
                uncommitted_marker,
                needs_adopt: !in_host_file,
            })
        }
        (true, None) => Err(collision(
            world,
            format!(
                "world {world:?} already exists in target root without a matching migration marker for {}",
                receipt.migration_id
            ),
        )),
    }
}

fn commit_inbound_marker(
    target_root: &Path,
    marker: &mut InboundMigrationMarker,
) -> Result<(), MigrationError> {
    marker.committed = true;
    marker.at_secs = now_secs();
    write_inbound_marker(target_root, marker)
}

fn run_commit(
    source_root: &Path,
    file: &HostFile,
    world: &str,
    journal_digest: &str,
    head_entries: u64,
    live_reason: &str,
    archive_fn: impl FnOnce(Option<WakeMode>) -> Result<(), MigrationError>,
) -> Result<CommitResult, MigrationError> {
    let record = file.worlds.get(world).ok_or_else(|| unknown_world(world))?;
    verify_source_head(source_root, world, Some(head_entries), journal_digest)?;
    let pending = read_migration_record(source_root, world)?;
    if let Some(ref existing) = pending {
        if existing.phase == MigrationPhase::RolledBack {
            return Err(invalid_state(
                world,
                record.state,
                format!(
                    "migration {} was already rolled back: prepare a fresh migration before committing",
                    existing.receipt.migration_id
                ),
            ));
        }
        if existing.receipt.journal_digest != journal_digest
            || existing.receipt.head_entries != head_entries
        {
            return Err(MigrationError::SourceDiverged {
                world: world.to_owned(),
                expected_entries: existing.receipt.head_entries,
                expected_digest: existing.receipt.journal_digest.clone(),
                actual_entries: head_entries,
                actual_digest: journal_digest.to_owned(),
            });
        }
    }
    let already_committed = if record.state == LifecycleState::Archived {
        true
    } else if record.state == LifecycleState::Live {
        return Err(invalid_state(world, LifecycleState::Live, live_reason));
    } else {
        let restore_wake = pending
            .as_ref()
            .filter(|existing| record.wake != existing.receipt.source_prior_wake)
            .map(|existing| existing.receipt.source_prior_wake);
        archive_fn(restore_wake)?;
        false
    };
    if let Some(mut existing) = pending {
        existing.phase = MigrationPhase::Committed;
        existing.updated_at_secs = now_secs();
        existing.last_error = None;
        write_json_atomic(&source_record_path(source_root, world), &existing)?;
    }
    Ok(CommitResult {
        world: world.to_owned(),
        state: LifecycleState::Archived,
        journal_digest: journal_digest.to_owned(),
        head_entries,
        already_committed,
    })
}

fn validate_rollback_preconditions(
    source_root: &Path,
    file: &HostFile,
    world: &str,
    journal_digest: &str,
) -> Result<(Option<MigrationRecord>, crate::host::WorldRecord), MigrationError> {
    let pending = read_migration_record(source_root, world)?;
    if let Some(ref existing) = pending
        && matches!(
            existing.phase,
            MigrationPhase::TargetCommitted | MigrationPhase::Committed
        )
    {
        return Err(MigrationError::AlreadyCommitted {
            world: world.to_owned(),
        });
    }
    let record = file
        .worlds
        .get(world)
        .ok_or_else(|| unknown_world(world))?
        .clone();
    if record.state == LifecycleState::Archived {
        return Err(MigrationError::AlreadyCommitted {
            world: world.to_owned(),
        });
    }
    verify_source_head(source_root, world, None, journal_digest)?;
    Ok((pending, record))
}

fn record_rollback_failure(
    source_root: &Path,
    world: &str,
    pending: Option<&mut MigrationRecord>,
    cause: Option<&str>,
    rollback_err: &str,
) {
    if let Some(existing) = pending {
        existing.updated_at_secs = now_secs();
        existing.last_error = Some(match cause {
            Some(c) => format!("target failed ({c}); rollback failed ({rollback_err})"),
            None => format!("rollback failed ({rollback_err})"),
        });
        let _ = write_json_atomic(&source_record_path(source_root, world), existing);
    }
}

fn finalize_rollback_record(
    source_root: &Path,
    world: &str,
    pending: Option<MigrationRecord>,
    final_state: LifecycleState,
    cause: Option<&str>,
) -> Result<RollbackResult, MigrationError> {
    if let Some(mut existing) = pending {
        existing.phase = MigrationPhase::RolledBack;
        existing.updated_at_secs = now_secs();
        existing.last_error = cause.map(str::to_owned);
        write_json_atomic(&source_record_path(source_root, world), &existing)?;
    }
    Ok(RollbackResult {
        world: world.to_owned(),
        state: final_state,
        rolled_back: true,
    })
}

enum ResumeLoad {
    AlreadyCommitted(MigrationOutcome),
    Pending(MigrationRecord),
}

fn load_resume_state(
    source_root: &Path,
    target_root: &Path,
    source_file: &HostFile,
    target_file: &HostFile,
    world: &str,
    actor: &str,
) -> Result<ResumeLoad, MigrationError> {
    validate_name_and_actor(world, actor)?;
    check_distinct_roots(source_root, target_root)?;
    let record = read_migration_record(source_root, world)?.ok_or_else(|| {
        MigrationError::NoPendingMigration {
            world: world.to_owned(),
        }
    })?;
    validate_receipt(&record.receipt)?;
    if record.phase == MigrationPhase::Committed {
        let source_state = source_file
            .worlds
            .get(world)
            .map_or(LifecycleState::Archived, |r| r.state);
        let target_state = target_file
            .worlds
            .get(world)
            .map_or(LifecycleState::Asleep, |r| r.state);
        return Ok(ResumeLoad::AlreadyCommitted(MigrationOutcome {
            receipt: record.receipt,
            phase: MigrationPhase::Committed,
            source_state,
            target_state,
            resumed: true,
        }));
    }
    if record.phase == MigrationPhase::RolledBack {
        let state = source_file
            .worlds
            .get(world)
            .map_or(LifecycleState::Asleep, |r| r.state);
        return Err(invalid_state(
            world,
            state,
            "migration was already rolled back: start a fresh migration",
        ));
    }
    check_bound_target_root(&record, target_root)?;
    let source_record = source_file
        .worlds
        .get(world)
        .ok_or_else(|| unknown_world(world))?;
    if source_record.state == LifecycleState::Live {
        return Err(invalid_state(
            world,
            LifecycleState::Live,
            "source world was restarted after prepare and may have diverged",
        ));
    }
    verify_source_head(
        source_root,
        world,
        Some(record.receipt.head_entries),
        &record.receipt.journal_digest,
    )?;
    Ok(ResumeLoad::Pending(record))
}

async fn export_quiesced_world(
    source_root: &Path,
    world: &str,
    jurisdiction: Option<&str>,
    signing_key: &SigningKey,
    export_path: &Path,
) -> Result<crate::world_export::ExportManifest, MigrationError> {
    if let Some(parent) = export_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let (service, _report) =
        open_in_root_with_jurisdiction(source_root, world, jurisdiction).await?;
    let exported = export_world_to_file(&service, signing_key, export_path).await;
    let shutdown = service.world().shutdown().await;
    let manifest = exported?;
    shutdown?;
    Ok(manifest)
}

fn build_verified_receipt(
    source_root: &Path,
    world: &str,
    migration_id: String,
    manifest: &crate::world_export::ExportManifest,
    export_path: PathBuf,
    source_prior_state: LifecycleState,
    source_prior_wake: WakeMode,
) -> Result<MigrationReceipt, MigrationError> {
    if manifest.world != world {
        return Err(MigrationError::TamperedExport(format!(
            "exported manifest named world {:?}, expected {world:?}",
            manifest.world
        )));
    }
    let (disk_entries, disk_digest) = read_journal_head(&source_root.join(world))?;
    check_head_pair(
        world,
        manifest.entries,
        &manifest.journal_digest,
        disk_entries,
        &disk_digest,
    )?;
    Ok(MigrationReceipt {
        version: MIGRATION_RECEIPT_VERSION,
        migration_id,
        world: world.to_owned(),
        head_entries: manifest.entries,
        journal_digest: manifest.journal_digest.clone(),
        source_key: manifest.source.clone(),
        header_version: manifest.header_version,
        export_nonce: manifest.nonce.clone(),
        export_path,
        source_prior_state,
        source_prior_wake,
        created_at_secs: now_secs(),
    })
}

fn verify_restored_target(
    target_root: &Path,
    receipt: &MigrationReceipt,
    manifest: &crate::world_export::ExportManifest,
) -> Result<(), MigrationError> {
    check_head_pair(
        &receipt.world,
        receipt.head_entries,
        &receipt.journal_digest,
        manifest.entries,
        &manifest.journal_digest,
    )?;
    verify_disk_head_matches_receipt(target_root, receipt)
}

fn verify_disk_head_matches_receipt(
    target_root: &Path,
    receipt: &MigrationReceipt,
) -> Result<(), MigrationError> {
    let (actual_entries, actual_digest) = read_journal_head(&target_root.join(&receipt.world))?;
    check_head_pair(
        &receipt.world,
        receipt.head_entries,
        &receipt.journal_digest,
        actual_entries,
        &actual_digest,
    )
}

fn verify_source_head(
    source_root: &Path,
    world: &str,
    expected_entries: Option<u64>,
    expected_digest: &str,
) -> Result<(), MigrationError> {
    let (actual_entries, actual_digest) = read_journal_head(&source_root.join(world))?;
    let expected_count = expected_entries.unwrap_or(actual_entries);
    if actual_entries != expected_count || actual_digest != expected_digest {
        return Err(MigrationError::SourceDiverged {
            world: world.to_owned(),
            expected_entries: expected_count,
            expected_digest: expected_digest.to_owned(),
            actual_entries,
            actual_digest,
        });
    }
    Ok(())
}

fn classify_restore_error(world: &str, error: &anyhow::Error) -> MigrationError {
    let message = format!("{error:#}");
    if message.contains("already in this data root") || message.contains("already exists") {
        return collision(world, message);
    }
    if message.contains("tombstone") {
        return MigrationError::Other(anyhow::anyhow!("{message}"));
    }
    MigrationError::TamperedExport(message)
}

async fn ensure_target_started_if_requested(
    target: &mut Supervisor,
    world: &str,
    start_on_target: bool,
    actor: &str,
) -> Result<LifecycleState, MigrationError> {
    let state = target
        .file()
        .worlds
        .get(world)
        .map(|r| r.state)
        .ok_or_else(|| {
            MigrationError::InvalidInput(format!(
                "target root {} does not record world {world:?}",
                target.root().display()
            ))
        })?;
    if start_on_target && state == LifecycleState::Asleep {
        target
            .start(world, actor)
            .await
            .map_err(|error| MigrationError::TargetStartFailed {
                world: world.to_owned(),
                reason: format!("{error:#}"),
            })?;
        return Ok(LifecycleState::Live);
    }
    Ok(state)
}

fn cleanup_orphaned_staging_if_safe(
    target_root: &Path,
    world: &str,
    marker_matches: bool,
) -> Result<(), MigrationError> {
    let staging = target_root.join(format!(".{world}.importing"));
    if !staging.exists() {
        return Ok(());
    }
    if marker_matches || read_inbound_marker(target_root, world)?.is_none() {
        std::fs::remove_dir_all(&staging)?;
        return Ok(());
    }
    Err(collision(
        world,
        format!(
            "orphaned staging directory {} belongs to another migration",
            staging.display()
        ),
    ))
}

fn update_source_record(
    source_root: &Path,
    world: &str,
    mutate: impl FnOnce(&mut MigrationRecord),
) -> Result<(), MigrationError> {
    if let Some(mut record) = read_migration_record(source_root, world)? {
        mutate(&mut record);
        record.updated_at_secs = now_secs();
        write_json_atomic(&source_record_path(source_root, world), &record)?;
    }
    Ok(())
}

fn resolve_export_path(
    source_root: &Path,
    world: &str,
    migration_id: &str,
    override_path: Option<&Path>,
) -> Result<PathBuf, MigrationError> {
    let raw = match override_path {
        Some(path) => path.to_path_buf(),
        None => default_export_path(source_root, world, migration_id),
    };
    std::path::absolute(&raw).map_err(MigrationError::Io)
}

fn normalize_root_path(root: &Path) -> PathBuf {
    std::fs::canonicalize(root)
        .or_else(|_| std::path::absolute(root))
        .unwrap_or_else(|_| root.to_path_buf())
}

fn check_distinct_roots(source_root: &Path, target_root: &Path) -> Result<(), MigrationError> {
    let left = normalize_root_path(source_root);
    let right = normalize_root_path(target_root);
    if left == right {
        return Err(MigrationError::InvalidInput(format!(
            "source and target data roots must differ (both resolve to {})",
            left.display()
        )));
    }
    Ok(())
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

fn read_json_optional<T: for<'de> Deserialize<'de>>(
    path: &Path,
) -> Result<Option<T>, MigrationError> {
    match std::fs::read(path) {
        Ok(bytes) => {
            let value = serde_json::from_slice(&bytes).map_err(|error| {
                MigrationError::InvalidInput(format!("parsing {}: {error}", path.display()))
            })?;
            Ok(Some(value))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(MigrationError::Io(error)),
    }
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), MigrationError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec_pretty(value)
        .map_err(|error| MigrationError::Other(anyhow::anyhow!("serializing JSON: {error}")))?;
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = path.with_file_name(format!(".{file_name}.tmp"));
    std::fs::write(&tmp, &bytes)?;
    let handle = std::fs::File::open(&tmp)?;
    handle.sync_all()?;
    drop(handle);
    std::fs::rename(&tmp, path)?;
    if let Some(parent) = path.parent() {
        sync_dir_unix(parent)?;
    }
    Ok(())
}

#[cfg(unix)]
fn sync_dir_unix(dir: &Path) -> Result<(), MigrationError> {
    let handle = std::fs::File::open(dir)?;
    handle.sync_all()?;
    Ok(())
}

#[cfg(not(unix))]
fn sync_dir_unix(_dir: &Path) -> Result<(), MigrationError> {
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod serde_tests {
    use super::*;

    #[test]
    fn test_migration_options_json_roundtrip_and_rejects_unknown_fields() {
        let opts = MigrationOptions::default();
        let mut value = serde_json::to_value(&opts).unwrap();
        let roundtrip: MigrationOptions = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(roundtrip, opts);

        value
            .as_object_mut()
            .unwrap()
            .insert("injected".to_owned(), serde_json::json!(true));
        let err = serde_json::from_value::<MigrationOptions>(value).unwrap_err();
        assert!(
            err.to_string().contains("unknown field"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn test_rollback_result_json_roundtrip_and_rejects_unknown_fields() {
        let res = RollbackResult {
            world: "world-test".to_owned(),
            state: LifecycleState::Asleep,
            rolled_back: true,
        };
        let mut value = serde_json::to_value(&res).unwrap();
        let roundtrip: RollbackResult = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(roundtrip, res);

        value
            .as_object_mut()
            .unwrap()
            .insert("injected".to_owned(), serde_json::json!(true));
        let err = serde_json::from_value::<RollbackResult>(value).unwrap_err();
        assert!(
            err.to_string().contains("unknown field"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn test_host_migration_structs_reject_unknown_fields() {
        let injected = r#"{"injected":true}"#;
        for err in [
            serde_json::from_str::<MigrationReceipt>(injected).unwrap_err(),
            serde_json::from_str::<MigrationRecord>(injected).unwrap_err(),
            serde_json::from_str::<InboundMigrationMarker>(injected).unwrap_err(),
            serde_json::from_str::<MigrationOptions>(injected).unwrap_err(),
            serde_json::from_str::<MigrationOutcome>(injected).unwrap_err(),
            serde_json::from_str::<ApplyOutcome>(injected).unwrap_err(),
            serde_json::from_str::<CommitResult>(injected).unwrap_err(),
            serde_json::from_str::<RollbackResult>(injected).unwrap_err(),
        ] {
            assert!(
                err.to_string().contains("unknown field"),
                "unexpected error: {err}"
            );
        }
    }
}
