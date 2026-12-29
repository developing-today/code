//! Hosted read-only world replica placement, durable registry, and single-writer
//! isolation (#20628, hosted worlds v3 R2).
//!
//! A hosted data root may serve writable worlds (tracked in `host.json` by
//! [`crate::host`]) and read-only replicas (tracked in `.replicas/registry.json`
//! by [`HostReplicaRegistry`]), **never both for the same world name or world ID**.
//!
//! ## Core invariants (#20628 Q1, Q2, Q3)
//!
//! 1. **Single-writer isolation (bidirectional):**
//!    - Placing a replica refuses any name or verified `world_id` already present
//!      in `host.json` (`Live`, `Asleep`, or `Archived`), on disk as an unadopted
//!      world directory, covered by a `#18856` deletion tombstone, or involved in
//!      an active `#20627` migration (`.migrations/` source record or inbound
//!      marker).
//!    - Creating, adopting, importing, or migrating a writable world refuses any
//!      name or `world_id` already occupied by a hosted replica (via
//!      [`check_no_replica_collision`] and [`check_no_replica_collision_for_dir`]).
//!    - The hidden metadata directory name [`.replicas`](REPLICA_DIR_NAME) is
//!      reserved by [`crate::host::validate_name`].
//! 2. **Structural never-promote posture (Q3):**
//!    - Every placement records `is_replica: true` and
//!      `promotion_policy: PromotionPolicy::NeverPromote` (`"never_promote"`).
//!    - [`HostReplicaRegistry::promote`] unconditionally fails with
//!      [`ReplicaError::PromotionForbidden`] and never mutates `.replicas/` or
//!      `host.json`. Recovery after writer loss is always an explicit operator
//!      action: remove the replica, confirm the old writer is fenced, and restore
//!      a new writer incarnation via `id host import` / [`crate::host::import_into_root`].
//! 3. **Crash-safe atomic placement and refresh (Q2):**
//!    - Signed `id-world-export/1` snapshots and signed F12.13 replication frame
//!      batches are cryptographically verified against the operator-pinned Ed25519
//!      verifying key and staged into a new generation directory
//!      `<root>/.replicas/<name>/gen-<N>/`.
//!    - Refresh enforces strict monotonic cursor progression
//!      ([`ReplicaError::CursorRegression`]) and rejects conflicting history at the
//!      same cursor ([`ReplicaError::DivergedHistory`]).
//!    - `<root>/.replicas/registry.json` is the single atomic commit point
//!      (write `.registry.json.tmp` -> `sync_all` -> `rename` -> dirsync). Any
//!      verification, restore, or I/O error removes only the staged generation and
//!      leaves the prior valid replica 100% byte-identical.
//! 4. **Read-only serving parity (#1240):**
//!    - Opening a placed replica re-checks symlink safety, canonical containment,
//!      and the BLAKE3 digest of on-disk `journal.jsonl` against the persisted
//!      verified digest before opening via [`crate::world_store::open_replica`]
//!      or [`crate::world_store::open_replica_with_admission`], attaching the
//!      verified [`crate::world::ReplicaStatus`] onto the read-only [`WorldHandle`].

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::directory::Directory;
use crate::host::{HostFile, validate_name};
use crate::host_migration::MigrationPhase;
use crate::world::{
    DurableReceiver, JournalEntry, PromotionPolicy, ReceiverProgress, ReplicaCursor, ReplicaLag,
    ReplicaStatus as WorldReplicaStatus, SignedAdmissionLease, WorldHandle, WorldLimits,
    WriterHead, inspect_replica_cursor, parse_replica_journal, restore_replica_entries,
};
use crate::world_export::{
    ExportSetKind, import_world_from_file, journal_digest_bytes, verify_export_set,
};
use crate::world_limits::RuntimeLimits;
use crate::world_session::{WorldService, decode_hex, encode_hex};
use crate::world_storage::JOURNAL_FILE;
use crate::world_store::OpenReport;

/// Hidden directory inside a data root holding hosted read-only replicas and
/// their durable registry (`<root>/.replicas/registry.json`).
///
/// Reserved by `crate::host::validate_name` so no writable world can share this
/// directory name.
pub const REPLICA_DIR_NAME: &str = ".replicas";

/// Registry filename inside [`REPLICA_DIR_NAME`].
pub const REPLICA_REGISTRY_FILE: &str = "registry.json";

/// Schema version of `<root>/.replicas/registry.json`.
pub const REPLICA_REGISTRY_VERSION: u32 = 1;

const DIRECTORY_SIDECAR_FILE: &str = "directory.jsonl";

/// Structured errors returned by [`HostReplicaRegistry`] and hosted replica helpers (#20628).
#[derive(Debug, Error)]
pub enum ReplicaError {
    /// Invalid placement name or world ID.
    #[error("invalid replica name: {0}")]
    InvalidName(String),
    /// Invalid data root, symlink violation, or path containment violation.
    #[error("invalid replica path: {0}")]
    InvalidPath(String),
    /// Source verifying key is not 64 hex digits.
    #[error("invalid pinned source key: {0}")]
    InvalidSourceKey(String),
    /// Same data root already hosts (or contains on disk) a writable world with
    /// this placement name or world ID.
    #[error(
        "cannot place replica {name:?} for world {world_id:?}: writable world collision ({reason})"
    )]
    WriterCollision {
        /// Requested placement name.
        name: String,
        /// Verified world ID.
        world_id: String,
        /// Specific collision reason.
        reason: String,
    },
    /// Same data root records a deletion tombstone (#18856) for this world or name.
    #[error(
        "cannot place replica {name:?} for world {world_id:?}: world has a deletion tombstone in this data root"
    )]
    Tombstoned {
        /// Requested placement name.
        name: String,
        /// Verified world ID.
        world_id: String,
    },
    /// Same data root has an active migration record or inbound marker (#20627).
    #[error(
        "cannot place replica {name:?} for world {world_id:?}: an active migration occupies this world in this data root"
    )]
    ActiveMigrationCollision {
        /// Requested placement name.
        name: String,
        /// Verified world ID.
        world_id: String,
    },
    /// A replica already exists under this placement name and `refresh` was `false`.
    #[error(
        "hosted replica {name:?} (world {world_id:?}) already exists: pass --refresh to advance it atomically"
    )]
    AlreadyExists {
        /// Existing placement name.
        name: String,
        /// Existing world ID.
        world_id: String,
    },
    /// Another placement in the same data root already replicates this `world_id`.
    #[error(
        "world {world_id:?} is already replicated in this data root under placement {existing_name:?} (refused alias {name:?})"
    )]
    WorldAlreadyReplicated {
        /// Requested placement name.
        name: String,
        /// Existing placement name already tracking this world.
        existing_name: String,
        /// Verified world ID.
        world_id: String,
    },
    /// No hosted replica exists under this placement name (or world ID).
    #[error("no hosted replica named {name:?} in this data root")]
    NotFound {
        /// Requested placement name or world ID.
        name: String,
    },
    /// Structural Q3 refusal: a replica is never promoted to writer in place.
    #[error(
        "promotion forbidden for hosted replica {name:?} (world {world_id:?}): a replica is never promoted to writer; remove the replica, confirm the old writer is fenced, and restore a new writer incarnation explicitly"
    )]
    PromotionForbidden {
        /// Placement name.
        name: String,
        /// World ID (or placement name if unplaced).
        world_id: String,
    },
    /// Refresh input disagrees with the existing placement's `world_id` or pinned source key.
    #[error("replica refresh mismatch for {name:?}: {reason}")]
    RefreshMismatch {
        /// Placement name.
        name: String,
        /// Explanation of mismatch.
        reason: String,
    },
    /// Refresh input stands behind the existing verified replica cursor.
    #[error(
        "refused cursor regression for replica {name:?}: existing cursor (entries={}, sequence={}) cannot move backward to (entries={}, sequence={})",
        existing.entries,
        existing.sequence,
        candidate.entries,
        candidate.sequence
    )]
    CursorRegression {
        /// Placement name.
        name: String,
        /// Existing persisted cursor.
        existing: ReplicaCursor,
        /// Regressed candidate cursor.
        candidate: ReplicaCursor,
    },
    /// Refresh input has the exact same cursor as the existing replica but a different journal digest.
    #[error(
        "refused diverged history for replica {name:?} at cursor (entries={}, sequence={}): journal digest disagrees with existing verified placement",
        cursor.entries,
        cursor.sequence
    )]
    DivergedHistory {
        /// Placement name.
        name: String,
        /// Shared cursor coordinate where histories diverged.
        cursor: ReplicaCursor,
    },
    /// Export archive or signed replication frames failed cryptographic or structural verification.
    #[error("replica verification failed: {0}")]
    VerificationFailed(String),
    /// Persisted `.replicas/registry.json` failed parsing or invariant validation.
    #[error("corrupt replica registry: {0}")]
    CorruptRegistry(String),
    /// Persisted replica data on disk failed digest, cursor, or open validation.
    #[error("corrupt hosted replica {name:?}: {reason}")]
    CorruptReplica {
        /// Placement name.
        name: String,
        /// Detailed corruption reason.
        reason: String,
    },
    /// Filesystem I/O error.
    #[error("replica I/O error: {0}")]
    Io(String),
}

/// Durable metadata for one hosted read-only replica persisted in
/// `<root>/.replicas/registry.json` (#20628).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplicaPlacement {
    /// Local placement name inside `<root>/.replicas/`.
    pub name: String,
    /// Monotonically increasing generation counter (`>= 1`) selecting `gen-{generation:08}`.
    pub generation: u64,
    /// Verified watermark status (`world_id`, `entries`, `sequence`, `header_version`,
    /// `is_replica: true`, `promotion_policy: "never_promote"`, `source_key_hex`,
    /// `verified_at_unix_secs`, `journal_digest`).
    #[serde(flatten)]
    pub status: WorldReplicaStatus,
}

impl ReplicaPlacement {
    /// Verified world ID carried by this placement.
    #[must_use]
    pub fn world_id(&self) -> &str {
        &self.status.world_id
    }

    /// Exact verified [`ReplicaCursor`].
    #[must_use]
    pub const fn cursor(&self) -> ReplicaCursor {
        self.status.cursor
    }

    /// Lowercase hex Ed25519 source verifying key pinned for this placement.
    #[must_use]
    pub fn source_key_hex(&self) -> &str {
        self.status.source_key_hex.as_deref().unwrap_or("")
    }

    /// Canonical lowercase hex BLAKE3 digest of the verified `journal.jsonl`.
    #[must_use]
    pub fn journal_digest(&self) -> &str {
        self.status.journal_digest.as_deref().unwrap_or("")
    }

    /// Decode the pinned Ed25519 verifying key bytes.
    ///
    /// # Errors
    ///
    /// Fails with [`ReplicaError::CorruptRegistry`] if the stored hex is malformed.
    pub fn source_key_bytes(&self) -> Result<[u8; 32], ReplicaError> {
        let hex =
            self.status.source_key_hex.as_deref().ok_or_else(|| {
                ReplicaError::CorruptRegistry("missing source_key_hex".to_owned())
            })?;
        parse_source_key_hex(hex).map_err(|err| ReplicaError::CorruptRegistry(err.to_string()))
    }
}

/// Operator- and CLI-facing status of one hosted read-only replica (#20628).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostedReplicaStatus {
    /// Local placement name inside `<root>/.replicas/`.
    pub name: String,
    /// Active verified generation number (`>= 1`).
    pub generation: u64,
    /// Verified watermark and structural never-promote status (flattened into JSON).
    #[serde(flatten)]
    pub status: WorldReplicaStatus,
    /// Deterministic lag report against a known [`WriterHead`], when requested.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lag: Option<ReplicaLag>,
}

/// Alias for [`HostedReplicaStatus`] at the module boundary (`host_replica::ReplicaStatus`).
pub type ReplicaStatus = HostedReplicaStatus;

impl HostedReplicaStatus {
    /// Build a status snapshot from a durable [`ReplicaPlacement`] without lag evaluation.
    #[must_use]
    pub fn from_placement(placement: &ReplicaPlacement) -> Self {
        Self {
            name: placement.name.clone(),
            generation: placement.generation,
            status: placement.status.clone(),
            lag: None,
        }
    }

    /// Attach a deterministic [`ReplicaLag`] evaluated against `writer_head`.
    #[must_use]
    pub fn with_writer_head(mut self, writer_head: impl std::borrow::Borrow<WriterHead>) -> Self {
        self.lag = Some(self.status.compute_lag(writer_head.borrow()));
        self
    }

    /// Verified world ID carried by this hosted replica.
    #[must_use]
    pub fn world_id(&self) -> &str {
        &self.status.world_id
    }

    /// Exact verified [`ReplicaCursor`].
    #[must_use]
    pub const fn cursor(&self) -> ReplicaCursor {
        self.status.cursor
    }
}

/// Confirmation returned when a hosted replica is removed from a data root (#20628).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemovedReplica {
    /// Placement name that was removed.
    pub name: String,
    /// Verified world ID that was replicated.
    pub world_id: String,
    /// Last verified cursor held by the removed replica.
    pub cursor: ReplicaCursor,
    /// Always `true` on successful removal.
    pub removed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ReplicaRegistryFile {
    version: u32,
    data_root: PathBuf,
    placements: BTreeMap<String, ReplicaPlacement>,
}

impl ReplicaRegistryFile {
    fn empty(root: &Path) -> Self {
        Self {
            version: REPLICA_REGISTRY_VERSION,
            data_root: canonical_or_plain(root),
            placements: BTreeMap::new(),
        }
    }
}

/// Durable registry managing hosted read-only replicas inside one host data root (#20628).
#[derive(Clone, Debug)]
pub struct HostReplicaRegistry {
    root: PathBuf,
    file: ReplicaRegistryFile,
}

impl HostReplicaRegistry {
    /// Open the hosted replica registry for `root`.
    ///
    /// If `<root>/.replicas/registry.json` does not exist yet, opens an empty
    /// registry without creating any files or directories on disk. If it does
    /// exist and is corrupt, tampered, symlinked, or bound to a different data
    /// root, fails closed with [`ReplicaError::CorruptRegistry`] or
    /// [`ReplicaError::InvalidPath`].
    ///
    /// # Errors
    ///
    /// Fails if `root` does not exist or is not a directory, if `.replicas` or
    /// any placement path is a symlink or escapes containment, or if
    /// `registry.json` fails schema or invariant validation.
    pub fn open(root: impl AsRef<Path>) -> Result<Self, ReplicaError> {
        let root = root.as_ref().to_path_buf();
        let file = load_registry_file(&root)?;
        Ok(Self { root, file })
    }

    /// Data root directory this registry manages.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Reload registry state from disk and return all placed replicas in
    /// deterministic sorted order by placement name.
    ///
    /// # Errors
    ///
    /// Fails if the persisted registry is corrupt or violates path safety.
    pub fn list(&self) -> Result<Vec<HostedReplicaStatus>, ReplicaError> {
        let fresh = load_registry_file(&self.root)?;
        Ok(fresh
            .placements
            .values()
            .map(HostedReplicaStatus::from_placement)
            .collect())
    }

    /// Look up one placement by placement name (falling back to unique `world_id`).
    ///
    /// # Errors
    ///
    /// Fails with [`ReplicaError::NotFound`] if no placement matches, or on
    /// registry corruption.
    pub fn get(&self, name: &str) -> Result<ReplicaPlacement, ReplicaError> {
        let fresh = load_registry_file(&self.root)?;
        lookup_placement(&fresh, name).cloned()
    }

    /// Inspect one hosted replica's verified status without lag evaluation.
    ///
    /// # Errors
    ///
    /// Fails with [`ReplicaError::NotFound`] if absent, or on registry corruption.
    pub fn status(&self, name: &str) -> Result<HostedReplicaStatus, ReplicaError> {
        self.status_with_writer_head(name, None)
    }

    /// Inspect one hosted replica's verified status and optionally compute
    /// deterministic lag against `writer_head`.
    ///
    /// # Errors
    ///
    /// Fails with [`ReplicaError::NotFound`] if absent, or on registry corruption.
    pub fn status_with_writer_head(
        &self,
        name: &str,
        writer_head: Option<WriterHead>,
    ) -> Result<HostedReplicaStatus, ReplicaError> {
        let placement = self.get(name)?;
        let status = HostedReplicaStatus::from_placement(&placement);
        Ok(match writer_head {
            Some(head) => status.with_writer_head(head),
            None => status,
        })
    }

    /// Inspect one hosted replica's verified status and optionally evaluate lag
    /// against explicit writer `(entries, sequence)` coordinates.
    ///
    /// # Errors
    ///
    /// Fails with [`ReplicaError::NotFound`] if absent, [`ReplicaError::InvalidName`]
    /// if `writer_sequence` is supplied without `writer_entries`, or on registry
    /// corruption.
    pub fn status_with_writer_coords(
        &self,
        name: &str,
        writer_entries: Option<u64>,
        writer_sequence: Option<u64>,
    ) -> Result<HostedReplicaStatus, ReplicaError> {
        let head = match (writer_entries, writer_sequence) {
            (Some(entries), seq) => Some(WriterHead::new(entries, seq)),
            (None, None) => None,
            (None, Some(_)) => {
                return Err(ReplicaError::InvalidName(
                    "writer_sequence requires writer_entries".to_owned(),
                ));
            }
        };
        self.status_with_writer_head(name, head)
    }

    /// Return the verified, symlink-free, contained active generation directory
    /// for `name`.
    ///
    /// # Errors
    ///
    /// Fails if the placement does not exist, fails symlink/containment checks,
    /// or its generation directory is missing.
    pub fn active_data_dir(&self, name: &str) -> Result<PathBuf, ReplicaError> {
        let placement = self.get(name)?;
        verified_generation_dir(&self.root, &placement)
    }

    /// Place (or atomically refresh when `refresh == true`) a hosted read-only
    /// replica from a signed `id-world-export/1` archive file.
    ///
    /// Reads `<root>/host.json` (or rebuilds from disk) to enforce bidirectional
    /// single-writer isolation.
    ///
    /// # Errors
    ///
    /// Fails closed on invalid names/paths, failed cryptographic verification,
    /// non-snapshot export sets, writer/tombstone/migration collisions, duplicate
    /// placements, cursor regression, diverged history, or I/O errors. On any
    /// error during refresh, the previously committed replica and `registry.json`
    /// remain 100% untouched.
    pub async fn place_from_export(
        &mut self,
        name: Option<&str>,
        export_path: &Path,
        pinned_source: [u8; 32],
        refresh: bool,
    ) -> Result<HostedReplicaStatus, ReplicaError> {
        self.place_from_export_inner(None, name, export_path, pinned_source, refresh)
            .await
    }

    /// As [`Self::place_from_export`], using an already-loaded [`HostFile`]
    /// snapshot (used by running `Supervisor` and `NodeControl` handlers).
    ///
    /// # Errors
    ///
    /// As [`Self::place_from_export`].
    pub async fn place_from_export_with_host_file(
        &mut self,
        host_file: &HostFile,
        name: Option<&str>,
        export_path: &Path,
        pinned_source: [u8; 32],
        refresh: bool,
    ) -> Result<HostedReplicaStatus, ReplicaError> {
        self.place_from_export_inner(Some(host_file), name, export_path, pinned_source, refresh)
            .await
    }

    async fn place_from_export_inner(
        &mut self,
        host_file: Option<&HostFile>,
        name: Option<&str>,
        export_path: &Path,
        pinned_source: [u8; 32],
        refresh: bool,
    ) -> Result<HostedReplicaStatus, ReplicaError> {
        if let Some(requested) = name {
            validate_replica_name(requested)?;
        }
        let meta = tokio::fs::metadata(export_path).await.map_err(|err| {
            ReplicaError::InvalidPath(format!("export {}: {err}", export_path.display()))
        })?;
        if !meta.is_file() {
            return Err(ReplicaError::InvalidPath(format!(
                "export {} is not a regular file",
                export_path.display()
            )));
        }

        // Pre-verify every signed frame BEFORE touching `.replicas/`.
        let file = tokio::fs::File::open(export_path).await.map_err(|err| {
            ReplicaError::VerificationFailed(format!("opening {}: {err}", export_path.display()))
        })?;
        let mut reader = tokio::io::BufReader::new(file);
        let verified = verify_export_set(&mut reader, pinned_source)
            .await
            .map_err(|err| ReplicaError::VerificationFailed(format!("{err:#}")))?;
        if verified.manifest.set_kind != ExportSetKind::Snapshot
            || verified.manifest.base_ordinal != 0
        {
            return Err(ReplicaError::VerificationFailed(format!(
                "hosted replica placement requires a full snapshot export at base_ordinal 0 (got {:?} at {})",
                verified.manifest.set_kind, verified.manifest.base_ordinal
            )));
        }

        let world_id = verified.manifest.world.clone();
        validate_replica_name(&world_id)?;
        let placement_name = name.unwrap_or(&world_id).to_owned();
        let pinned_hex = encode_hex(&pinned_source);

        // Reload fresh from disk before checking collisions & computing generation.
        self.file = load_registry_file(&self.root)?;
        let existing = check_placement_admission(
            &self.file,
            &placement_name,
            &world_id,
            &pinned_hex,
            refresh,
        )?;
        check_no_writer_or_tombstone_or_migration_collision(
            &self.root,
            host_file,
            &placement_name,
            &world_id,
        )?;

        let (placement_dir, gen_dir, next_gen, created_placement_dir) =
            prepare_staging_generation(&self.root, &placement_name, existing.as_ref())?;

        if let Err(err) = import_world_from_file(export_path, &gen_dir, pinned_source).await {
            cleanup_failed_stage(&placement_dir, &gen_dir, created_placement_dir);
            return Err(ReplicaError::VerificationFailed(format!("{err:#}")));
        }

        let expected_digest = if verified.manifest.journal_digest.is_empty() {
            None
        } else {
            Some(verified.manifest.journal_digest.as_str())
        };

        self.finalize_staged_generation(StagedGeneration {
            placement_name,
            world_id,
            pinned_hex,
            placement_dir,
            gen_dir,
            next_gen,
            created_placement_dir,
            existing,
            expected_entries: Some(verified.manifest.entries),
            expected_header_version: Some(verified.manifest.header_version),
            expected_digest,
        })
    }

    /// Place (or atomically refresh when `refresh == true`) a hosted read-only
    /// replica directly from a signed F12.13 replication snapshot frame batch
    /// (`SignedReplicationEnvelope` wire bytes).
    ///
    /// Reuses [`DurableReceiver`] cryptographic verification with zero
    /// duplicated signing logic and the exact same generation-flipped atomic
    /// commit boundary as [`Self::place_from_export`].
    ///
    /// # Errors
    ///
    /// Fails closed on invalid names/paths, bad signatures/chains, missing or
    /// trailing terminal frames, collisions, cursor regression, diverged
    /// history, or I/O errors.
    pub fn place_from_signed_frames(
        &mut self,
        name: Option<&str>,
        world_id: &str,
        pinned_source: [u8; 32],
        session_nonce: [u8; 16],
        frames: &[Vec<u8>],
        refresh: bool,
    ) -> Result<HostedReplicaStatus, ReplicaError> {
        if let Some(requested) = name {
            validate_replica_name(requested)?;
        }
        validate_replica_name(world_id)?;
        if frames.is_empty() {
            return Err(ReplicaError::VerificationFailed(
                "signed replication frame batch is empty".to_owned(),
            ));
        }

        let placement_name = name.unwrap_or(world_id).to_owned();
        let pinned_hex = encode_hex(&pinned_source);

        self.file = load_registry_file(&self.root)?;
        let existing =
            check_placement_admission(&self.file, &placement_name, world_id, &pinned_hex, refresh)?;
        check_no_writer_or_tombstone_or_migration_collision(
            &self.root,
            None,
            &placement_name,
            world_id,
        )?;

        let (placement_dir, gen_dir, next_gen, created_placement_dir) =
            prepare_staging_generation(&self.root, &placement_name, existing.as_ref())?;

        let receive_res = (|| -> Result<u64, ReplicaError> {
            let mut receiver =
                DurableReceiver::open(&gen_dir, world_id, pinned_source).map_err(|err| {
                    ReplicaError::VerificationFailed(format!("opening receiver: {err}"))
                })?;
            receiver.begin_session(session_nonce);
            let mut committed = None;
            for frame in frames {
                if committed.is_some() {
                    return Err(ReplicaError::VerificationFailed(
                        "signed frame batch contains frames after its terminal frame".to_owned(),
                    ));
                }
                match receiver.accept_frame(frame).map_err(|err| {
                    ReplicaError::VerificationFailed(format!("frame refused: {err}"))
                })? {
                    ReceiverProgress::Committed { cursor } => committed = Some(cursor),
                    ReceiverProgress::Staged { .. } => {}
                }
            }
            let cursor = committed.ok_or_else(|| {
                ReplicaError::VerificationFailed(
                    "signed frame batch ended before its terminal frame".to_owned(),
                )
            })?;
            Ok(cursor.ordinal)
        })();

        let committed_entries = match receive_res {
            Ok(entries) => entries,
            Err(err) => {
                cleanup_failed_stage(&placement_dir, &gen_dir, created_placement_dir);
                return Err(err);
            }
        };

        self.finalize_staged_generation(StagedGeneration {
            placement_name,
            world_id: world_id.to_owned(),
            pinned_hex,
            placement_dir,
            gen_dir,
            next_gen,
            created_placement_dir,
            existing,
            expected_entries: Some(committed_entries),
            expected_header_version: None,
            expected_digest: None,
        })
    }

    fn finalize_staged_generation(
        &mut self,
        staged: StagedGeneration<'_>,
    ) -> Result<HostedReplicaStatus, ReplicaError> {
        let verified = verify_staged_generation(
            &staged.gen_dir,
            &staged.placement_name,
            &staged.world_id,
            staged.expected_entries,
            staged.expected_header_version,
            staged.expected_digest,
            staged.existing.as_ref(),
        );
        let (cursor, actual_digest) = match verified {
            Ok(pair) => pair,
            Err(err) => {
                cleanup_failed_stage(
                    &staged.placement_dir,
                    &staged.gen_dir,
                    staged.created_placement_dir,
                );
                return Err(err);
            }
        };

        if let Err(err) = sync_dir(&staged.gen_dir).and_then(|()| sync_dir(&staged.placement_dir)) {
            cleanup_failed_stage(
                &staged.placement_dir,
                &staged.gen_dir,
                staged.created_placement_dir,
            );
            return Err(err);
        }

        let status = WorldReplicaStatus::new(&staged.world_id, cursor)
            .with_source_key_hex(&staged.pinned_hex)
            .with_verified_at_unix_secs(now_secs())
            .with_journal_digest(actual_digest);
        if let Err(err) = status.validate() {
            cleanup_failed_stage(
                &staged.placement_dir,
                &staged.gen_dir,
                staged.created_placement_dir,
            );
            return Err(ReplicaError::VerificationFailed(format!("{err:#}")));
        }

        let placement = ReplicaPlacement {
            name: staged.placement_name.clone(),
            generation: staged.next_gen,
            status,
        };

        let mut next_file = self.file.clone();
        next_file
            .placements
            .insert(staged.placement_name.clone(), placement.clone());
        if let Err(err) = save_registry_file_atomic(&self.root, &next_file) {
            cleanup_failed_stage(
                &staged.placement_dir,
                &staged.gen_dir,
                staged.created_placement_dir,
            );
            return Err(err);
        }
        self.file = next_file;

        // Only AFTER registry.json has atomically flipped, reclaim prior generation.
        if let Some(old) = staged.existing
            && old.generation != staged.next_gen
        {
            let old_dir = generation_dir_path(&staged.placement_dir, old.generation);
            let _ = std::fs::remove_dir_all(old_dir);
        }

        Ok(HostedReplicaStatus::from_placement(&placement))
    }

    /// Remove a hosted replica placement from this data root.
    ///
    /// Commits the removal to `registry.json` atomically before deleting the
    /// placement's directory under `.replicas/`. Never touches `host.json` or
    /// any writable world directory.
    ///
    /// # Errors
    ///
    /// Fails with [`ReplicaError::NotFound`] if no placement with `name` exists,
    /// or on registry corruption / I/O error.
    pub fn remove(&mut self, name: &str) -> Result<RemovedReplica, ReplicaError> {
        validate_replica_name(name)?;
        self.file = load_registry_file(&self.root)?;
        let Some(existing) = self.file.placements.get(name).cloned() else {
            return Err(ReplicaError::NotFound {
                name: name.to_owned(),
            });
        };

        let rdir = replicas_dir(&self.root);
        let placement_dir = rdir.join(name);
        let has_placement_dir = std::fs::symlink_metadata(&placement_dir).is_ok();
        if has_placement_dir {
            reject_symlink(&placement_dir)?;
            let canon_base = std::fs::canonicalize(&rdir).map_err(|err| {
                ReplicaError::InvalidPath(format!("canonicalizing {}: {err}", rdir.display()))
            })?;
            let canon_placement = std::fs::canonicalize(&placement_dir).map_err(|err| {
                ReplicaError::InvalidPath(format!(
                    "canonicalizing {}: {err}",
                    placement_dir.display()
                ))
            })?;
            if !canon_placement.starts_with(&canon_base) {
                return Err(ReplicaError::InvalidPath(format!(
                    "placement path {} escapes {}",
                    canon_placement.display(),
                    canon_base.display()
                )));
            }
        }

        let mut next_file = self.file.clone();
        next_file.placements.remove(name);
        save_registry_file_atomic(&self.root, &next_file)?;
        self.file = next_file;

        if has_placement_dir {
            let _ = std::fs::remove_dir_all(&placement_dir);
            let _ = sync_dir(&rdir);
        }

        Ok(RemovedReplica {
            name: existing.name,
            world_id: existing.status.world_id,
            cursor: existing.status.cursor,
            removed: true,
        })
    }

    /// Structural refusal of in-place replica promotion (#20628 Q3).
    ///
    /// A replica is **never** promoted to writer — not in place, not by flag
    /// flip, and not by automatic failover. This method always returns
    /// `Err(ReplicaError::PromotionForbidden { .. })` and never mutates
    /// `.replicas/` or `host.json`.
    ///
    /// # Errors
    ///
    /// Always returns [`ReplicaError::PromotionForbidden`].
    pub fn promote(&self, name: &str) -> Result<(), ReplicaError> {
        let world_id = load_registry_file(&self.root)
            .ok()
            .and_then(|file| {
                lookup_placement(&file, name)
                    .ok()
                    .map(|p| p.status.world_id.clone())
            })
            .unwrap_or_else(|| name.to_owned());
        Err(ReplicaError::PromotionForbidden {
            name: name.to_owned(),
            world_id,
        })
    }

    /// Open a placed replica as a read-only [`WorldService`] carrying its exact
    /// verified [`crate::world::ReplicaStatus`] and [`ReplicaCursor`] on
    /// `service.world()`.
    ///
    /// Re-verifies symlink safety, canonical containment, and the BLAKE3 digest
    /// of on-disk `journal.jsonl` before opening so post-placement tampering is
    /// caught fail-closed.
    ///
    /// # Errors
    ///
    /// Fails if the placement does not exist, fails integrity/digest checks, or
    /// fails replica restore.
    pub async fn open_replica_service(
        &self,
        name: &str,
        limits: WorldLimits,
        runtime: RuntimeLimits,
    ) -> Result<(WorldService, OpenReport, ReplicaCursor), ReplicaError> {
        let (placement, gen_dir, pinned_source) = self.prepare_verified_open(name)?;
        let expected_status = placement.status.clone();
        let expected_cursor = placement.status.cursor;
        let world_id = placement.status.world_id.clone();

        let mut attach_error: Option<String> = None;
        let opened = crate::world_store::open_replica(
            &gen_dir,
            &world_id,
            pinned_source,
            limits,
            runtime,
            |handle| {
                let fallback = handle.clone();
                match handle.with_replica_status(expected_status) {
                    Ok(attached) => WorldService::new(attached, None),
                    Err(err) => {
                        attach_error = Some(format!("{err:#}"));
                        WorldService::new(fallback, None)
                    }
                }
            },
        )
        .await
        .map_err(|err| ReplicaError::CorruptReplica {
            name: placement.name.clone(),
            reason: format!("opening replica failed: {err:#}"),
        })?;

        let (service, report, cursor) = opened;
        if let Some(reason) = attach_error {
            let _ = service.world.shutdown().await;
            return Err(ReplicaError::CorruptReplica {
                name: placement.name,
                reason: format!("attaching replica status failed: {reason}"),
            });
        }
        if cursor != expected_cursor || service.world.replica_cursor() != Some(expected_cursor) {
            let _ = service.world.shutdown().await;
            return Err(ReplicaError::CorruptReplica {
                name: placement.name,
                reason: format!(
                    "opened cursor {cursor:?} disagrees with persisted cursor {expected_cursor:?}"
                ),
            });
        }
        Ok((service, report, cursor))
    }

    /// As [`Self::open_replica_service`], enforcing a policy-B admission lease
    /// gate (`F12.13` phase 5) identical to the p2p [`crate::world_store::open_replica_with_admission`]
    /// path (#1240).
    ///
    /// # Errors
    ///
    /// As [`Self::open_replica_service`], and when `lease` fails non-time
    /// verification (wrong source, wrong world, bad signature).
    pub async fn open_replica_service_with_admission(
        &self,
        name: &str,
        limits: WorldLimits,
        runtime: RuntimeLimits,
        lease: Option<SignedAdmissionLease>,
        now_unix_ms: u64,
    ) -> Result<
        (
            WorldService,
            OpenReport,
            ReplicaCursor,
            crate::world_store::ReplicaStatus,
        ),
        ReplicaError,
    > {
        let (placement, gen_dir, pinned_source) = self.prepare_verified_open(name)?;
        let expected_status = placement.status.clone();
        let expected_cursor = placement.status.cursor;
        let world_id = placement.status.world_id.clone();

        let mut attach_error: Option<String> = None;
        let opened = crate::world_store::open_replica_with_admission(
            &gen_dir,
            &world_id,
            pinned_source,
            limits,
            runtime,
            |handle| {
                let fallback = handle.clone();
                match handle.with_replica_status(expected_status) {
                    Ok(attached) => WorldService::new(attached, None),
                    Err(err) => {
                        attach_error = Some(format!("{err:#}"));
                        WorldService::new(fallback, None)
                    }
                }
            },
            lease,
            now_unix_ms,
        )
        .await
        .map_err(|err| ReplicaError::CorruptReplica {
            name: placement.name.clone(),
            reason: format!("opening gated replica failed: {err:#}"),
        })?;

        let (service, report, cursor, store_status) = opened;
        if let Some(reason) = attach_error {
            let _ = service.world.shutdown().await;
            return Err(ReplicaError::CorruptReplica {
                name: placement.name,
                reason: format!("attaching replica status failed: {reason}"),
            });
        }
        if cursor != expected_cursor || service.world.replica_cursor() != Some(expected_cursor) {
            let _ = service.world.shutdown().await;
            return Err(ReplicaError::CorruptReplica {
                name: placement.name,
                reason: format!(
                    "opened cursor {cursor:?} disagrees with persisted cursor {expected_cursor:?}"
                ),
            });
        }
        Ok((service, report, cursor, store_status))
    }

    /// Open a placed replica and return its read-only [`WorldHandle`] carrying
    /// exact [`ReplicaCursor`] and [`crate::world::ReplicaStatus`].
    ///
    /// # Errors
    ///
    /// As [`Self::open_replica_service`].
    pub async fn open_replica_handle(
        &self,
        name: &str,
        limits: WorldLimits,
        runtime: RuntimeLimits,
    ) -> Result<(WorldHandle, ReplicaCursor), ReplicaError> {
        let (service, _report, cursor) = self.open_replica_service(name, limits, runtime).await?;
        Ok((service.world, cursor))
    }

    /// Open a placed replica under a policy-B admission lease gate and return
    /// its read-only [`WorldHandle`].
    ///
    /// # Errors
    ///
    /// As [`Self::open_replica_service_with_admission`].
    pub async fn open_replica_handle_with_admission(
        &self,
        name: &str,
        limits: WorldLimits,
        runtime: RuntimeLimits,
        lease: Option<SignedAdmissionLease>,
        now_unix_ms: u64,
    ) -> Result<
        (
            WorldHandle,
            ReplicaCursor,
            crate::world_store::ReplicaStatus,
        ),
        ReplicaError,
    > {
        let (service, _report, cursor, store_status) = self
            .open_replica_service_with_admission(name, limits, runtime, lease, now_unix_ms)
            .await?;
        Ok((service.world, cursor, store_status))
    }

    fn prepare_verified_open(
        &self,
        name: &str,
    ) -> Result<(ReplicaPlacement, PathBuf, [u8; 32]), ReplicaError> {
        let placement = self.get(name)?;
        placement
            .status
            .validate()
            .map_err(|err| ReplicaError::CorruptRegistry(format!("{err:#}")))?;
        let pinned_source = placement.source_key_bytes()?;
        let gen_dir = verified_generation_dir(&self.root, &placement)?;

        let journal_path = gen_dir.join(JOURNAL_FILE);
        reject_symlink(&journal_path)?;
        let journal_bytes =
            std::fs::read(&journal_path).map_err(|err| ReplicaError::CorruptReplica {
                name: placement.name.clone(),
                reason: format!("reading {}: {err}", journal_path.display()),
            })?;
        let actual_digest = journal_digest_bytes(&journal_bytes);
        if actual_digest != placement.journal_digest() {
            return Err(ReplicaError::CorruptReplica {
                name: placement.name.clone(),
                reason: format!(
                    "on-disk journal digest {actual_digest} disagrees with persisted verified digest {}",
                    placement.journal_digest()
                ),
            });
        }
        let inspected = inspect_replica_cursor(&placement.status.world_id, &journal_bytes)
            .map_err(|err| ReplicaError::CorruptReplica {
                name: placement.name.clone(),
                reason: format!("inspecting on-disk journal failed: {err:#}"),
            })?;
        if inspected != placement.status.cursor {
            return Err(ReplicaError::CorruptReplica {
                name: placement.name.clone(),
                reason: format!(
                    "on-disk journal cursor {inspected:?} disagrees with persisted cursor {:?}",
                    placement.status.cursor
                ),
            });
        }
        let dir_sidecar = gen_dir.join(DIRECTORY_SIDECAR_FILE);
        reject_symlink(&dir_sidecar)?;
        Ok((placement, gen_dir, pinned_source))
    }
}

struct StagedGeneration<'a> {
    placement_name: String,
    world_id: String,
    pinned_hex: String,
    placement_dir: PathBuf,
    gen_dir: PathBuf,
    next_gen: u64,
    created_placement_dir: bool,
    existing: Option<ReplicaPlacement>,
    expected_entries: Option<u64>,
    expected_header_version: Option<u32>,
    expected_digest: Option<&'a str>,
}

/// Parse a 64-hex-digit pinned Ed25519 verifying key.
///
/// # Errors
///
/// Fails with [`ReplicaError::InvalidSourceKey`] when `source` is not 32 bytes
/// of hexadecimal.
pub fn parse_source_key_hex(source: &str) -> Result<[u8; 32], ReplicaError> {
    decode_hex(source)
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or_else(|| {
            ReplicaError::InvalidSourceKey(format!("source {source:?} is not 64 hex digits"))
        })
}

/// Validate a hosted replica placement name or world ID.
///
/// Enforces [`crate::host::validate_name`] plus rejects NUL bytes, leading
/// dots (`.`), and the reserved registry filename [`REPLICA_REGISTRY_FILE`] so
/// placement directories can never collide with internal staging or host
/// metadata files.
///
/// # Errors
///
/// Fails with [`ReplicaError::InvalidName`] when `name` is invalid.
pub fn validate_replica_name(name: &str) -> Result<(), ReplicaError> {
    if name.contains('\0') {
        return Err(ReplicaError::InvalidName(
            "replica name must not contain NUL bytes".to_owned(),
        ));
    }
    if name.starts_with('.') {
        return Err(ReplicaError::InvalidName(format!(
            "replica name {name:?} must not start with '.'"
        )));
    }
    if name == REPLICA_REGISTRY_FILE {
        return Err(ReplicaError::InvalidName(format!(
            "replica name {name:?} is reserved for the replica registry"
        )));
    }
    validate_name(name).map_err(|err| ReplicaError::InvalidName(format!("{err:#}")))
}

/// Read the authoritative writer's current [`WriterHead`] from `writer_root`
/// without opening or mutating the writer's journal (#20628 Q2).
///
/// Locates `<writer_root>/<world_id>/journal.jsonl`, or scans `HostFile`
/// records in `writer_root` for a world whose `Created` header carries
/// `world_id`. Tolerates a torn incomplete final line if the writer is live.
///
/// # Errors
///
/// Fails if no matching world journal exists in `writer_root` or if the
/// journal cannot be read/parsed.
pub fn read_writer_head(writer_root: &Path, world_id: &str) -> Result<WriterHead, ReplicaError> {
    validate_replica_name(world_id)?;
    let journal_path = locate_writer_journal(writer_root, world_id)?;
    if let Some(world_dir) = journal_path.parent() {
        reject_symlink(world_dir)?;
    }
    reject_symlink(&journal_path)?;
    let raw = std::fs::read(&journal_path).map_err(|err| {
        ReplicaError::Io(format!(
            "reading writer journal {}: {err}",
            journal_path.display()
        ))
    })?;
    let complete_len = raw
        .iter()
        .rposition(|&b| b == b'\n')
        .map_or(0, |idx| idx + 1);
    let complete = &raw[..complete_len];
    let cursor = inspect_replica_cursor(world_id, complete).map_err(|err| {
        ReplicaError::VerificationFailed(format!(
            "inspecting writer journal {}: {err:#}",
            journal_path.display()
        ))
    })?;
    let digest = journal_digest_bytes(complete);
    Ok(WriterHead::from_cursor(cursor).with_journal_digest(digest))
}

/// Guard called by [`crate::host`] and `host::live` whenever a writable world is
/// created, adopted, opened, imported, or migrated into `root`.
///
/// Fast-paths immediately when `<root>/.replicas` does not exist. When
/// `.replicas` exists, fails closed on corrupt registry state and refuses any
/// collision by `world_name` or `world_id` with an error containing
/// `"already in this data root"` (so [`crate::host_migration`] maps target
/// collisions directly to `MigrationError::Collision`).
pub(crate) fn check_no_replica_collision(
    root: &Path,
    world_name: &str,
    world_id: Option<&str>,
) -> anyhow::Result<()> {
    let dir = replicas_dir(root);
    if std::fs::symlink_metadata(&dir).is_err() {
        return Ok(());
    }
    let registry = load_registry_file(root).map_err(|err| anyhow::anyhow!("{err}"))?;
    for placement in registry.placements.values() {
        let name_hit = placement.name == world_name || placement.status.world_id == world_name;
        let id_hit =
            world_id.is_some_and(|wid| placement.name == wid || placement.status.world_id == wid);
        if name_hit || id_hit {
            anyhow::bail!(
                "hosted replica {:?} for world {:?} is already in this data root: remove the replica before hosting a writable world here",
                placement.name,
                placement.status.world_id
            );
        }
    }
    for candidate in [Some(world_name), world_id].into_iter().flatten() {
        if candidate == REPLICA_REGISTRY_FILE
            || candidate.starts_with('.')
            || validate_replica_name(candidate).is_err()
        {
            continue;
        }
        if matches!(
            std::fs::symlink_metadata(dir.join(candidate)),
            Ok(meta) if meta.is_dir() || meta.file_type().is_symlink()
        ) {
            anyhow::bail!(
                "hosted replica directory for {candidate:?} is already in this data root: remove it before hosting a writable world here"
            );
        }
    }
    Ok(())
}

/// As [`check_no_replica_collision`], also inspecting `<root>/<dir_name>/journal.jsonl`
/// (when present and non-empty) to catch aliased directories whose `Created.world_id`
/// differs from `dir_name`.
pub(crate) fn check_no_replica_collision_for_dir(
    root: &Path,
    dir_name: &str,
) -> anyhow::Result<()> {
    let dir = replicas_dir(root);
    if std::fs::symlink_metadata(&dir).is_err() {
        return Ok(());
    }
    let created_world_id = read_created_world_id(&root.join(dir_name).join(JOURNAL_FILE));
    check_no_replica_collision(root, dir_name, created_world_id.as_deref())
}

fn replicas_dir(root: &Path) -> PathBuf {
    root.join(REPLICA_DIR_NAME)
}

fn registry_path(root: &Path) -> PathBuf {
    replicas_dir(root).join(REPLICA_REGISTRY_FILE)
}

fn generation_dir_path(placement_dir: &Path, generation: u64) -> PathBuf {
    placement_dir.join(format!("gen-{generation:08}"))
}

fn canonical_or_plain(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

fn reject_symlink(path: &Path) -> Result<(), ReplicaError> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => Err(ReplicaError::InvalidPath(format!(
            "refusing symlink at {}",
            path.display()
        ))),
        Ok(_) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(ReplicaError::Io(format!(
            "inspecting {}: {err}",
            path.display()
        ))),
    }
}

fn load_registry_file(root: &Path) -> Result<ReplicaRegistryFile, ReplicaError> {
    let root_meta = std::fs::metadata(root)
        .map_err(|err| ReplicaError::InvalidPath(format!("data root {}: {err}", root.display())))?;
    if !root_meta.is_dir() {
        return Err(ReplicaError::InvalidPath(format!(
            "data root {} is not a directory",
            root.display()
        )));
    }

    let rdir = replicas_dir(root);
    match std::fs::symlink_metadata(&rdir) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(ReplicaRegistryFile::empty(root));
        }
        Err(err) => {
            return Err(ReplicaError::Io(format!(
                "inspecting {}: {err}",
                rdir.display()
            )));
        }
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(ReplicaError::InvalidPath(format!(
                    "refusing symlinked replica directory {}",
                    rdir.display()
                )));
            }
            if !meta.is_dir() {
                return Err(ReplicaError::InvalidPath(format!(
                    "{} exists and is not a directory",
                    rdir.display()
                )));
            }
        }
    }

    let rpath = registry_path(root);
    match std::fs::symlink_metadata(&rpath) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(ReplicaRegistryFile::empty(root));
        }
        Err(err) => {
            return Err(ReplicaError::Io(format!(
                "inspecting {}: {err}",
                rpath.display()
            )));
        }
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(ReplicaError::InvalidPath(format!(
                    "refusing symlinked replica registry {}",
                    rpath.display()
                )));
            }
            if !meta.is_file() {
                return Err(ReplicaError::CorruptRegistry(format!(
                    "{} is not a regular file",
                    rpath.display()
                )));
            }
        }
    }

    let bytes = std::fs::read(&rpath)
        .map_err(|err| ReplicaError::Io(format!("reading {}: {err}", rpath.display())))?;
    let parsed: ReplicaRegistryFile = serde_json::from_slice(&bytes).map_err(|err| {
        ReplicaError::CorruptRegistry(format!("parsing {}: {err}", rpath.display()))
    })?;
    validate_registry_file(root, &parsed)?;
    Ok(parsed)
}

fn validate_registry_file(root: &Path, file: &ReplicaRegistryFile) -> Result<(), ReplicaError> {
    if file.version != REPLICA_REGISTRY_VERSION {
        return Err(ReplicaError::CorruptRegistry(format!(
            "unsupported replica registry version {} (expected {REPLICA_REGISTRY_VERSION})",
            file.version
        )));
    }
    let expected_root = canonical_or_plain(root);
    let recorded_root = canonical_or_plain(&file.data_root);
    if recorded_root != expected_root {
        return Err(ReplicaError::CorruptRegistry(format!(
            "replica registry is bound to data root {}, not {}",
            recorded_root.display(),
            expected_root.display()
        )));
    }

    let mut seen_worlds = BTreeSet::new();
    for (key, placement) in &file.placements {
        if key != &placement.name {
            return Err(ReplicaError::CorruptRegistry(format!(
                "registry key {key:?} disagrees with placement name {:?}",
                placement.name
            )));
        }
        validate_replica_name(&placement.name)
            .map_err(|err| ReplicaError::CorruptRegistry(err.to_string()))?;
        validate_replica_name(&placement.status.world_id)
            .map_err(|err| ReplicaError::CorruptRegistry(err.to_string()))?;
        if placement.generation == 0 {
            return Err(ReplicaError::CorruptRegistry(format!(
                "placement {:?} has invalid generation 0",
                placement.name
            )));
        }
        placement
            .status
            .validate()
            .map_err(|err| ReplicaError::CorruptRegistry(format!("{err:#}")))?;
        if placement.status.promotion_policy != PromotionPolicy::NeverPromote {
            return Err(ReplicaError::CorruptRegistry(format!(
                "placement {:?} does not enforce never_promote",
                placement.name
            )));
        }
        if placement.status.source_key_hex.is_none() {
            return Err(ReplicaError::CorruptRegistry(format!(
                "placement {:?} is missing source_key_hex",
                placement.name
            )));
        }
        if placement.status.journal_digest.is_none() {
            return Err(ReplicaError::CorruptRegistry(format!(
                "placement {:?} is missing journal_digest",
                placement.name
            )));
        }
        if !seen_worlds.insert(placement.status.world_id.clone()) {
            return Err(ReplicaError::CorruptRegistry(format!(
                "duplicate world_id {:?} in replica registry",
                placement.status.world_id
            )));
        }
        let pdir = replicas_dir(root).join(&placement.name);
        reject_symlink(&pdir)?;
        let gdir = generation_dir_path(&pdir, placement.generation);
        reject_symlink(&gdir)?;
    }
    Ok(())
}

fn verified_generation_dir(
    root: &Path,
    placement: &ReplicaPlacement,
) -> Result<PathBuf, ReplicaError> {
    let rdir = replicas_dir(root);
    reject_symlink(&rdir)?;
    let pdir = rdir.join(&placement.name);
    reject_symlink(&pdir)?;
    let gdir = generation_dir_path(&pdir, placement.generation);
    reject_symlink(&gdir)?;

    let meta = std::fs::metadata(&gdir).map_err(|err| ReplicaError::CorruptReplica {
        name: placement.name.clone(),
        reason: format!(
            "active generation directory {} missing: {err}",
            gdir.display()
        ),
    })?;
    if !meta.is_dir() {
        return Err(ReplicaError::CorruptReplica {
            name: placement.name.clone(),
            reason: format!("{} is not a directory", gdir.display()),
        });
    }

    let canon_base = std::fs::canonicalize(&rdir).map_err(|err| {
        ReplicaError::InvalidPath(format!("canonicalizing {}: {err}", rdir.display()))
    })?;
    let canon_gen = std::fs::canonicalize(&gdir).map_err(|err| {
        ReplicaError::InvalidPath(format!("canonicalizing {}: {err}", gdir.display()))
    })?;
    if !canon_gen.starts_with(&canon_base) {
        return Err(ReplicaError::InvalidPath(format!(
            "replica generation {} escapes {}",
            canon_gen.display(),
            canon_base.display()
        )));
    }
    Ok(gdir)
}

fn lookup_placement<'a>(
    file: &'a ReplicaRegistryFile,
    name_or_world: &str,
) -> Result<&'a ReplicaPlacement, ReplicaError> {
    if let Some(found) = file.placements.get(name_or_world) {
        return Ok(found);
    }
    let mut matches = file
        .placements
        .values()
        .filter(|p| p.status.world_id == name_or_world);
    if let Some(found) = matches.next()
        && matches.next().is_none()
    {
        return Ok(found);
    }
    Err(ReplicaError::NotFound {
        name: name_or_world.to_owned(),
    })
}

fn check_placement_admission(
    file: &ReplicaRegistryFile,
    placement_name: &str,
    world_id: &str,
    pinned_hex: &str,
    refresh: bool,
) -> Result<Option<ReplicaPlacement>, ReplicaError> {
    for (existing_name, existing) in &file.placements {
        if existing_name != placement_name && existing.status.world_id == world_id {
            return Err(ReplicaError::WorldAlreadyReplicated {
                name: placement_name.to_owned(),
                existing_name: existing_name.clone(),
                world_id: world_id.to_owned(),
            });
        }
    }
    let Some(existing) = file.placements.get(placement_name) else {
        return Ok(None);
    };
    if !refresh {
        return Err(ReplicaError::AlreadyExists {
            name: placement_name.to_owned(),
            world_id: existing.status.world_id.clone(),
        });
    }
    if existing.status.world_id != world_id {
        return Err(ReplicaError::RefreshMismatch {
            name: placement_name.to_owned(),
            reason: format!(
                "existing placement tracks world {:?}, but refresh export is for world {world_id:?}",
                existing.status.world_id
            ),
        });
    }
    if existing.source_key_hex() != pinned_hex {
        return Err(ReplicaError::RefreshMismatch {
            name: placement_name.to_owned(),
            reason: format!(
                "existing placement is pinned to source {}, not {pinned_hex}",
                existing.source_key_hex()
            ),
        });
    }
    Ok(Some(existing.clone()))
}

fn check_no_writer_or_tombstone_or_migration_collision(
    root: &Path,
    host_file: Option<&HostFile>,
    placement_name: &str,
    world_id: &str,
) -> Result<(), ReplicaError> {
    let loaded;
    let file = if let Some(existing) = host_file {
        existing
    } else {
        loaded = HostFile::read_or_rebuild(root).map_err(|err| {
            ReplicaError::Io(format!("reading host file in {}: {err:#}", root.display()))
        })?;
        &loaded
    };

    for (writer_name, record) in &file.worlds {
        if writer_name == placement_name || writer_name == world_id {
            return Err(ReplicaError::WriterCollision {
                name: placement_name.to_owned(),
                world_id: world_id.to_owned(),
                reason: format!(
                    "host.json records writable world {writer_name:?} ({})",
                    record.state
                ),
            });
        }
        if let Some(created_id) = read_created_world_id(&root.join(writer_name).join(JOURNAL_FILE))
            && (created_id == world_id || created_id == placement_name)
        {
            return Err(ReplicaError::WriterCollision {
                name: placement_name.to_owned(),
                world_id: world_id.to_owned(),
                reason: format!(
                    "host.json world {writer_name:?} ({}) owns journal world_id {created_id:?}",
                    record.state
                ),
            });
        }
    }

    for candidate in [placement_name, world_id] {
        let dir = root.join(candidate);
        if std::fs::symlink_metadata(&dir).is_ok() {
            return Err(ReplicaError::WriterCollision {
                name: placement_name.to_owned(),
                world_id: world_id.to_owned(),
                reason: format!(
                    "on-disk path {} already exists in this data root",
                    dir.display()
                ),
            });
        }
    }

    // Also scan immediate unadopted world directories in `root` so an aliased
    // directory (`dir_name != world_id`) still blocks replica placement even
    // when `host.json` already exists and omits that directory.
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.flatten() {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if name.starts_with('.') || validate_name(&name).is_err() {
                continue;
            }
            let journal_path = entry.path().join(JOURNAL_FILE);
            if !journal_path.is_file() {
                continue;
            }
            if let Some(created_id) = read_created_world_id(&journal_path)
                && (created_id == world_id || created_id == placement_name)
            {
                return Err(ReplicaError::WriterCollision {
                    name: placement_name.to_owned(),
                    world_id: world_id.to_owned(),
                    reason: format!(
                        "unadopted on-disk world directory {name:?} owns journal world_id {created_id:?}"
                    ),
                });
            }
        }
    }

    // Refuse any world covered by a deletion tombstone (#18856).
    let tombstones = crate::host_drill::read_world_tombstones(root).map_err(|err| {
        ReplicaError::Io(format!(
            "reading deletion tombstones in {}: {err:#}",
            root.display()
        ))
    })?;
    if tombstones
        .iter()
        .any(|t| t.world == world_id || t.world == placement_name)
    {
        return Err(ReplicaError::Tombstoned {
            name: placement_name.to_owned(),
            world_id: world_id.to_owned(),
        });
    }

    // Refuse active migrations (source records and target inbound markers, #20627).
    for candidate in [world_id, placement_name] {
        if let Some(record) = crate::host_migration::read_migration_record(root, candidate)
            .map_err(|err| ReplicaError::Io(format!("reading migration record: {err}")))?
            && matches!(
                record.phase,
                MigrationPhase::Prepared | MigrationPhase::TargetCommitted
            )
        {
            return Err(ReplicaError::ActiveMigrationCollision {
                name: placement_name.to_owned(),
                world_id: world_id.to_owned(),
            });
        }
        if crate::host_migration::read_inbound_marker(root, candidate)
            .map_err(|err| ReplicaError::Io(format!("reading inbound marker: {err}")))?
            .is_some()
        {
            return Err(ReplicaError::ActiveMigrationCollision {
                name: placement_name.to_owned(),
                world_id: world_id.to_owned(),
            });
        }
        let importing = root.join(format!(".{candidate}.importing"));
        if std::fs::symlink_metadata(&importing).is_ok() {
            return Err(ReplicaError::ActiveMigrationCollision {
                name: placement_name.to_owned(),
                world_id: world_id.to_owned(),
            });
        }
    }

    Ok(())
}

fn prepare_staging_generation(
    root: &Path,
    placement_name: &str,
    existing: Option<&ReplicaPlacement>,
) -> Result<(PathBuf, PathBuf, u64, bool), ReplicaError> {
    let rdir = replicas_dir(root);
    reject_symlink(&rdir)?;
    std::fs::create_dir_all(&rdir)
        .map_err(|err| ReplicaError::Io(format!("creating {}: {err}", rdir.display())))?;
    reject_symlink(&rdir)?;

    let placement_dir = rdir.join(placement_name);
    reject_symlink(&placement_dir)?;
    let created_placement_dir = match std::fs::symlink_metadata(&placement_dir) {
        Ok(meta) => {
            if !meta.is_dir() {
                return Err(ReplicaError::InvalidPath(format!(
                    "{} exists and is not a directory",
                    placement_dir.display()
                )));
            }
            false
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir_all(&placement_dir).map_err(|create_err| {
                ReplicaError::Io(format!(
                    "creating {}: {create_err}",
                    placement_dir.display()
                ))
            })?;
            true
        }
        Err(err) => {
            return Err(ReplicaError::Io(format!(
                "inspecting {}: {err}",
                placement_dir.display()
            )));
        }
    };

    let canon_base = std::fs::canonicalize(&rdir).map_err(|err| {
        ReplicaError::InvalidPath(format!("canonicalizing {}: {err}", rdir.display()))
    })?;
    let canon_placement = std::fs::canonicalize(&placement_dir).map_err(|err| {
        ReplicaError::InvalidPath(format!("canonicalizing {}: {err}", placement_dir.display()))
    })?;
    if !canon_placement.starts_with(&canon_base) {
        return Err(ReplicaError::InvalidPath(format!(
            "placement path {} escapes {}",
            canon_placement.display(),
            canon_base.display()
        )));
    }

    let next_gen = match existing {
        None => 1,
        Some(e) => e.generation.checked_add(1).ok_or_else(|| {
            ReplicaError::CorruptRegistry(format!(
                "replica {placement_name:?} generation overflow at {}",
                e.generation
            ))
        })?,
    };
    let gen_dir = generation_dir_path(&placement_dir, next_gen);
    reject_symlink(&gen_dir)?;
    if std::fs::symlink_metadata(&gen_dir).is_ok() {
        std::fs::remove_dir_all(&gen_dir).map_err(|err| {
            ReplicaError::Io(format!("cleaning orphan {}: {err}", gen_dir.display()))
        })?;
    }
    let importing_sibling = placement_dir.join(format!(".gen-{next_gen:08}.importing"));
    if std::fs::symlink_metadata(&importing_sibling).is_ok() {
        let _ = std::fs::remove_dir_all(&importing_sibling);
    }

    Ok((placement_dir, gen_dir, next_gen, created_placement_dir))
}

fn verify_staged_generation(
    gen_dir: &Path,
    placement_name: &str,
    world_id: &str,
    expected_entries: Option<u64>,
    expected_header_version: Option<u32>,
    expected_digest: Option<&str>,
    existing: Option<&ReplicaPlacement>,
) -> Result<(ReplicaCursor, String), ReplicaError> {
    let journal_path = gen_dir.join(JOURNAL_FILE);
    reject_symlink(&journal_path)?;
    let journal_bytes = std::fs::read(&journal_path).map_err(|err| {
        ReplicaError::VerificationFailed(format!(
            "reading staged journal {}: {err}",
            journal_path.display()
        ))
    })?;
    let actual_digest = journal_digest_bytes(&journal_bytes);
    if let Some(expected) = expected_digest
        && actual_digest != expected
    {
        return Err(ReplicaError::VerificationFailed(format!(
            "staged journal digest {actual_digest} disagrees with verified manifest digest {expected}"
        )));
    }

    let entries = parse_replica_journal(&journal_bytes, world_id)
        .map_err(|err| ReplicaError::VerificationFailed(format!("{err:#}")))?;
    let subjects = replica_subjects(&entries);
    let directory =
        Directory::replay_read_only(&gen_dir.join(DIRECTORY_SIDECAR_FILE)).map_err(|err| {
            ReplicaError::VerificationFailed(format!(
                "replaying replica directory sidecar: {err:#}"
            ))
        })?;
    let restored = restore_replica_entries(
        world_id,
        WorldLimits::default(),
        entries,
        &directory,
        &subjects,
    )
    .map_err(|err| {
        ReplicaError::VerificationFailed(format!("restoring replica journal: {err:#}"))
    })?;
    let cursor = restored.cursor;

    if let Some(expected) = expected_entries
        && cursor.entries != expected
    {
        return Err(ReplicaError::VerificationFailed(format!(
            "restored cursor entries {} disagrees with expected {expected}",
            cursor.entries
        )));
    }
    if let Some(expected) = expected_header_version
        && cursor.header_version != expected
    {
        return Err(ReplicaError::VerificationFailed(format!(
            "restored header version {} disagrees with expected {expected}",
            cursor.header_version
        )));
    }

    if let Some(prev) = existing {
        if cursor.sequence < prev.status.cursor.sequence
            || cursor.entries < prev.status.cursor.entries
            || cursor.header_version < prev.status.cursor.header_version
        {
            return Err(ReplicaError::CursorRegression {
                name: placement_name.to_owned(),
                existing: prev.status.cursor,
                candidate: cursor,
            });
        }
        if cursor.entries == prev.status.cursor.entries
            && (cursor.sequence != prev.status.cursor.sequence
                || cursor.header_version != prev.status.cursor.header_version
                || actual_digest != prev.journal_digest())
        {
            return Err(ReplicaError::DivergedHistory {
                name: placement_name.to_owned(),
                cursor,
            });
        }
    }

    Ok((cursor, actual_digest))
}

fn cleanup_failed_stage(placement_dir: &Path, gen_dir: &Path, created_placement_dir: bool) {
    let _ = std::fs::remove_dir_all(gen_dir);
    if let Some(file_name) = gen_dir.file_name().and_then(|n| n.to_str()) {
        let importing = placement_dir.join(format!(".{file_name}.importing"));
        let _ = std::fs::remove_dir_all(importing);
    }
    if created_placement_dir {
        let _ = std::fs::remove_dir(placement_dir);
    }
}

fn save_registry_file_atomic(root: &Path, file: &ReplicaRegistryFile) -> Result<(), ReplicaError> {
    let rdir = replicas_dir(root);
    reject_symlink(&rdir)?;
    std::fs::create_dir_all(&rdir)
        .map_err(|err| ReplicaError::Io(format!("creating {}: {err}", rdir.display())))?;
    let rpath = registry_path(root);
    reject_symlink(&rpath)?;
    let tmp = rdir.join(format!(".{REPLICA_REGISTRY_FILE}.tmp"));
    reject_symlink(&tmp)?;

    let mut payload = serde_json::to_vec_pretty(file)
        .map_err(|err| ReplicaError::Io(format!("encoding replica registry: {err}")))?;
    payload.push(b'\n');

    {
        let mut handle = std::fs::File::create(&tmp)
            .map_err(|err| ReplicaError::Io(format!("creating {}: {err}", tmp.display())))?;
        handle.write_all(&payload).map_err(|err| {
            let _ = std::fs::remove_file(&tmp);
            ReplicaError::Io(format!("writing {}: {err}", tmp.display()))
        })?;
        handle.sync_all().map_err(|err| {
            let _ = std::fs::remove_file(&tmp);
            ReplicaError::Io(format!("syncing {}: {err}", tmp.display()))
        })?;
    }

    std::fs::rename(&tmp, &rpath).map_err(|err| {
        let _ = std::fs::remove_file(&tmp);
        ReplicaError::Io(format!(
            "renaming {} to {}: {err}",
            tmp.display(),
            rpath.display()
        ))
    })?;
    sync_dir(&rdir)?;
    Ok(())
}

#[cfg(unix)]
fn sync_dir(dir: &Path) -> Result<(), ReplicaError> {
    let handle = std::fs::File::open(dir)
        .map_err(|err| ReplicaError::Io(format!("opening {} for sync: {err}", dir.display())))?;
    handle
        .sync_all()
        .map_err(|err| ReplicaError::Io(format!("syncing directory {}: {err}", dir.display())))
}

#[cfg(not(unix))]
fn sync_dir(_dir: &Path) -> Result<(), ReplicaError> {
    Ok(())
}

fn replica_subjects(entries: &[JournalEntry]) -> BTreeSet<String> {
    entries
        .iter()
        .filter_map(|entry| match entry {
            JournalEntry::Issued {
                subject: Some(subject),
                ..
            } => Some(subject.clone()),
            _ => None,
        })
        .collect()
}

fn read_created_world_id(journal_path: &Path) -> Option<String> {
    let bytes = std::fs::read(journal_path).ok()?;
    let end = bytes.iter().position(|&b| b == b'\n')?;
    let entry: JournalEntry = serde_json::from_slice(&bytes[..end]).ok()?;
    match entry {
        JournalEntry::Created { world_id, .. } => Some(world_id),
        _ => None,
    }
}

fn locate_writer_journal(writer_root: &Path, world_id: &str) -> Result<PathBuf, ReplicaError> {
    let direct = writer_root.join(world_id).join(JOURNAL_FILE);
    if direct.is_file() {
        return Ok(direct);
    }
    let file = HostFile::read_or_rebuild(writer_root).map_err(|err| {
        ReplicaError::Io(format!(
            "reading writer root {}: {err:#}",
            writer_root.display()
        ))
    })?;
    for name in file.worlds.keys() {
        let candidate = writer_root.join(name).join(JOURNAL_FILE);
        if read_created_world_id(&candidate).as_deref() == Some(world_id) {
            return Ok(candidate);
        }
    }
    Err(ReplicaError::NotFound {
        name: format!("writer world {world_id:?} in {}", writer_root.display()),
    })
}
