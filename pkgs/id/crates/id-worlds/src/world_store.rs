//! Durable worlds: an append-only journal plus content-addressed modules.
//!
//! A world directory holds:
//!
//! ```text
//! <dir>/journal.jsonl            one JournalEntry per line, synced per the
//!                                journal's ack mode (fsynced per append
//!                                in the default mode)
//! <dir>/modules/<blake3>.wasm    every module the world has installed
//! <dir>/.world-tombstone.json  durable terminal fence; an open checks it
//!                                while holding the journal lock
//! ```
//!
//! A world is restored by rebuilding the core from the journal,
//! instantiating the last installed module with its recorded seed, and
//! replaying the inputs committed after that install. That is exact because
//! world programs are pure: the same module, seed and inputs always produce
//! the same state.
//!
//! Replaying from the beginning gets slower forever, so a program that can
//! serialize its own state (`plaza_snapshot` / `plaza_restore`) lets the world
//! trim its journal: the whole history is replaced, atomically, by a
//! checkpoint holding that state, and restore resumes from it. The host
//! verifies each snapshot round-trips on a probe instance before trimming.
//!
//! The journal records capability digests, never the bearer secrets.

use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection,
};
use id_core::signed_envelope::{Envelope, EnvelopeError};
use id_store::admission::{
    AdmissionPipeline, Annotation, FileOperationLedger, FileOutboxJournal, HookId,
    LifecycleRejection, OperationId, PipelineOutcome, QueuedOperation, Reauthorizer,
};

use crate::world::{
    JOURNAL_VERSION, JournalAckMode, JournalEntry, WorldCore, WorldEventKind, WorldHandle,
    WorldJournal, WorldLimits, WorldProgram, journal_version_required_by,
};
use crate::world_session::{WorldService, module_hash};

mod template;

pub use template::{TEMPLATE_GAPS_FILE, TemplateResume, TemplateWorld, template_source_from_dir};
#[cfg(feature = "sandbox-exec")]
pub use template::{
    create_world_from_template, discover_world_updates, resume_template_world,
    set_world_install_policy, update_world_program,
};

/// Production byte cap for one world's journal file: the F12.18
/// journal-size bound (#560, option B, decided 2026-11-16).
///
/// Checkpoint trimming (`WorldLimits::checkpoint_every`) keeps a healthy
/// journal far below this — a checkpoint replaces the whole history with
/// one snapshot entry — so the cap is a backstop, not a sizing tool: it
/// binds only when trimming cannot run (a program with no snapshot
/// support, a world that never checkpoints). When an append — or a
/// journal transaction, refused whole — would cross the cap it is
/// refused before anything is written; the remedy is the world's own
/// checkpoint/trim or transaction rewrite, which re-baselines the
/// tracked size through `compact`, and writes resume once the journal
/// is back under the cap.
pub const MAX_JOURNAL_BYTES: u64 = 64 * 1024 * 1024;

/// Durable tombstone sidecar in a world's directory. It remains beside the
/// journal so the name cannot silently recreate the deleted identity.
pub const WORLD_TOMBSTONE_FILE: &str = ".world-tombstone.json";

/// Durable deletion fact bound to the exact journal head at deletion.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldTombstoneRecord {
    /// World identity whose writes and reopen are fenced.
    pub world_id: String,
    /// UTC Unix seconds when deletion was recorded.
    pub deleted_at_secs: u64,
    /// Number of journal entries at the deletion fence.
    pub journal_entries: u64,
    /// Lowercase BLAKE3 digest of the exact journal bytes at the fence.
    pub journal_digest: String,
}

/// Read the durable deletion fact for `dir`, if one exists.
///
/// # Errors
///
/// The sidecar cannot be read or is malformed.
pub fn read_world_tombstone(dir: &Path) -> Result<Option<WorldTombstoneRecord>> {
    let path = dir.join(WORLD_TOMBSTONE_FILE);
    match std::fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .with_context(|| format!("reading world tombstone {}", path.display()))
            .map(Some),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => {
            Err(error).with_context(|| format!("reading world tombstone {}", path.display()))
        },
    }
}

/// Record an idempotent, durable deletion fence for `world_id`.
///
/// The journal's stable lock is held while the tombstone is written, so a
/// live writer or concurrent opener cannot pass the fence. For a partitioned
/// world, pass its trusted jurisdiction so the immutable partition binding is
/// checked under that same lock. Repeating deletion returns the existing
/// record only when it still binds the same journal head.
///
/// # Errors
///
/// The journal is live/corrupt, its identity differs, the existing tombstone
/// conflicts with the current head, or the durable sidecar write fails.
pub fn record_world_tombstone(
    dir: &Path,
    world_id: &str,
    jurisdiction: Option<&str>,
    deleted_at_secs: u64,
) -> Result<WorldTombstoneRecord> {
    let journal_path = dir.join("journal.jsonl");
    let metadata = std::fs::symlink_metadata(&journal_path)
        .with_context(|| format!("checking world journal for deletion of {world_id:?}"))?;
    ensure!(
        metadata.file_type().is_file(),
        "world journal for {world_id:?} is not a regular file"
    );
    let opened = match jurisdiction {
        Some(jurisdiction) => {
            FileJournal::open_in_partition(
                &journal_path,
                world_id,
                jurisdiction,
                JournalAckMode::Sync,
            )
        }
        None => FileJournal::open(&journal_path, world_id),
    };
    let (_journal, entries) =
        opened.with_context(|| format!("fencing world {world_id:?} for deletion"))?;
    let journal_bytes = std::fs::read(&journal_path)
        .with_context(|| format!("reading journal at deletion for {world_id:?}"))?;
    let record = WorldTombstoneRecord {
        world_id: world_id.to_owned(),
        deleted_at_secs,
        journal_entries: u64::try_from(entries.len()).unwrap_or(u64::MAX),
        journal_digest: blake3::hash(&journal_bytes).to_hex().to_string(),
    };
    if let Some(existing) = read_world_tombstone(dir)? {
        ensure!(
            existing.world_id == record.world_id
                && existing.journal_entries == record.journal_entries
                && existing.journal_digest == record.journal_digest,
            "world {world_id:?} already has a conflicting deletion tombstone"
        );
        return Ok(existing);
    }
    let path = dir.join(WORLD_TOMBSTONE_FILE);
    let tmp = dir.join(format!("{WORLD_TOMBSTONE_FILE}.tmp"));
    let bytes = serde_json::to_vec(&record)?;
    id_core::durable_write::write_durable(&path, &tmp, &bytes)
        .with_context(|| format!("durably recording deletion of world {world_id:?}"))?;
    Ok(record)
}

/// Appends per sync in [`JournalAckMode::Batched`]: the journal issues
/// one `sync_data` per this many appends (counted across `append` and
/// `append_batch` entries), so at most `JOURNAL_ACK_BATCH_SIZE - 1`
/// acknowledged appends are ever waiting on their batch's sync. The
/// bound is the mode's whole loss window — an OS crash can drop the
/// unsynced tail, never more than one partial batch — so it is a
/// durability choice, not a tuning knob: 64 inputs is ~3 s of one
/// world's F12.12 input rate (20 ev/s), small enough to lose, large
/// enough to cut syncs per input by ~64x where sync latency binds.
pub const JOURNAL_ACK_BATCH_SIZE: u64 = 64;

/// One materialization of a pinned journal snapshot source: reads the
/// pinned inode at an explicit position, so concurrent readers of cloned
/// sources never share a file offset (#24004).
struct PinnedSnapshotReader {
    file: Arc<File>,
    position: u64,
}

impl Read for PinnedSnapshotReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        #[cfg(unix)]
        let read = std::os::unix::fs::FileExt::read_at(&*self.file, buf, self.position)?;
        #[cfg(not(unix))]
        let read = {
            let mut file = self.file.try_clone()?;
            file.seek(SeekFrom::Start(self.position))?;
            file.read(buf)?
        };
        self.position += read as u64;
        Ok(read)
    }
}

/// Append-only JSON-lines journal, synced per its [`JournalAckMode`]
/// (fsynced per append in the default mode).
#[derive(Debug)]
pub struct FileJournal {
    file: File,
    path: PathBuf,
    /// Set when a compaction left durability uncertain; appends then fail so
    /// no acknowledged event can be lost.
    broken: bool,
    /// The version in the journal's `Created` header, kept in step with the
    /// bump-on-first-write contract (see `world::JOURNAL_VERSION`).
    version: u32,
    /// Bytes currently in the journal file, tracked across appends and
    /// compactions so the cap check never stats the file on the hot path.
    bytes: u64,
    /// The byte cap this journal enforces (see [`MAX_JOURNAL_BYTES`]).
    max_bytes: u64,
    /// When appends are acknowledged relative to the sync that makes
    /// them durable, chosen at open (see [`JournalAckMode`]). Never
    /// changes over the journal's life and never affects how existing
    /// bytes are read back.
    ack_mode: JournalAckMode,
    /// Appends written since the last completed sync. Always zero in
    /// [`JournalAckMode::Sync`]; in the relaxed modes it is exactly
    /// the set of acknowledged appends an OS crash could still lose,
    /// and it returns to zero at every sync point (a batch-boundary
    /// sync, [`WorldJournal::sync`], a transaction, a compaction).
    unsynced_appends: u64,
    /// Lock on a stable sibling file. The journal itself is replaced by
    /// compaction, so locking its inode would not protect the path lifetime.
    /// Keep this last so the journal file is closed before ownership is
    /// released.
    _lock: File,
}

/// Run `op` under the worker-parking guard the first #557 fix
/// established for journal I/O: on a multi-thread runtime the
/// blocking I/O runs under `block_in_place`, so the runtime hands
/// this worker's other tasks to a replacement thread while the caller
/// waits; everywhere else (plain threads, `spawn_blocking`,
/// current-thread test runtimes) it is direct. Without this, W
/// runtime workers cap the whole hub at W appends per sync latency —
/// the #557 many-worlds profile measured exactly that ceiling
/// (4 workers / 46 ms ≈ 87 appends/s against 2,000 offered).
fn in_durability_guard<T>(op: impl FnOnce() -> std::io::Result<T>) -> std::io::Result<T> {
    if tokio::runtime::Handle::try_current()
        .is_ok_and(|handle| handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread)
    {
        tokio::task::block_in_place(op)
    } else {
        op()
    }
}

/// Write `line` to the journal file and sync it durable — the whole
/// durable cost of one append (one `write_all` + one `sync_data`).
///
/// The write+sync runs inline in the caller, under the
/// [`in_durability_guard`] worker-parking guard.
///
/// The journal used to hand each append to a dedicated writer thread
/// over a channel and rendezvous on its reply. That hop bought
/// nothing: the journal's only producer is its owning actor, which
/// reaches it through `&mut` and cannot have a second append in flight
/// while one waits for durability, so the writer's queue was empty at
/// every dequeue by construction and each append paid a channel send,
/// a thread wake, and a rendezvous reply around the same sync. Writing
/// inline removes those hops (and one thread per world) with no
/// durability or ordering change: an append is still acknowledged
/// only after the sync that covers its bytes completes.
fn sync_journal_write(file: &mut File, line: &[u8]) -> std::io::Result<()> {
    in_durability_guard(|| file.write_all(line).and_then(|()| file.sync_data()))
}

/// Write `line` to the journal file WITHOUT syncing it — the relaxed
/// [`JournalAckMode`]s' half of an append. The bytes are in the OS
/// (and survive a process crash) but are not durable until a later
/// sync covers them.
fn write_journal_line(file: &mut File, line: &[u8]) -> std::io::Result<()> {
    in_durability_guard(|| file.write_all(line))
}

/// Sync the journal file, making every byte written so far durable —
/// the deferred half of a relaxed-mode append, run at the mode's sync
/// points.
fn sync_journal_file(file: &mut File) -> std::io::Result<()> {
    in_durability_guard(|| file.sync_data())
}

fn acquire_journal_lock(path: &Path) -> Result<File> {
    let mut lock_path = path.as_os_str().to_owned();
    lock_path.push(".lock");
    let lock_path = PathBuf::from(lock_path);

    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let lock = options
        .open(&lock_path)
        .with_context(|| format!("open world journal lock {}", lock_path.display()))?;
    match lock.try_lock() {
        Ok(()) => Ok(lock),
        Err(std::fs::TryLockError::WouldBlock) => {
            bail!(
                "world journal {} is already open by another handle (lock {})",
                path.display(),
                lock_path.display()
            )
        }
        Err(std::fs::TryLockError::Error(error)) => Err(error).with_context(|| {
            format!(
                "lock world journal {} via {}",
                path.display(),
                lock_path.display()
            )
        }),
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct JournalPartition {
    version: u32,
    world_id: String,
    jurisdiction: String,
}

#[derive(serde::Deserialize)]
struct JournalHeader {
    entry: String,
    version: u32,
}

/// Nearest ancestor of `parent` that already exists (#16131). Snapshotted
/// BEFORE `create_dir_all`, so the post-creation sync covers exactly the
/// directories this open created. `Ok(None)` means nothing up to the
/// filesystem root exists yet (the creation then fails loudly below).
fn nearest_existing_ancestor(parent: &Path) -> Result<Option<PathBuf>> {
    let mut probe = Some(parent);
    while let Some(dir) = probe {
        if dir.try_exists()? {
            return Ok(Some(dir.to_path_buf()));
        }
        probe = dir.parent().filter(|p| !p.as_os_str().is_empty());
    }
    Ok(None)
}

/// Sync the journal's parent directory and every ancestor directory created
/// by this open, innermost first (#16131). A newly created journal filename
/// is not durable until its directory entry is synced: file-content syncing
/// alone does not survive an OS/power crash on filesystems that require a
/// parent-directory fsync. Syncing stops before `existing_ancestor`, whose
/// own entry was already durable. Failures propagate: a directory-sync
/// failure must never report a successful creation.
fn sync_created_journal_dirs(parent: &Path, existing_ancestor: Option<&Path>) -> Result<()> {
    let mut dir = Some(parent);
    while let Some(current) = dir {
        if Some(current) == existing_ancestor {
            break;
        }
        File::open(current)
            .with_context(|| format!("open {} for sync", current.display()))?
            .sync_all()
            .with_context(|| format!("sync {}", current.display()))?;
        dir = current.parent().filter(|p| !p.as_os_str().is_empty());
    }
    Ok(())
}

// Caller holds the stable journal lock. Never infer a binding for a legacy
// journal; the sidecar is committed before the first journal bytes exist.
fn check_journal_partition(path: &Path, world_id: &str, jurisdiction: Option<&str>) -> Result<()> {
    let mut metadata_path = path.as_os_str().to_owned();
    metadata_path.push(".partition.json");
    let metadata_path = PathBuf::from(metadata_path);
    match std::fs::symlink_metadata(&metadata_path) {
        Ok(metadata) => {
            ensure!(
                metadata.file_type().is_file(),
                "world partition unavailable"
            );
            let stored: JournalPartition = serde_json::from_slice(&std::fs::read(&metadata_path)?)
                .map_err(|_| anyhow::anyhow!("world partition unavailable"))?;
            ensure!(
                stored.version == 1
                    && stored.world_id == world_id
                    && jurisdiction == Some(stored.jurisdiction.as_str()),
                "world partition unavailable"
            );
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if let Some(jurisdiction) = jurisdiction {
                ensure!(!path.try_exists()?, "world partition unavailable");
                let record = JournalPartition {
                    version: 1,
                    world_id: world_id.to_owned(),
                    jurisdiction: jurisdiction.to_owned(),
                };
                let parent = metadata_path
                    .parent()
                    .filter(|parent| !parent.as_os_str().is_empty())
                    .unwrap_or_else(|| Path::new("."));
                let mut file = tempfile::NamedTempFile::new_in(parent)?;
                file.write_all(&serde_json::to_vec(&record)?)?;
                file.as_file().sync_all()?;
                file.persist_noclobber(&metadata_path)?;
                #[cfg(unix)]
                File::open(parent)?.sync_all()?;
            }
        }
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

/// Whether the durable world at `dir` is bound to `jurisdiction`
/// (#3898). This is a read-only peek for discovery (existence checks
/// and listings), so a partition-scoped server can treat a world bound
/// elsewhere, an unassigned legacy world, a malformed binding and a
/// missing world exactly alike: as not there. It takes no lock and
/// grants nothing; [`FileJournal::open_in_partition`] still re-checks
/// the binding under the journal lock before any byte is read.
#[must_use]
pub fn world_bound_to_partition(dir: &Path, world_id: &str, jurisdiction: &str) -> bool {
    let journal = dir.join("journal.jsonl");
    let sidecar = dir.join("journal.jsonl.partition.json");
    let is_plain_file = |path: &Path| {
        std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_file())
    };
    if !is_plain_file(&journal) || !is_plain_file(&sidecar) {
        return false;
    }
    std::fs::read(&sidecar)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<JournalPartition>(&bytes).ok())
        .is_some_and(|stored| {
            stored.version == 1
                && stored.world_id == world_id
                && stored.jurisdiction == jurisdiction
        })
}

impl FileJournal {
    /// Open (or create) a journal and return its entries.
    ///
    /// A torn final line, left by a crash mid-append, is truncated away: that
    /// entry was never acknowledged. Corruption anywhere else is an error, so
    /// history is never silently dropped.
    ///
    /// # Errors
    ///
    /// I/O failures, or a malformed entry before the last line.
    pub fn open(path: &Path, world_id: &str) -> Result<(Self, Vec<JournalEntry>)> {
        Self::open_impl(
            path,
            world_id,
            MAX_JOURNAL_BYTES,
            JournalAckMode::Sync,
            None,
            crate::world::MAX_JOURNAL_VERSION,
        )
    }

    /// Open (or create) a journal enforcing an explicit byte cap.
    /// Production callers use [`FileJournal::open`] and the production
    /// cap ([`MAX_JOURNAL_BYTES`]); the explicit form exists for tests
    /// and operator tooling. A journal already over the cap still opens
    /// — its history is readable and a checkpoint can trim it — but
    /// writes that would grow it refuse until it is back under the cap.
    pub fn open_with_max_bytes(
        path: &Path,
        world_id: &str,
        max_bytes: u64,
    ) -> Result<(Self, Vec<JournalEntry>)> {
        Self::open_impl(
            path,
            world_id,
            max_bytes,
            JournalAckMode::Sync,
            None,
            crate::world::MAX_JOURNAL_VERSION,
        )
    }

    /// Open (or create) a journal running the given acknowledgement
    /// mode (see [`JournalAckMode`]) under the production byte cap.
    /// The mode governs only what future appends promise; the entries
    /// already in the journal are read back exactly as any other mode
    /// would read them.
    pub fn open_with_ack_mode(
        path: &Path,
        world_id: &str,
        ack_mode: JournalAckMode,
    ) -> Result<(Self, Vec<JournalEntry>)> {
        Self::open_impl(
            path,
            world_id,
            MAX_JOURNAL_BYTES,
            ack_mode,
            None,
            crate::world::MAX_JOURNAL_VERSION,
        )
    }

    /// Open a journal with an immutable, explicitly supplied jurisdiction.
    /// The caller must resolve this value from trusted account/partition
    /// configuration, not a client-supplied header. This is a storage fence,
    /// not account admission or proof that a partition is provisioned.
    ///
    /// # Errors
    ///
    /// Refuses invalid labels, unassigned existing journals, different stored
    /// world/partition bindings, malformed metadata, or I/O failures. Refusal
    /// happens before journal reads, tail repair or append access.
    pub fn open_in_partition(
        path: &Path,
        world_id: &str,
        jurisdiction: &str,
        ack_mode: JournalAckMode,
    ) -> Result<(Self, Vec<JournalEntry>)> {
        // Same label syntax as hosted_migration; provisioning is caller-owned.
        ensure!(
            !jurisdiction.is_empty()
                && jurisdiction.len() <= 63
                && jurisdiction
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
            "world partition unavailable"
        );
        Self::open_impl(
            path,
            world_id,
            MAX_JOURNAL_BYTES,
            ack_mode,
            Some(jurisdiction),
            crate::world::MAX_JOURNAL_VERSION,
        )
    }

    fn open_impl(
        path: &Path,
        world_id: &str,
        max_bytes: u64,
        ack_mode: JournalAckMode,
        jurisdiction: Option<&str>,
        max_supported_version: u32,
    ) -> Result<(Self, Vec<JournalEntry>)> {
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty());
        // Snapshot the nearest already-durable ancestor BEFORE creating
        // anything (#16131): the post-creation sync below must cover exactly
        // the directories this open creates, innermost first.
        let existing_ancestor = parent.map(nearest_existing_ancestor).transpose()?.flatten();
        if let Some(parent) = parent {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("create {}", parent.display()))?;
        }
        let lock = acquire_journal_lock(path)?;
        // All opens reject aliases: an unscoped symlink would otherwise look
        // beside the alias rather than beside the assigned target journal.
        ensure!(
            !std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()),
            "world partition unavailable"
        );
        #[cfg(unix)]
        if let Ok(metadata) = std::fs::metadata(path) {
            use std::os::unix::fs::MetadataExt;
            ensure!(metadata.nlink() == 1, "world partition unavailable");
        }
        check_journal_partition(path, world_id, jurisdiction)?;
        let mut options = OpenOptions::new();
        options.read(true).append(true).create(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        // Under the journal lock, so no racing creator can slip a journal
        // in between this probe and the create below; a stale `true` only
        // costs a redundant sync, never a missed one.
        let journal_existed = path
            .try_exists()
            .with_context(|| format!("stat world journal {}", path.display()))?;
        let mut file = options
            .open(path)
            .with_context(|| format!("open world journal {}", path.display()))?;

        Self::check_header_version(&mut file, max_supported_version)?;
        let (mut entries, good_len, torn) = {
            let mut reader = BufReader::new(&file);
            Self::scan_entries(&mut reader, path)?
        };
        if torn {
            tracing::warn!(
                "world journal {}: dropping torn final entry at byte {good_len}",
                path.display()
            );
            file.set_len(good_len)?;
            file.sync_data()?;
        }
        file.seek(SeekFrom::End(0))?;

        let version = match entries.first() {
            Some(JournalEntry::Created { version, .. }) => *version,
            _ => JOURNAL_VERSION,
        };
        let mut journal = Self {
            file,
            path: path.to_owned(),
            broken: false,
            version,
            bytes: good_len,
            max_bytes,
            ack_mode,
            unsynced_appends: 0,
            _lock: lock,
        };
        if entries.is_empty() {
            let header = JournalEntry::Created {
                world_id: world_id.to_owned(),
                version: JOURNAL_VERSION,
            };
            journal.append(&header)?;
            entries.push(header);
        }
        // A newly created journal filename is durable only once its
        // directory entry is synced (#16131): without this, an OS/power
        // crash could lose the entry and a reopen would create a fresh
        // header, losing acknowledged history. This runs before any
        // successful return, and only on the creation path — steady-state
        // opens and appends pay no extra directory fsync.
        if !journal_existed {
            if let Some(parent) = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
            {
                sync_created_journal_dirs(parent, existing_ancestor.as_deref())?;
            }
        }
        // Journals written before the issue-#227 contract can already hold
        // an entry a version-1 binary cannot read under a version-1 header.
        // Bump such a journal on open, so a later rollback to a version-1
        // binary refuses it at the header check instead of mid-read.
        let required = entries
            .iter()
            .map(journal_version_required_by)
            .max()
            .unwrap_or(JOURNAL_VERSION);
        if required > journal.version {
            journal.bump_header(&mut entries, required)?;
        }
        Ok((journal, entries))
    }

    /// Atomically rewrite the journal in place with its header version set
    /// to `new_version` (sibling temp file, fsync, rename — the `compact`
    /// machinery), and update `entries` to match. A failure leaves the old
    /// journal untouched.
    fn bump_header(&mut self, entries: &mut [JournalEntry], new_version: u32) -> Result<()> {
        ensure!(
            matches!(entries.first(), Some(JournalEntry::Created { .. })),
            "world journal {} has no header to bump",
            self.path.display()
        );
        if let Some(JournalEntry::Created { version, .. }) = entries.first_mut() {
            *version = new_version;
        }
        self.compact(entries)?;
        self.version = new_version;
        Ok(())
    }
    /// Check the first non-empty `Created` header before decoding any journal
    /// entry. Empty lines are tolerated by the scanner, so older binaries must
    /// skip them here too or a leading blank could bypass the version boundary.
    fn check_header_version(file: &mut File, max_supported_version: u32) -> Result<()> {
        file.seek(SeekFrom::Start(0))?;
        let header = {
            let mut reader = BufReader::new(&*file);
            let mut line = Vec::new();
            loop {
                line.clear();
                if reader.read_until(b'\n', &mut line)? == 0 {
                    break None;
                }
                if line == b"\n" {
                    continue;
                }
                break serde_json::from_slice::<JournalHeader>(&line)
                    .ok()
                    .filter(|header| header.entry == "created");
            }
        };
        file.seek(SeekFrom::Start(0))?;
        if let Some(header) = header {
            ensure!(
                (JOURNAL_VERSION..=max_supported_version).contains(&header.version),
                "unsupported world journal version {}",
                header.version
            );
        }
        Ok(())
    }

    /// Scan journal entries from `reader` (the recovery half of
    /// [`FileJournal::open`], split out so tests can drive it with
    /// bounded readers). Returns the entries, the byte length of the
    /// good prefix, and whether an unterminated torn tail was found.
    ///
    /// A malformed newline-terminated line is corruption and is
    /// reported WITHOUT reading the rest of the journal (#8728): the
    /// old code drained the remainder into memory first, so an early
    /// bad line in a large journal cost a whole-file allocation (or
    /// an unrelated I/O error) before the corruption was reported.
    /// An unterminated line is torn only when nothing follows it;
    /// that is probed with a single byte, never a drain.
    fn scan_entries<R: BufRead>(
        reader: &mut R,
        path: &Path,
    ) -> Result<(Vec<JournalEntry>, u64, bool)> {
        let mut entries = Vec::new();
        let mut good_len: u64 = 0;
        let mut torn = false;
        let mut line = Vec::new();
        loop {
            line.clear();
            let read = reader.read_until(b'\n', &mut line)?;
            if read == 0 {
                break;
            }
            let complete = line.last() == Some(&b'\n');
            if line == b"\n" {
                // Empty lines carry no entry. Preserve their bytes so a
                // later torn-tail repair cannot truncate past them.
                good_len += read as u64;
                continue;
            }
            match serde_json::from_slice::<JournalEntry>(&line) {
                Ok(entry) if complete => {
                    entries.push(entry);
                    good_len += read as u64;
                }
                parsed => {
                    // An unterminated last line is a torn append: the crash
                    // came before the entry was acknowledged. A newline-
                    // terminated line that does not parse was fully written,
                    // so it is corruption or an entry from a newer binary,
                    // and it must never be dropped silently, even as the
                    // last line.
                    let corruption = || {
                        anyhow::anyhow!(
                            "world journal {} is corrupt at byte {good_len}: {}",
                            path.display(),
                            parsed
                                .err()
                                .map_or_else(|| "unterminated entry".to_owned(), |e| e.to_string())
                        )
                    };
                    if complete {
                        return Err(corruption());
                    }
                    let mut probe = [0u8; 1];
                    if reader.read(&mut probe)? > 0 {
                        return Err(corruption());
                    }
                    torn = true;
                    break;
                }
            }
        }
        Ok((entries, good_len, torn))
    }

    /// Encoded size of `entries` as the journal holds them: one JSON
    /// object per line, each newline-terminated — exactly what
    /// `compact` writes. Lets a transaction be measured against the
    /// byte cap BEFORE its rewrite, so a refusal writes nothing
    /// (#10730).
    fn encoded_journal_len(entries: &[JournalEntry]) -> Result<u64> {
        let mut total: u64 = 0;
        for entry in entries {
            let len = serde_json::to_vec(entry)
                .context("encode journal entry")?
                .len() as u64;
            total += len + 1;
        }
        Ok(total)
    }

    /// The acknowledgement mode this journal was opened with (see
    /// [`JournalAckMode`]).
    #[must_use]
    pub fn ack_mode(&self) -> JournalAckMode {
        self.ack_mode
    }

    /// Appends acknowledged since the last completed sync — exactly
    /// the acknowledged history an OS crash could still lose. Always
    /// zero in [`JournalAckMode::Sync`].
    #[must_use]
    pub fn unsynced_appends(&self) -> u64 {
        self.unsynced_appends
    }

    /// Write one already-encoded append payload (`appends` counts the
    /// entries in it: 1 for `append`, the batch length for
    /// `append_batch`) and treat it per this journal's ack mode: sync
    /// it durable before returning ([`JournalAckMode::Sync`]), or
    /// write it and count it toward the next sync point (the relaxed
    /// modes), flushing when a `Batched` batch fills.
    fn append_write(&mut self, payload: &[u8], appends: u64) -> std::io::Result<()> {
        match self.ack_mode {
            JournalAckMode::Sync => sync_journal_write(&mut self.file, payload),
            JournalAckMode::Batched | JournalAckMode::Async => {
                write_journal_line(&mut self.file, payload)?;
                self.unsynced_appends += appends;
                if self.ack_mode == JournalAckMode::Batched
                    && self.unsynced_appends >= JOURNAL_ACK_BATCH_SIZE
                {
                    self.sync_durable()?;
                }
                Ok(())
            }
        }
    }

    /// Sync the journal file if any acknowledged append is still
    /// uncovered; on success every append so far is durable and
    /// [`Self::unsynced_appends`] is zero. A failed sync leaves the
    /// count standing — the appends are still uncovered — and reports
    /// the error, so the caller fails the current append rather than
    /// acknowledging past a sync point that did not happen.
    fn sync_durable(&mut self) -> std::io::Result<()> {
        if self.unsynced_appends == 0 {
            return Ok(());
        }
        sync_journal_file(&mut self.file)?;
        self.unsynced_appends = 0;
        Ok(())
    }
}

impl WorldJournal for FileJournal {
    fn host_private_state_dir(&self) -> Option<&Path> {
        self.path.parent()
    }

    #[cfg(feature = "sandbox-exec")]
    fn function_tick_position(&mut self) -> Result<FunctionTickJournalPosition> {
        // A reopened relaxed journal can contain unsynced bytes from the
        // previous process even though this instance's counter starts at zero.
        sync_journal_file(&mut self.file)?;
        self.unsynced_appends = 0;
        FunctionTickJournalPosition::capture(&self.path)
    }

    fn ack_mode(&self) -> JournalAckMode {
        self.ack_mode
    }

    fn sync(&mut self) -> Result<()> {
        self.sync_durable().context("sync world journal")
    }

    fn append(&mut self, entry: &JournalEntry) -> Result<()> {
        ensure!(
            !self.broken,
            "world journal is unusable after a failed compaction"
        );
        // Bump-on-first-write (issue #227): before appending the first
        // entry a version-1 binary cannot read, atomically rewrite the
        // journal under the header version that entry requires, so the
        // old binary refuses the journal at its header check and never
        // reaches the entry mid-read.
        let required = journal_version_required_by(entry);
        if required > self.version {
            let mut entries = read_journal_entries(&self.path)?;
            self.bump_header(&mut entries, required)?;
        }
        let mut line = serde_json::to_vec(entry).context("encode journal entry")?;
        line.push(b'\n');
        // F12.18 journal-size bound (#560, option B): refuse the append
        // BEFORE writing when it would cross the byte cap, so the file
        // never exceeds the cap and no partial line lands.
        let new_bytes = self.bytes + line.len() as u64;
        ensure!(
            new_bytes <= self.max_bytes,
            "world journal {} would exceed its byte cap ({new_bytes} > {} bytes); append refused",
            self.path.display(),
            self.max_bytes
        );
        self.append_write(&line, 1)
            .context("write world journal append")?;
        self.bytes = new_bytes;
        Ok(())
    }

    fn append_batch(&mut self, entries: &[JournalEntry]) -> Result<()> {
        ensure!(
            !self.broken,
            "world journal is unusable after a failed compaction"
        );
        if entries.is_empty() {
            return Ok(());
        }
        // One sync covers the whole batch (#8239) - unless an entry needs
        // a header version bump, whose rewrite-then-append dance is the
        // per-entry path's job; fall back to it for the whole batch so
        // ordering and bump semantics stay exactly the single-append ones.
        if entries
            .iter()
            .any(|entry| journal_version_required_by(entry) > self.version)
        {
            for entry in entries {
                self.append(entry)?;
            }
            return Ok(());
        }
        let mut batch = Vec::new();
        for entry in entries {
            batch.extend_from_slice(&serde_json::to_vec(entry).context("encode journal entry")?);
            batch.push(b'\n');
        }
        // The byte cap is checked on the batch total BEFORE writing, so a
        // refusal writes nothing - never a prefix of the batch.
        let new_bytes = self.bytes + batch.len() as u64;
        ensure!(
            new_bytes <= self.max_bytes,
            "world journal {} would exceed its byte cap ({new_bytes} > {} bytes); append refused",
            self.path.display(),
            self.max_bytes
        );
        // The concatenated batch is ONE journal write: in Sync mode a
        // single sync_data makes it durable as a whole; the relaxed
        // modes count its entries toward their next sync point.
        self.append_write(&batch, entries.len() as u64)
            .context("write world journal batch")?;
        self.bytes = new_bytes;
        Ok(())
    }

    fn replication_snapshot(&mut self) -> Result<crate::world::JournalSnapshot> {
        let bytes = std::fs::read(&self.path)
            .with_context(|| format!("read world journal snapshot {}", self.path.display()))?;
        ensure!(
            bytes.is_empty() || bytes.ends_with(b"\n"),
            "world journal {} has an unterminated final entry",
            self.path.display()
        );
        Ok(crate::world::JournalSnapshot {
            header_version: self.version,
            bytes,
        })
    }

    fn replication_snapshot_source(&mut self) -> Result<crate::world::JournalSnapshotSource> {
        // Open a separate descriptor while the actor still owns the journal.
        // It pins the current inode across compaction, and the captured length
        // excludes appends that happen after the actor returns to its loop.
        // The source is re-openable: every materialization reads the pinned
        // inode from its own position, so a reset source cloned to several
        // subscribers is read independently by each of them (#24004).
        let file = File::open(&self.path)
            .with_context(|| format!("open world journal snapshot {}", self.path.display()))?;
        let byte_len = file
            .metadata()
            .with_context(|| format!("stat world journal snapshot {}", self.path.display()))?
            .len();
        let file = Arc::new(file);
        Ok(crate::world::JournalSnapshotSource::from_opener(
            self.version,
            byte_len,
            move || {
                Ok(Box::new(PinnedSnapshotReader {
                    file: Arc::clone(&file),
                    position: 0,
                }) as Box<dyn Read + Send>)
            },
        ))
    }

    fn replication_header_version(&self) -> Option<u32> {
        Some(self.version)
    }

    fn append_transaction(&mut self, transaction: &[JournalEntry]) -> Result<()> {
        ensure!(
            !self.broken,
            "world journal is unusable after a failed compaction"
        );
        ensure!(!transaction.is_empty(), "empty world journal transaction");
        let mut entries = read_journal_entries(&self.path)?;
        ensure!(
            matches!(entries.first(), Some(JournalEntry::Created { .. })),
            "world journal {} has no header for transaction",
            self.path.display()
        );
        let required = transaction
            .iter()
            .map(journal_version_required_by)
            .max()
            .unwrap_or(self.version)
            .max(self.version);
        if let Some(JournalEntry::Created { version, .. }) = entries.first_mut() {
            *version = required;
        }
        entries.extend(transaction.iter().cloned());
        // F12.18 journal-size bound (#560, option B), transaction path
        // (#10730): the rewrite installs `entries`, so the size that must
        // fit is the encoded size of that whole journal — measured BEFORE
        // the rewrite, so a refusal writes nothing and never a prefix of
        // the transaction. Only GROWTH past the cap refuses: a journal may
        // already be over its cap (an older journal, a legacy oversized
        // entry), and the shrink paths — a checkpoint trim and the
        // bump-on-first-write header rewrite — must keep working.
        let new_bytes = Self::encoded_journal_len(&entries)?;
        ensure!(
            new_bytes <= self.max_bytes || new_bytes <= self.bytes,
            "world journal {} would exceed its byte cap ({new_bytes} > {} bytes); transaction refused",
            self.path.display(),
            self.max_bytes
        );
        // `compact` builds and syncs a complete sibling journal before a
        // single rename, so a failed transaction leaves the previous journal
        // intact and a crash sees either all entries or none of them.
        self.compact(&entries)
    }

    fn compact(&mut self, entries: &[JournalEntry]) -> Result<()> {
        self.compact_with_directory_sync(entries, |parent| {
            File::open(parent).and_then(|dir| dir.sync_all())
        })
    }

    fn compact_with_directory_sync(
        &mut self,
        entries: &[JournalEntry],
        sync_directory: impl FnOnce(&Path) -> std::io::Result<()>,
    ) -> Result<()> {
        ensure!(
            !self.broken,
            "world journal is unusable after a failed compaction"
        );
        // One lifetime-held lock per journal path makes concurrent compaction
        // of the same journal unreachable; the sibling temp can therefore be
        // shared safely between sequential compactions.
        let tmp = self.path.with_extension("jsonl.tmp");
        // Build the replacement beside the journal; the live file is untouched
        // until the rename, so any failure before it leaves the old journal.
        let built = (|| -> Result<(File, u64)> {
            let mut options = OpenOptions::new();
            options.read(true).append(true).create(true).truncate(false);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            let mut file = options
                .open(&tmp)
                .with_context(|| format!("create {}", tmp.display()))?;
            file.set_len(0)?;
            // Stream the replacement into a fixed-size writer. Flush before
            // file sync so the rename can never expose unflushed JSON lines.
            {
                let mut writer = std::io::BufWriter::with_capacity(64 * 1024, &mut file);
                for entry in entries {
                    serde_json::to_writer(&mut writer, entry).context("encode journal entry")?;
                    writer.write_all(b"\n").context("write journal newline")?;
                }
                writer.flush().context("flush compacted journal")?;
            }
            let compacted_bytes = file.metadata().context("stat compacted journal")?.len();
            file.sync_all().context("sync compacted journal")?;
            Ok((file, compacted_bytes))
        })();
        let (file, compacted_bytes) = match built {
            Ok(pair) => pair,
            Err(error) => {
                let _ = std::fs::remove_file(&tmp);
                return Err(error);
            }
        };
        if let Err(error) = std::fs::rename(&tmp, &self.path) {
            let _ = std::fs::remove_file(&tmp);
            return Err(anyhow::Error::from(error).context("replace world journal"));
        }
        // The new file is now the journal, and the open handle follows its
        // inode. If the directory entry cannot be made durable, a crash could
        // resurrect the old journal and lose later appends: refuse them.
        self.file = file;
        let synced = self
            .path
            .parent()
            .map_or(Ok(()), sync_directory);
        if let Err(error) = synced {
            self.broken = true;
            return Err(anyhow::Error::from(error).context("sync world directory"));
        }
        if let Some(JournalEntry::Created { version, .. }) = entries.first() {
            self.version = *version;
        }
        // The rewrite IS the journal now: re-baseline the tracked size
        // (this is how a checkpoint trim brings an over-cap journal back
        // under its cap, and how transactions account for their bytes).
        self.bytes = compacted_bytes;
        // The replacement was built, synced and renamed before this
        // point, so every entry it holds is durable: a compaction is a
        // sync point in every ack mode.
        self.unsynced_appends = 0;
        Ok(())
    }
}

/// Content-addressed module files for one world.
#[derive(Clone, Debug)]
pub struct ModuleDir {
    dir: PathBuf,
}

impl ModuleDir {
    /// Use `dir` (created on first save).
    #[must_use]
    pub const fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn path(&self, hash: &str) -> Result<PathBuf> {
        ensure!(
            hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid module hash"
        );
        Ok(self.dir.join(format!("{hash}.wasm")))
    }

    /// Durably store `wasm` and return its hash. Writes to a temporary file
    /// and renames, so a crash never leaves a partial module under its hash.
    /// The directory entry is synced before returning: a crash after `Ok`
    /// never leaves *no* module under a hash the journal references.
    ///
    /// # Errors
    ///
    /// I/O failures, including a directory-sync failure.
    pub fn save(&self, wasm: &[u8]) -> Result<String> {
        let hash = module_hash(wasm);
        let path = self.path(&hash)?;
        if path.exists() {
            return Ok(hash);
        }
        std::fs::create_dir_all(&self.dir)
            .with_context(|| format!("create {}", self.dir.display()))?;
        let tmp = self.dir.join(format!(".{hash}.tmp"));
        {
            let mut file = File::create(&tmp)?;
            file.write_all(wasm)?;
            file.sync_all()?;
        }
        std::fs::rename(&tmp, &path)?;
        // The rename is not durable until the directory entry is synced: a
        // crash in between would leave the journal referencing a hash with
        // no module behind it. Sibling paths (journal compaction, partition
        // metadata) treat this as fatal; do the same here instead of
        // recording an install that may not survive a crash.
        File::open(&self.dir)
            .with_context(|| format!("open {} for sync", self.dir.display()))?
            .sync_all()
            .with_context(|| format!("sync {}", self.dir.display()))?;
        Ok(hash)
    }

    /// Load a module and verify it still matches its hash.
    ///
    /// The stored file for `hash` (a native worker needs the path).
    pub(crate) fn path_of(&self, hash: &str) -> Result<PathBuf> {
        self.path(hash)
    }

    /// Read the module stored under `hash`, verifying its hash.
    ///
    /// # Errors
    ///
    /// Missing file or a hash mismatch (tampering or disk corruption).
    pub fn load(&self, hash: &str) -> Result<Vec<u8>> {
        let path = self.path(hash)?;
        let wasm = std::fs::read(&path)
            .with_context(|| format!("read world module {}", path.display()))?;
        ensure!(
            module_hash(&wasm) == hash,
            "world module {} does not match its hash",
            path.display()
        );
        Ok(wasm)
    }
}

#[cfg(feature = "sandbox-exec")]
const FUNCTION_TICK_RUNTIME_FILE: &str = "function-tick-runtime.json";
#[cfg(feature = "sandbox-exec")]
const FUNCTION_TICK_MODULE_DIR: &str = "function-tick-modules";

#[cfg(feature = "sandbox-exec")]
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct FunctionTickRuntimeSidecar {
    schema_version: u32,
    driver: crate::world_function_tick::FunctionTickDriverCheckpoint,
    resolver: crate::world_intent::IntentResolverCheckpoint,
    position: FunctionTickJournalPosition,
    pending_intent: Option<String>,
}

/// A private cursor into the source journal. System events do not advance
/// WorldCore's participant sequence, so that sequence cannot fence recovery.
#[cfg(feature = "sandbox-exec")]
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FunctionTickJournalPosition {
    journal_name: String,
    offset: u64,
    tail_hash: String,
}

#[cfg(feature = "sandbox-exec")]
impl FunctionTickJournalPosition {
    fn capture(path: &Path) -> Result<Self> {
        use std::io::{Seek, SeekFrom};
        let mut file = File::open(path)?;
        let offset = file.metadata()?.len();
        let start = offset.saturating_sub(64);
        file.seek(SeekFrom::Start(start))?;
        let mut tail = Vec::new();
        file.read_to_end(&mut tail)?;
        Ok(Self {
            journal_name: path
                .file_name()
                .and_then(|name| name.to_str())
                .context("journal name is not UTF-8")?
                .to_owned(),
            offset,
            tail_hash: crate::world_cache::artifact_hash(&tail),
        })
    }

    fn suffix(&self, dir: &Path) -> Result<Vec<JournalEntry>> {
        use std::io::{Seek, SeekFrom};
        let mut components = Path::new(&self.journal_name).components();
        ensure!(
            matches!(components.next(), Some(std::path::Component::Normal(_)))
                && components.next().is_none(),
            "invalid function runtime journal name"
        );
        let mut file = File::open(dir.join(&self.journal_name))?;
        ensure!(
            file.metadata()?.len() >= self.offset,
            "function runtime journal cursor was truncated"
        );
        let start = self.offset.saturating_sub(64);
        file.seek(SeekFrom::Start(start))?;
        let mut tail = vec![0; (self.offset - start) as usize];
        file.read_exact(&mut tail)?;
        ensure!(
            crate::world_cache::artifact_hash(&tail) == self.tail_hash,
            "function runtime journal cursor no longer matches history"
        );
        let mut suffix = String::new();
        file.read_to_string(&mut suffix)?;
        suffix
            .lines()
            .map(|line| {
                serde_json::from_str(line).context("decode function runtime journal suffix")
            })
            .collect()
    }
}

#[cfg(feature = "sandbox-exec")]
pub(crate) struct RestoredFunctionTickRuntime {
    pub(crate) driver: crate::world_function_tick::FunctionTickDriver,
    pub(crate) resolver: crate::world_intent::IntentResolver,
    pub(crate) pending_intent: Option<String>,
}

/// Persist the host-private function tick runtime beside, but outside, the
/// participant-visible world journal. Module artifacts are stored separately
/// under their BLAKE3 content hashes before the checkpoint is atomically
/// installed.
#[cfg(feature = "sandbox-exec")]
pub(crate) fn save_function_tick_runtime(
    world_dir: &Path,
    driver: &crate::world_function_tick::FunctionTickDriver,
    resolver: &crate::world_intent::IntentResolver,
    position: FunctionTickJournalPosition,
    pending_intent: Option<String>,
) -> Result<()> {
    for (hash, module) in driver.checkpoint_modules() {
        store_function_tick_module(world_dir, &hash, &module)?;
    }
    let checkpoint = FunctionTickRuntimeSidecar {
        schema_version: 2,
        driver: driver.checkpoint(),
        resolver: resolver.checkpoint(),
        position,
        pending_intent,
    };
    let bytes =
        serde_json::to_vec(&checkpoint).context("encode function tick runtime checkpoint")?;
    write_function_tick_file(&world_dir.join(FUNCTION_TICK_RUNTIME_FILE), &bytes)
        .context("write function tick runtime checkpoint")
}

/// Capture the existing publication checkpoint before staging a candidate.
#[cfg(feature = "sandbox-exec")]
pub(crate) fn function_publication_checkpoint(world_dir: &Path) -> Result<Vec<u8>> {
    std::fs::read(world_dir.join(FUNCTION_TICK_RUNTIME_FILE))
        .context("read previous function publication checkpoint")
}

/// Restore the exact prior checkpoint, including after a failed post-rename
/// directory sync. Orphaned content-addressed module files are harmless.
#[cfg(feature = "sandbox-exec")]
pub(crate) fn restore_function_publication_checkpoint(
    world_dir: &Path,
    bytes: &[u8],
) -> Result<()> {
    write_function_tick_file(&world_dir.join(FUNCTION_TICK_RUNTIME_FILE), bytes)
}

/// Load and validate a host-private function tick checkpoint before actor
/// startup. Missing artifacts, malformed state and content-hash mismatches
/// are errors, so the actor cannot silently invoke a different or absent
/// function version after restart.
#[cfg(feature = "sandbox-exec")]
pub(crate) fn load_function_tick_runtime(
    world_dir: &Path,
    limits: crate::sandbox::SandboxLimits,
    journal: &mut dyn WorldJournal,
) -> Result<Option<RestoredFunctionTickRuntime>> {
    let path = world_dir.join(FUNCTION_TICK_RUNTIME_FILE);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).with_context(|| format!("read {}", path.display())),
    };
    let checkpoint: FunctionTickRuntimeSidecar = serde_json::from_slice(&bytes)
        .with_context(|| format!("decode function tick runtime checkpoint {}", path.display()))?;
    ensure!(
        checkpoint.schema_version == 2,
        "unsupported function tick runtime checkpoint version {}",
        checkpoint.schema_version
    );
    let modules_dir = world_dir.join(FUNCTION_TICK_MODULE_DIR);
    let driver = crate::world_function_tick::FunctionTickDriver::from_checkpoint(
        limits,
        checkpoint.driver,
        |hash| {
            function_tick_module_path(&modules_dir, hash)
                .ok()
                .and_then(|module_path| std::fs::read(module_path).ok())
        },
    )
    .context("restore function tick driver")?;
    let resolver = crate::world_intent::IntentResolver::from_checkpoint(checkpoint.resolver)
        .context("restore function intent resolver")?;
    let current_position = journal.function_tick_position()?;
    ensure!(
        checkpoint.position.journal_name == current_position.journal_name,
        "function runtime checkpoint belongs to a different journal"
    );
    let suffix = checkpoint.position.suffix(world_dir)?;
    // Stamps may survive without their mutation after a torn append. They
    // carry no guest effect; all other entries must obey the protocol below.
    let mutations: Vec<_> = suffix
        .iter()
        .filter(|entry| !matches!(entry, JournalEntry::AppendStamp { .. }))
        .collect();
    let pending_intent = match checkpoint.pending_intent {
        Some(text) => {
            let value: serde_json::Value = serde_json::from_str(&text)?;
            let tick = value["intent_tick"]["tick_id"].as_u64();
            ensure!(
                value["cap"] == "world.intent.tick"
                    && tick.and_then(|tick| tick.checked_add(1)) == Some(resolver.open_tick()),
                "pending function intent does not match resolver position"
            );
            match mutations.as_slice() {
                [] => Some(text),
                [JournalEntry::System { event }]
                    if event.sequence == 0
                        && event.participant_id == 0
                        && event.kind
                            == (crate::world::WorldEventKind::System {
                                event: text.clone(),
                            }) =>
                {
                    None
                }
                _ => bail!("pending function intent conflicts with journal suffix"),
            }
        }
        None => {
            for entry in mutations {
                if let JournalEntry::System { event } = entry
                    && let crate::world::WorldEventKind::System { event: text } = &event.kind
                    && let Ok(value) = serde_json::from_str::<serde_json::Value>(text)
                {
                    ensure!(
                        value["cap"] != "time.tick" && value["cap"] != "world.intent.tick",
                        "function runtime has an unmatched journal tick; refusing ambiguous recovery"
                    );
                }
            }
            None
        }
    };
    Ok(Some(RestoredFunctionTickRuntime {
        driver,
        resolver,
        pending_intent,
    }))
}

#[cfg(feature = "sandbox-exec")]
fn function_tick_module_path(dir: &Path, hash: &str) -> Result<PathBuf> {
    ensure!(
        hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "invalid function module hash"
    );
    Ok(dir.join(format!("{hash}.wasm")))
}

#[cfg(feature = "sandbox-exec")]
fn store_function_tick_module(world_dir: &Path, hash: &str, bytes: &[u8]) -> Result<()> {
    ensure!(
        crate::world_cache::artifact_hash(bytes) == hash,
        "function module bytes do not match content hash {hash}"
    );
    let dir = world_dir.join(FUNCTION_TICK_MODULE_DIR);
    let path = function_tick_module_path(&dir, hash)?;
    if path.exists() {
        let existing = std::fs::read(&path)
            .with_context(|| format!("read existing function module {}", path.display()))?;
        ensure!(
            crate::world_cache::artifact_hash(&existing) == hash,
            "existing function module {} does not match its content hash",
            path.display()
        );
        return Ok(());
    }
    std::fs::create_dir_all(&dir).with_context(|| format!("create {}", dir.display()))?;
    let mut staged = tempfile::NamedTempFile::new_in(&dir)
        .with_context(|| format!("stage function module in {}", dir.display()))?;
    staged
        .write_all(bytes)
        .with_context(|| format!("write function module {}", path.display()))?;
    staged
        .as_file()
        .sync_all()
        .with_context(|| format!("sync function module {}", path.display()))?;
    staged
        .persist(&path)
        .map_err(|error| error.error)
        .with_context(|| format!("install function module {}", path.display()))?;
    sync_directory(&dir)
        .with_context(|| format!("sync function module directory {}", dir.display()))
}

#[cfg(feature = "sandbox-exec")]
fn write_function_tick_file(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("{} has no parent", path.display()))?;
    std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
    let mut staged = tempfile::NamedTempFile::new_in(dir)
        .with_context(|| format!("stage function tick checkpoint in {}", dir.display()))?;
    staged
        .write_all(bytes)
        .with_context(|| format!("write function tick checkpoint {}", path.display()))?;
    staged
        .as_file()
        .sync_all()
        .with_context(|| format!("sync function tick checkpoint {}", path.display()))?;
    staged
        .persist(path)
        .map_err(|error| error.error)
        .with_context(|| format!("install function tick checkpoint {}", path.display()))?;
    sync_directory(dir)
        .with_context(|| format!("sync function tick checkpoint directory {}", dir.display()))
}

/// Stands in for a program that could not be restored; every call fails,
/// which makes the actor mark the program unhealthy until an admin installs
/// a replacement. Chat and membership keep working.
struct UnavailableProgram(String);

impl WorldProgram for UnavailableProgram {
    fn update(&mut self, _event: &crate::world::WorldEvent) -> Result<()> {
        bail!("world program unavailable: {}", self.0)
    }
    fn view(&mut self, _viewer: &crate::world::Participant) -> Result<Option<String>> {
        bail!("world program unavailable: {}", self.0)
    }
}

/// What [`open_world`] found on disk.
#[derive(Clone, Debug, Default)]
pub struct OpenReport {
    /// Last committed sequence.
    pub sequence: u64,
    /// Participants (including revoked) known to the journal.
    pub journal_entries: usize,
    /// Active module, if any.
    pub module_hash: Option<String>,
    /// Inputs replayed into the restored program.
    pub replayed_inputs: usize,
    /// Why the program could not be restored, if it could not.
    pub program_error: Option<String>,
}

/// Open a durable world rooted at `dir`, restoring state from its journal.
///
/// # Errors
///
/// Fails if the journal is corrupt or belongs to another world. A module
/// that cannot be loaded or replayed does **not** fail the open: the world
/// starts with chat and membership intact and the program marked unavailable
/// (see [`OpenReport::program_error`]).
pub async fn open_world(
    dir: &Path,
    world_id: &str,
    limits: WorldLimits,
    runtime: crate::world_limits::RuntimeLimits,
    service: impl FnOnce(WorldHandle) -> WorldService,
) -> Result<(WorldService, OpenReport)> {
    open_world_inner(dir, world_id, None, limits, runtime, None, service).await
}

/// Open a durable world and install its runtime account and world-membership
/// boundary gate before the restored core is moved into the world actor.
///
/// The gate is runtime wiring and is deliberately not journaled. Callers
/// without an operator boundary configuration should use [`open_world`].
pub async fn open_world_with_directory_gate(
    dir: &Path,
    world_id: &str,
    limits: WorldLimits,
    runtime: crate::world_limits::RuntimeLimits,
    gate: Option<std::sync::Arc<dyn id_directory::directory::BoundaryGate>>,
    service: impl FnOnce(WorldHandle) -> WorldService,
) -> Result<(WorldService, OpenReport)> {
    open_world_inner(dir, world_id, None, limits, runtime, gate, service).await
}

/// Open a durable world inside one partition (#3898): the journal is
/// opened through [`FileJournal::open_in_partition`], so a new world is
/// bound to `jurisdiction` before its first journal byte, and a world
/// bound elsewhere, an unassigned legacy world or a malformed binding is
/// refused before the journal is read and before its directory, petname
/// or outbox files are touched.
///
/// `jurisdiction` must come from trusted server or account configuration,
/// never from a client request.
///
/// # Errors
///
/// As [`open_world_with_directory_gate`], plus every refusal of
/// [`FileJournal::open_in_partition`].
pub async fn open_world_in_partition(
    dir: &Path,
    world_id: &str,
    jurisdiction: &str,
    limits: WorldLimits,
    runtime: crate::world_limits::RuntimeLimits,
    gate: Option<std::sync::Arc<dyn id_directory::directory::BoundaryGate>>,
    service: impl FnOnce(WorldHandle) -> WorldService,
) -> Result<(WorldService, OpenReport)> {
    open_world_inner(
        dir,
        world_id,
        Some(jurisdiction),
        limits,
        runtime,
        gate,
        service,
    )
    .await
}

async fn open_world_inner(
    dir: &Path,
    world_id: &str,
    jurisdiction: Option<&str>,
    limits: WorldLimits,
    runtime: crate::world_limits::RuntimeLimits,
    gate: Option<std::sync::Arc<dyn id_directory::directory::BoundaryGate>>,
    service: impl FnOnce(WorldHandle) -> WorldService,
) -> Result<(WorldService, OpenReport)> {
    let journal_path = dir.join("journal.jsonl");
    let id = world_id.to_owned();
    let ack_mode = limits.journal_ack_mode;
    let jurisdiction = jurisdiction.map(str::to_owned);
    let (mut journal, entries) = tokio::task::spawn_blocking(move || match jurisdiction {
        Some(jurisdiction) => {
            FileJournal::open_in_partition(&journal_path, &id, &jurisdiction, ack_mode)
        }
        None => FileJournal::open_with_ack_mode(&journal_path, &id, ack_mode),
    })
    .await
    .context("journal open task")??;
    if let Some(tombstone) = read_world_tombstone(dir)? {
        if tombstone.world_id != world_id {
            bail!(
                "world directory is tombstoned for identity {:?}, not {:?}",
                tombstone.world_id,
                world_id
            );
        }
        bail!(
            "world {:?} is tombstoned at journal entry {}",
            tombstone.world_id,
            tombstone.journal_entries
        );
    }
    let journal_entries = entries.len();
    #[cfg(feature = "sandbox-exec")]
    let mut function_tick_runtime = load_function_tick_runtime(dir, runtime.sandbox, &mut journal)?;
    #[cfg(feature = "sandbox-exec")]
    let mut recovery_append = Vec::new();
    #[cfg(feature = "sandbox-exec")]
    let entries = {
        let mut entries = entries;
        if let Some(text) = function_tick_runtime
            .as_ref()
            .and_then(|runtime| runtime.pending_intent.as_ref())
        {
            let core = WorldCore::restore_with_runtime(
                world_id,
                limits.clone(),
                runtime,
                entries.clone(),
            )?
            .core;
            // Derive the next append stamp from repaired history, including an
            // orphan stamp. Never reuse an operation id already in the journal.
            recovery_append.push(core.append_stamp());
            recovery_append.push(JournalEntry::System {
                event: crate::world::WorldEvent {
                    sequence: 0,
                    participant_id: 0,
                    kind: crate::world::WorldEventKind::System {
                        event: text.clone(),
                    },
                },
            });
            entries.extend(recovery_append.iter().cloned());
        }
        entries
    };
    let mut restored = WorldCore::restore_with_runtime(world_id, limits, runtime, entries)?;
    let directory_path = dir.join("directory.jsonl");
    let directory =
        tokio::task::spawn_blocking(move || crate::directory::Directory::open(&directory_path))
            .await
            .context("directory open task")??;
    *restored.core.directory_mut() = directory;
    install_world_boundary_gate(&mut restored.core, gate);
    let petnames_path = dir.join("petnames.jsonl");
    let petnames =
        tokio::task::spawn_blocking(move || crate::petname::Petnames::open(&petnames_path))
            .await
            .context("petnames open task")??;
    restored.core.set_petnames(petnames);
    let outbox_path = dir.join("outbox.jsonl");
    let outbox =
        tokio::task::spawn_blocking(move || crate::envelope_outbox::Outbox::open(&outbox_path))
            .await
            .context("outbox open task")??;
    let modules = ModuleDir::new(dir.join("modules"));
    let mut report = OpenReport {
        sequence: 0,
        journal_entries,
        module_hash: restored.program.as_ref().map(|p| p.module_hash.clone()),
        replayed_inputs: 0,
        program_error: None,
    };

    let mut restored_module = None;
    let program: Box<dyn WorldProgram> = match &restored.program {
        None => Box::new(EmptyProgram),
        Some(spec) => match restore_program(
            &modules,
            world_id,
            spec,
            &restored.replay,
            restored.core.execution_profile().resolve(runtime)?,
        )
        .await
        {
            Ok((program, wasm)) => {
                report.replayed_inputs = restored.replay.len();
                restored_module = Some(wasm);
                program
            }
            Err(error) => {
                #[cfg(feature = "sandbox-exec")]
                if !recovery_append.is_empty() {
                    return Err(error).context("guest rejected pending function intent recovery");
                }
                let message = format!("{error:#}");
                tracing::error!("world {world_id}: could not restore program: {message}");
                report.program_error = Some(message.clone());
                Box::new(UnavailableProgram(message))
            }
        },
    };
    report.sequence = restored.core.current_sequence();
    #[cfg(feature = "sandbox-exec")]
    if let Some(functions) = function_tick_runtime.as_mut() {
        if !recovery_append.is_empty() {
            journal.append_batch(&recovery_append)?;
        }
        // A previous append may have survived before its pending-clear did.
        // Force durability even in relaxed ack modes before clearing it now.
        let position = journal.function_tick_position()?;
        save_function_tick_runtime(dir, &functions.driver, &functions.resolver, position, None)?;
        functions.pending_intent = None;
    }
    #[cfg(feature = "sandbox-exec")]
    let function_tick_runtime =
        function_tick_runtime.map(|runtime| (runtime.driver, runtime.resolver));
    #[cfg(feature = "sandbox-exec")]
    let handle = WorldHandle::spawn_restored_with_function_tick_runtime(
        restored.core,
        program,
        Some(Box::new(journal)),
        Some(WorldHandle::host_device_manifest()),
        function_tick_runtime,
    );
    #[cfg(not(feature = "sandbox-exec"))]
    let handle = WorldHandle::spawn_restored(
        restored.core,
        program,
        Some(Box::new(journal)),
        Some(WorldHandle::host_device_manifest()),
    );
    let service = service(handle).with_module_dir(modules).with_outbox(outbox);
    if let Some(wasm) = restored_module {
        service.adopt_module(wasm).await?;
    }
    Ok((service, report))
}

fn install_world_boundary_gate(
    core: &mut WorldCore,
    gate: Option<std::sync::Arc<dyn id_directory::directory::BoundaryGate>>,
) {
    if let Some(gate) = gate {
        core.directory_mut()
            .set_boundary_gate(std::sync::Arc::clone(&gate));
        core.set_world_boundary_gate(gate);
    }
}

/// Open a read-only replica world rooted at `dir` (F12.13 phase 4).
///
/// The replica directory holds the verified journal at
/// `journal.jsonl` (written by [`crate::world::DurableReceiver`]), an
/// optional `directory.jsonl` carrying the directory facts the replicated
/// capabilities depend on (replayed without rewriting it; installed by
/// the receiver from the stream's signed Directory sidecar frames), and
/// an optional `modules/` store (populated by the receiver from signed
/// Module sidecar frames, content-addressed by hash). Opening never invents history: the committed journal
/// entries are re-validated and restored presence-preserving (no header
/// bumps, no entry synthesis, no compaction), and the actor spawns
/// read-only with no journal to append to — every local mutation and
/// program side effect is refused while spectator reads serve over the
/// existing session protocol.
///
/// Crash debris is recovered, not served: like the receiver, opening drops
/// an interrupted tail append back to the last committed batch and ignores
/// torn scratch files. Either way the last committed state is what serves.
///
/// # Errors
///
/// Fails when no committed replica journal exists yet, when the journal is
/// not a well-formed chain for `world_id` under `pinned_source`, or when
/// the directory facts do not apply. A module that cannot be loaded or
/// replayed does **not** fail the open: like the writer path, the replica
/// serves with the program marked unavailable (see
/// [`OpenReport::program_error`]).
pub async fn open_replica(
    dir: &Path,
    world_id: &str,
    pinned_source: [u8; 32],
    limits: WorldLimits,
    runtime: crate::world_limits::RuntimeLimits,
    service: impl FnOnce(WorldHandle) -> WorldService,
) -> Result<(WorldService, OpenReport, crate::world::ReplicaCursor)> {
    let (service, report, cursor, _status) = open_replica_impl(
        dir,
        world_id,
        pinned_source,
        limits,
        runtime,
        service,
        None,
        0,
    )
    .await?;
    Ok((service, report, cursor))
}

/// Operator-facing status of an opened replica (F12.13 phase 5): the
/// pinned source it follows, the world it serves, where its verified
/// cursor stands, and how much of the policy-B admission window
/// remains — the staleness surface an operator (or a follow CLI)
/// reports from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplicaStatus {
    /// The world this replica serves.
    pub world_id: String,
    /// The pinned writer source key the journal was verified against.
    pub source: [u8; 32],
    /// The verified journal cursor the replica stands at.
    pub cursor: crate::world::ReplicaCursor,
    /// When the held admission lease expires, if the replica was
    /// opened under one.
    pub lease_expires_at_unix_ms: Option<u64>,
    /// Admission window left at open time, in milliseconds (zero once
    /// expired); `None` when the replica was opened ungated.
    pub lease_remaining_ms: Option<u64>,
    /// Whether a NEW spectator may be admitted at open time: under a
    /// gate, only while the held lease verifies; ungated replicas keep
    /// the journal-only admission of the phase-4 path.
    pub admits_new_spectators: bool,
}

/// As [`open_replica`], under the policy-B admission gate (F12.13
/// phase 5): the replica serves reads exactly as before, but a
/// spectator who was not present at the verified cursor is admitted
/// only while `lease` — the writer-signed admission lease for this
/// world from the pinned source — verifies at admission time
/// ([`crate::world::SignedAdmissionLease::verify`], enforced by
/// [`crate::world::ReplicaAdmissionGate`] in the actor). An expired
/// or not-yet-valid lease does NOT fail the open: serving continues
/// and new admissions stop until resync, per policy B. A lease that
/// fails verification for a non-time reason (another source, another
/// world, a bad signature) is an operator misconfiguration and fails
/// the open. A `None` lease opens the replica gated with no lease
/// held: existing participants are served, no new spectator is
/// admitted. `now_unix_ms` is the open-time clock for the returned
/// [`ReplicaStatus`]; the gate itself checks the actor's clock at
/// each admission.
///
/// # Errors
///
/// As [`open_replica`], and additionally when a supplied lease fails
/// verification for a non-time reason.
pub async fn open_replica_with_admission(
    dir: &Path,
    world_id: &str,
    pinned_source: [u8; 32],
    limits: WorldLimits,
    runtime: crate::world_limits::RuntimeLimits,
    service: impl FnOnce(WorldHandle) -> WorldService,
    lease: Option<crate::world::SignedAdmissionLease>,
    now_unix_ms: u64,
) -> Result<(
    WorldService,
    OpenReport,
    crate::world::ReplicaCursor,
    ReplicaStatus,
)> {
    open_replica_impl(
        dir,
        world_id,
        pinned_source,
        limits,
        runtime,
        service,
        Some(lease),
        now_unix_ms,
    )
    .await
}

async fn open_replica_impl(
    dir: &Path,
    world_id: &str,
    pinned_source: [u8; 32],
    limits: WorldLimits,
    runtime: crate::world_limits::RuntimeLimits,
    service: impl FnOnce(WorldHandle) -> WorldService,
    admission: Option<Option<crate::world::SignedAdmissionLease>>,
    now_unix_ms: u64,
) -> Result<(
    WorldService,
    OpenReport,
    crate::world::ReplicaCursor,
    ReplicaStatus,
)> {
    use crate::world::{DurableReceiver, restore_replica_entries_with_runtime};

    // A lease bound to another source or world, or with a bad
    // signature, is a misconfiguration: fail before touching the
    // directory. Time-window failures are not: policy B keeps the
    // replica serving with new admissions stopped.
    if let Some(Some(lease)) = &admission {
        use crate::world::AdmissionLeaseError;
        match lease.verify(pinned_source, world_id, now_unix_ms) {
            Ok(()) | Err(AdmissionLeaseError::Expired) | Err(AdmissionLeaseError::NotYetValid) => {}
            Err(error) => return Err(error.into()),
        }
    }

    let dir_owned = dir.to_owned();
    let id = world_id.to_owned();
    let id_for_receiver = id.clone();
    let (journal_bytes, committed) = tokio::task::spawn_blocking(move || {
        let receiver = DurableReceiver::open(&dir_owned, &id_for_receiver, pinned_source)?;
        let committed = receiver.committed_cursor();
        let bytes = receiver.read_journal()?;
        Ok::<_, crate::world::ReceiverError>((bytes, committed))
    })
    .await
    .context("replica open task")??;
    ensure!(
        committed.is_some(),
        "replica {world_id} has no committed journal yet"
    );
    let entries = crate::world::parse_replica_journal(&journal_bytes, world_id)?;
    let journal_entries = entries.len();
    let subjects = replica_subjects(&entries);
    let directory_path = dir.join("directory.jsonl");
    let restored = tokio::task::spawn_blocking({
        let directory_path = directory_path.clone();
        move || {
            // Read-only replay: opening a replica must not truncate or
            // rewrite the directory sidecar.
            let directory = crate::directory::Directory::replay_read_only(&directory_path)
                .context("directory open")?;
            let restored = restore_replica_entries_with_runtime(
                &id, limits, runtime, entries, &directory, &subjects,
            )?;
            Ok::<_, anyhow::Error>(restored)
        }
    })
    .await
    .context("replica restore task")??;
    let core = restored.core;
    // Petnames are explicitly outside F12.13's replication scope, and no
    // local directory session can run in replica mode. Keep the default
    // in-memory model instead of opening a mutating sidecar.
    let cursor = restored.cursor;
    let modules = ModuleDir::new(dir.join("modules"));
    let mut report = OpenReport {
        sequence: cursor.sequence,
        journal_entries,
        module_hash: restored.program.as_ref().map(|p| p.module_hash.clone()),
        replayed_inputs: 0,
        program_error: None,
    };

    let mut restored_module = None;
    let program: Box<dyn WorldProgram> = match &restored.program {
        None => Box::new(EmptyProgram),
        Some(spec) => match restore_program(
            &modules,
            world_id,
            spec,
            &restored.replay,
            core.execution_profile().resolve(runtime)?,
        )
        .await
        {
            Ok((program, wasm)) => {
                report.replayed_inputs = restored.replay.len();
                restored_module = Some(wasm);
                program
            }
            Err(error) => {
                let message = format!("{error:#}");
                tracing::error!("replica {world_id}: could not restore program: {message}");
                report.program_error = Some(message.clone());
                Box::new(UnavailableProgram(message))
            }
        },
    };
    // No journal, no outbox: the replica appends nothing and queues nothing
    // for other servers. Directory writes are refused by the read-only
    // actor, so directory facts stay fixed to the local replica sidecar.
    let (lease_expires_at_unix_ms, lease_remaining_ms, admits_new_spectators) = match &admission {
        None => (None, None, true),
        Some(None) => (None, None, false),
        Some(Some(lease)) => (
            Some(lease.lease.expires_at_unix_ms),
            Some(lease.remaining_ms(now_unix_ms)),
            lease.admits_new_spectator(pinned_source, world_id, now_unix_ms),
        ),
    };
    let admission_gate = admission.map(|lease| {
        crate::world::ReplicaAdmissionGate::new(
            lease,
            pinned_source,
            world_id,
            restored.presence.keys().copied().collect(),
        )
    });
    let handle = match admission_gate {
        Some(gate) => WorldHandle::spawn_read_only_with_admission(
            core,
            program,
            restored.presence,
            Some(gate),
        )?,
        None => WorldHandle::spawn_read_only(core, program, restored.presence)?,
    };
    let mut service = service(handle).with_module_dir(modules);
    // Replica sessions are spectator-only; a configured writer admin token,
    // mail sender, compiler, outbox or blob uploader must not leak into the
    // replica service. The actor remains the authoritative enforcement layer.
    service.admin_token = None;
    service.mail = None;
    service.outbox = None;
    service.compiler = None;
    service.blobs = None;
    if let Some(wasm) = restored_module {
        service.adopt_module(wasm).await?;
    }
    let status = ReplicaStatus {
        world_id: world_id.to_owned(),
        source: pinned_source,
        cursor,
        lease_expires_at_unix_ms,
        lease_remaining_ms,
        admits_new_spectators,
    };
    Ok((service, report, cursor, status))
}

/// Every account appearing in a replica journal's capability chains: the
/// subjects the replica's directory facts must cover for
/// [`WorldCore::effective_scopes`](crate::world::WorldCore::effective_scopes).
fn replica_subjects(entries: &[JournalEntry]) -> std::collections::BTreeSet<String> {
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

/// What a fork copies from one world into a new one (F12.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForkSpec {
    /// The world the fork is copied from.
    pub from_world_id: String,
    /// The new world's id (what its journal header will say).
    pub to_world_id: String,
    /// Whether the fork is marked reusable as a template.
    pub template: bool,
}

/// Read a journal's entries without opening it for append.
///
/// A torn final fragment — a last chunk with no terminating newline, left by
/// a crash mid-append — is excluded with a warning, mirroring
/// [`FileJournal::open`]: that entry was never acknowledged, and a world its
/// own open repairs must stay forkable (#1523). A newline-terminated line
/// that does not parse was fully written, so it stays fatal corruption in
/// any position, including the last line.
fn read_journal_entries(path: &Path) -> Result<Vec<JournalEntry>> {
    let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
    let mut lines: Vec<&[u8]> = bytes.split(|byte| *byte == b'\n').collect();
    if bytes.last() != Some(&b'\n') {
        // The split's final chunk is an unterminated fragment (or the empty
        // tail of an empty file); it is not a complete entry.
        if let Some(fragment) = lines.pop() {
            if !fragment.is_empty() {
                tracing::warn!(
                    "world journal {}: dropping torn final entry at byte {}",
                    path.display(),
                    bytes.len() - fragment.len()
                );
            }
        }
    }
    let mut entries = Vec::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let entry: JournalEntry = serde_json::from_slice(line)
            .with_context(|| format!("{} is corrupt", path.display()))?;
        entries.push(entry);
    }
    Ok(entries)
}

/// Sync a directory so the entries inside it are durable: a file-data
/// fsync alone does not promise the directory entry itself survives a
/// crash. Sibling paths (journal compaction, [`ModuleDir::save`]) treat
/// a failure here as fatal; callers propagate it the same way.
///
/// # Errors
///
/// The directory cannot be opened, or its sync fails.
fn sync_directory(dir: &Path) -> Result<()> {
    File::open(dir)
        .with_context(|| format!("open {} for sync", dir.display()))?
        .sync_all()
        .with_context(|| format!("sync {}", dir.display()))
}

/// Fork a durable world: copy the source's journal and modules into `dst_dir`
/// under a new world id, and record the fork provenance (F12.2).
///
/// The copied entries reproduce the parent's state exactly — the fork replays
/// to the parent's records at the fork point. The `Created` header is
/// rewritten to the new id, a [`JournalEntry::Forked`] records the origin, and
/// the module files are copied unchanged. Success is reported only once
/// the destination is crash-durable (#16140): the journal and each copied
/// module are synced, then the destination directory, its `modules`
/// directory, and the destination's parent are synced.
///
/// # Errors
///
/// A missing or corrupt source journal, a source journal that belongs to a
/// different world, or I/O failures writing or syncing the destination.
pub fn fork_world(src_dir: &Path, dst_dir: &Path, spec: &ForkSpec) -> Result<()> {
    fork_world_with_dir_sync(src_dir, dst_dir, spec, &sync_directory)
}

/// [`fork_world`] with the directory-sync step supplied, split out so
/// tests can fault-inject a sync failure (the same shape as the
/// #16058/#16131 durability tests).
fn fork_world_with_dir_sync(
    src_dir: &Path,
    dst_dir: &Path,
    spec: &ForkSpec,
    sync_dir: &dyn Fn(&Path) -> Result<()>,
) -> Result<()> {
    let mut entries = read_journal_entries(&src_dir.join("journal.jsonl"))?;
    let Some(JournalEntry::Created {
        world_id,
        version: source_version,
    }) = entries.first()
    else {
        bail!("source journal has no Created header");
    };
    let source_version = *source_version;
    ensure!(
        world_id == &spec.from_world_id,
        "source journal belongs to {world_id:?}, not {:?}",
        spec.from_world_id
    );

    // The fork point: the latest checkpoint or program install.
    let mut at_sequence = 0u64;
    let mut from_module_hash: Option<String> = None;
    for entry in &entries {
        match entry {
            JournalEntry::Checkpoint {
                sequence,
                module_hash,
                ..
            } => {
                at_sequence = *sequence;
                from_module_hash = Some(module_hash.clone());
            }
            JournalEntry::Committed { event } => {
                at_sequence = event.sequence.max(at_sequence);
                if let WorldEventKind::ProgramInstalled { module_hash, .. } = &event.kind {
                    from_module_hash = Some(module_hash.clone());
                }
            }
            _ => {}
        }
    }

    // Rewrite the header to the new world and record the origin. The fork
    // keeps at least the source's header version (and whatever its entries
    // require): resetting it to `JOURNAL_VERSION` would re-create the
    // issue-#227 hazard for a source that already carries a profile entry.
    let fork_version = entries
        .iter()
        .map(journal_version_required_by)
        .max()
        .unwrap_or(JOURNAL_VERSION)
        .max(source_version);
    entries[0] = JournalEntry::Created {
        world_id: spec.to_world_id.clone(),
        version: fork_version,
    };
    entries.push(JournalEntry::Forked {
        from_world_id: spec.from_world_id.clone(),
        from_module_hash: from_module_hash.unwrap_or_default(),
        template: spec.template,
        at_sequence,
    });

    // Write the destination journal, fsynced. The file-data sync alone
    // is not the durability promise the caller reads into `Ok(())`
    // (#16140): the journal's directory entry, the copied modules and
    // their directory, and the destination directory's own entry in
    // its parent are all synced below before success is reported.
    std::fs::create_dir_all(dst_dir).with_context(|| format!("create {}", dst_dir.display()))?;
    let path = dst_dir.join("journal.jsonl");
    let mut file = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&path)
        .with_context(|| format!("open {}", path.display()))?;
    for entry in &entries {
        file.write_all(serde_json::to_string(entry)?.as_bytes())?;
        file.write_all(b"\n")?;
    }
    file.sync_all().context("sync forked journal")?;
    drop(file);

    // Copy the module files, content-addressed under the same hashes.
    // Each copy is synced before its directory entry is: a synced entry
    // pointing at torn content would still be a torn module.
    let src_modules = src_dir.join("modules");
    let dst_modules = dst_dir.join("modules");
    let copied_modules = src_modules.is_dir();
    if copied_modules {
        std::fs::create_dir_all(&dst_modules)
            .with_context(|| format!("create {}", dst_modules.display()))?;
        for entry in std::fs::read_dir(&src_modules)? {
            let entry = entry?;
            let copied = dst_modules.join(entry.file_name());
            std::fs::copy(entry.path(), &copied)
                .with_context(|| format!("copy module {}", copied.display()))?;
            File::open(&copied)
                .with_context(|| format!("open {} for sync", copied.display()))?
                .sync_all()
                .with_context(|| format!("sync {}", copied.display()))?;
        }
        sync_dir(&dst_modules)?;
    }

    // Make the destination itself durable: `dst_dir`'s sync covers the
    // journal (and `modules/`) entries inside it, and its parent's sync
    // covers the new `dst_dir` entry `create_dir_all` made there. Any
    // failure is fatal — reporting success for a fork a crash can lose
    // is the defect — so propagate instead of returning `Ok`.
    sync_dir(dst_dir)?;
    if let Some(parent) = dst_dir.parent().filter(|p| !p.as_os_str().is_empty()) {
        sync_dir(parent)?;
    }
    Ok(())
}

/// One bundle install a world's journal records (#8546).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BundleInstallRecord {
    /// The install event's journal sequence, or `None` for the active
    /// install a checkpoint names when its install event was compacted
    /// away.
    pub sequence: Option<u64>,
    /// The install record as written: identity, ABI, lineage, signature
    /// and the policy chosen at that install.
    pub provenance: crate::world::BundleProvenance,
}

/// A world's bundle install history as its journal still holds it (#8546).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BundleInstallHistory {
    /// Bundle installs, oldest first.
    pub installs: Vec<BundleInstallRecord>,
    /// Whether the history reaches back to the world's creation. A
    /// checkpoint keeps only a bounded window of earlier events, so after
    /// compaction older installs may be missing.
    pub complete: bool,
}

/// The bundle installs, oldest first, that a journal's entries record.
///
/// Live install events are read in order. A checkpoint replaces what came
/// before it with its retained admin-history window; when that window
/// holds no record of the checkpoint's active bundle install, the active
/// install is listed without a sequence. Reads only.
#[must_use]
pub fn bundle_install_history(entries: &[JournalEntry]) -> BundleInstallHistory {
    use crate::world::{ModuleProvenance, WorldEvent};

    fn bundle_install(event: &WorldEvent) -> Option<BundleInstallRecord> {
        match &event.kind {
            WorldEventKind::ProgramInstalled {
                provenance: Some(ModuleProvenance::Bundle(provenance)),
                ..
            } => Some(BundleInstallRecord {
                sequence: Some(event.sequence),
                provenance: provenance.clone(),
            }),
            _ => None,
        }
    }

    let mut history = BundleInstallHistory {
        installs: Vec::new(),
        complete: true,
    };
    for entry in entries {
        match entry {
            JournalEntry::Committed { event } | JournalEntry::System { event } => {
                if let Some(record) = bundle_install(event) {
                    history.installs.push(record);
                }
            }
            JournalEntry::Checkpoint {
                sequence,
                provenance,
                admin_history,
                ..
            } => {
                history.installs = admin_history
                    .as_ref()
                    .map(|window| {
                        window
                            .events()
                            .iter()
                            .filter(|event| event.sequence <= *sequence)
                            .filter_map(bundle_install)
                            .collect()
                    })
                    .unwrap_or_default();
                history.complete = admin_history
                    .as_ref()
                    .is_some_and(crate::world::JournalAdminHistory::is_complete);
                if let Some(ModuleProvenance::Bundle(active)) = provenance {
                    let recorded = history
                        .installs
                        .last()
                        .is_some_and(|last| last.provenance.program == active.program);
                    if !recorded {
                        history.installs.push(BundleInstallRecord {
                            sequence: None,
                            provenance: active.clone(),
                        });
                    }
                }
            }
            _ => {}
        }
    }
    history
}

/// The bundle install history of the durable world in `dir` (#8546),
/// read from its journal without opening the world.
///
/// # Errors
///
/// The journal cannot be read or does not parse.
pub fn world_bundle_install_history(dir: &Path) -> Result<BundleInstallHistory> {
    Ok(bundle_install_history(&read_journal_entries(
        &dir.join("journal.jsonl"),
    )?))
}

/// Put `guest` under the hub's guest burn admission (#1067): the
/// burn budget the runtime configures, its per-account bound (the
/// bound applies to the shared budget itself; 0 = none, the budget's
/// own configuration point), and the account registry the serve path
/// installed, which the guest resolves its charge account against.
/// Every path that builds a sandboxed world program goes through
/// here, so a freshly installed program and the same program
/// restored on reopen are admitted alike (#19350).
#[cfg(feature = "sandbox-exec")]
pub(crate) fn admit_guest_under(
    guest: &mut crate::sandbox::WorldInstance,
    runtime: &crate::world_limits::RuntimeLimits,
) {
    let burn_budget =
        crate::guest_burn::GuestBurnBudget::shared_for(runtime.guest_burn_concurrency);
    if runtime.guest_burn_per_account_concurrency > 0 {
        burn_budget.set_account_bound(Some(runtime.guest_burn_per_account_concurrency));
    }
    guest.set_burn_budget(burn_budget);
    guest.set_account_registry(crate::account_charge::WorldAccountRegistry::shared());
}

#[derive(Debug, Default)]
struct EmptyProgram;
impl WorldProgram for EmptyProgram {}

/// Restore a program of either tier. A native module (an ELF worker) is
/// spawned from its stored file; a Wasm module runs in the sandbox. Both
/// start from the checkpoint snapshot when the journal has one.
async fn restore_program(
    modules: &ModuleDir,
    world_id: &str,
    spec: &crate::world::RestoredProgram,
    replay: &[crate::world::WorldEvent],
    runtime: crate::world_limits::RuntimeLimits,
) -> Result<(Box<dyn WorldProgram>, Vec<u8>)> {
    let modules = modules.clone();
    let world_id = world_id.to_owned();
    let spec = spec.clone();
    let replay = replay.to_vec();
    tokio::task::spawn_blocking(move || {
        let seed = spec.seed;
        let wasm = modules.load(&spec.module_hash)?;
        let mut program: Box<dyn WorldProgram> = if crate::world_native::is_native_module(&wasm) {
            let path = modules.path_of(&spec.module_hash)?;
            Box::new(crate::world_native::NativeProgram::new(
                &path,
                seed,
                runtime.native,
                spec.snapshot.as_deref(),
            )?)
        } else {
            #[cfg(feature = "sandbox-exec")]
            {
                let mut guest =
                    crate::sandbox::Sandbox::compile(&wasm, runtime.sandbox)?.instantiate(seed)?;
                // Charge this world's burns to its world id, against
                // the hub's configured burn budget (#1067). The
                // per-account bound and the admin account registry
                // ride along (#1067 per-account quotas): the bound
                // applies to the shared budget itself (0 = none, the
                // budget's own configuration point), and the guest
                // resolves its charge account against the registry
                // the serve path installed.
                guest.set_charge_key(world_id.clone());
                admit_guest_under(&mut guest, &runtime);
                if let Some(snapshot) = &spec.snapshot {
                    guest
                        .restore(snapshot.as_bytes())
                        .context("restore program from checkpoint")?;
                }
                Box::new(guest)
            }
            #[cfg(not(feature = "sandbox-exec"))]
            anyhow::bail!("wasm modules need a build with the `sandbox` feature");
        };
        for event in &replay {
            program
                .update(event)
                .with_context(|| format!("replay input {}", event.sequence))?;
        }
        Ok((program, wasm))
    })
    .await
    .context("program restore task")?
}

/// Signing domain of the world-journal admission carrier (P-WR-03,
/// issue #10192): the payload is the UTF-8 JSON encoding of one
/// [`JournalEntry`].
pub const WORLD_JOURNAL_DOMAIN: &str = "id/worlds/journal";

/// World journal append ingress routed through the fixed admission
/// pipeline (P-WR-03, issue #10192).
///
/// The carrier gate enforces domain separation and JSON decoding of
/// [`JournalEntry`] before any prepare hook runs or any replay-ledger
/// entry is written; the commit step appends the entry to the target
/// [`WorldJournal`] (such as [`FileJournal`]).
pub struct WorldJournalAdmission {
    pipeline: AdmissionPipeline,
}

impl fmt::Debug for WorldJournalAdmission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorldJournalAdmission")
            .finish_non_exhaustive()
    }
}

impl WorldJournalAdmission {
    /// Builds an admission adapter over a ready pipeline whose gate
    /// policy admits [`WORLD_JOURNAL_DOMAIN`].
    #[must_use]
    pub fn new(pipeline: AdmissionPipeline) -> Self {
        Self { pipeline }
    }

    /// Builds a durable adapter persisting its operation ledger at
    /// `dir/admission-ledger` and outbox journal at `dir/admission-outbox`.
    #[must_use]
    pub fn durable(
        dir: impl AsRef<Path>,
        gate: AdmissionGate,
        reauthorizer: Arc<dyn Reauthorizer>,
    ) -> Self {
        let dir = dir.as_ref();
        let pipeline = AdmissionPipeline::new(
            gate,
            reauthorizer,
            Arc::new(FileOperationLedger::new(dir.join("admission-ledger"))),
            Arc::new(FileOutboxJournal::new(dir.join("admission-outbox"))),
        );
        Self::new(pipeline)
    }

    /// The underlying pipeline, for hook registration and outbox retry.
    #[must_use]
    pub fn pipeline(&self) -> &AdmissionPipeline {
        &self.pipeline
    }

    /// Admits one signed [`JournalEntry`] carrier through the fixed
    /// pipeline and appends it to `journal` at commit time.
    ///
    /// # Errors
    ///
    /// Returns [`LifecycleRejection`] naming the stage that refused.
    pub fn admit_append<J: WorldJournal>(
        &self,
        journal: &mut J,
        operation_id: OperationId,
        envelope: &Envelope,
        context: &AdmissionContext,
    ) -> Result<WorldJournalAdmissionOutcome, LifecycleRejection> {
        let entry = check_journal_carrier(envelope)?;
        let outcome = self
            .pipeline
            .run(operation_id, envelope, context, |_commit| {
                journal
                    .append(&entry)
                    .map_err(|err| format!("world journal append failed: {err}"))
            })?;
        match outcome {
            PipelineOutcome::Committed {
                receipt,
                annotations,
                pending_outbox,
                follow_ups,
                policy_epoch,
            } => Ok(WorldJournalAdmissionOutcome::Committed {
                receipt,
                annotations,
                pending_outbox,
                follow_ups,
                policy_epoch,
                entry,
            }),
            PipelineOutcome::AlreadyCommitted { receipt } => {
                Ok(WorldJournalAdmissionOutcome::AlreadyCommitted { receipt })
            }
        }
    }
}

/// Outcome of one pipeline-backed world-journal append admission.
#[derive(Debug)]
pub enum WorldJournalAdmissionOutcome {
    /// The entry was appended to the journal in this run.
    Committed {
        /// The fixed-gate receipt.
        receipt: AdmissionReceipt,
        /// Prepare-phase annotations in deterministic hook order.
        annotations: Vec<Annotation>,
        /// Outbox hooks whose delivery is pending retry.
        pending_outbox: Vec<HookId>,
        /// Follow-up operations requested by hooks during this run.
        follow_ups: Vec<QueuedOperation>,
        /// The policy epoch reauthorization judged at commit.
        policy_epoch: u64,
        /// The decoded journal entry that was appended.
        entry: JournalEntry,
    },
    /// The operation was already committed earlier; no hook ran and
    /// nothing was appended again.
    AlreadyCommitted {
        /// The original admission's receipt.
        receipt: AdmissionReceipt,
    },
}

fn check_journal_carrier(envelope: &Envelope) -> Result<JournalEntry, LifecycleRejection> {
    if envelope.body.domain != WORLD_JOURNAL_DOMAIN {
        return Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(
            EnvelopeError::Field {
                field: "domain",
                problem: "is not the world-journal carrier domain",
            },
        )));
    }
    serde_json::from_slice::<JournalEntry>(&envelope.payload).map_err(|_| {
        LifecycleRejection::Gate(AdmissionRejection::Malformed(EnvelopeError::Field {
            field: "payload",
            problem: "is not a decodable world JournalEntry JSON payload",
        }))
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    };

    use tempfile::TempDir;

    #[cfg(feature = "sandbox-exec")]
    use super::template::{
        remove_template_gaps, remove_template_gaps_with_dir_sync, write_template_gaps,
        write_template_gaps_with_dir_sync,
    };
    use super::*;
    use crate::world::{Authority, CapabilityBounds, FileScope, Isolation, WorldScopes};
    use crate::world_limits::RuntimeLimits;
    use id_core::boundary::EnforcementPoint;
    use id_core::boundary_surfaces::FrameworkOutcome;
    use id_directory::directory::BoundaryGate;

    // #8728: the journal scan reports a malformed complete line
    // without reading the rest of the journal. The oracle is a
    // counting reader under a small-buffer BufReader: a scan that
    // drained the remainder (the old read_to_end) would serve every
    // byte of the tail; the bounded scan serves at most one buffer
    // past the malformed line.
    struct CountingRead {
        inner: std::io::Cursor<Vec<u8>>,
        served: usize,
    }

    impl std::io::Read for CountingRead {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = self.inner.read(buf)?;
            self.served += n;
            Ok(n)
        }
    }

    fn journal_line(entry: &JournalEntry) -> Vec<u8> {
        let mut line = serde_json::to_vec(entry).unwrap();
        line.push(b'\n');
        line
    }

    fn fork_fixture(root: &Path) -> (PathBuf, PathBuf, ForkSpec) {
        let src = root.join("src");
        std::fs::create_dir_all(src.join("modules")).unwrap();
        drop(FileJournal::open(&src.join("journal.jsonl"), "src-world").unwrap());
        std::fs::write(
            src.join("modules").join(format!("{}.wasm", "a".repeat(64))),
            b"wasm-bytes",
        )
        .unwrap();
        let dst = root.join("nested").join("dst");
        let spec = ForkSpec {
            from_world_id: "src-world".to_owned(),
            to_world_id: "dst-world".to_owned(),
            template: false,
        };
        (src, dst, spec)
    }

    // #16140 oracle: a fork reported as done is complete on disk — the
    // destination journal carries the new header plus the Forked
    // provenance entry, and the module copy is byte-identical.
    #[test]
    fn fork_world_copies_the_journal_and_modules_under_the_new_id() {
        let root = TempDir::new().unwrap();
        let (src, dst, spec) = fork_fixture(root.path());
        fork_world(&src, &dst, &spec).unwrap();
        let entries = read_journal_entries(&dst.join("journal.jsonl")).unwrap();
        assert!(matches!(
            entries.first(),
            Some(JournalEntry::Created { world_id, .. }) if world_id == "dst-world"
        ));
        assert!(matches!(
            entries.last(),
            Some(JournalEntry::Forked { from_world_id, .. }) if from_world_id == "src-world"
        ));
        let copied =
            std::fs::read(dst.join("modules").join(format!("{}.wasm", "a".repeat(64)))).unwrap();
        assert_eq!(copied, b"wasm-bytes");
    }

    // #16140 oracle: a directory-sync failure is fatal, not a successful
    // fork — `fork_world` must propagate it instead of returning `Ok`
    // for a destination a crash could lose.
    #[test]
    fn fork_world_propagates_a_directory_sync_failure() {
        let root = TempDir::new().unwrap();
        let (src, dst, spec) = fork_fixture(root.path());
        let failing_sync =
            |_: &Path| -> Result<()> { Err(anyhow::anyhow!("injected directory sync failure")) };
        let error = fork_world_with_dir_sync(&src, &dst, &spec, &failing_sync).unwrap_err();
        assert!(
            format!("{error:#}").contains("injected directory sync failure"),
            "unexpected error: {error:#}"
        );
    }

    // #16274 oracle: a template-gaps write reported as done installs
    // the exact bytes under the final name and leaves no staging file.
    #[cfg(feature = "sandbox-exec")]
    #[test]
    fn template_gaps_write_installs_exact_bytes_and_leaves_no_staging_file() {
        let root = TempDir::new().unwrap();
        let path = root.path().join(TEMPLATE_GAPS_FILE);
        write_template_gaps(&path, b"[\"gap\"]\n").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"[\"gap\"]\n");
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
        // A replace over an existing file is the same durable path.
        write_template_gaps(&path, b"[]\n").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"[]\n");
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
    }

    // #16274 oracle: a post-rename directory-sync failure is fatal,
    // not a successful gaps write — the caller must not be told the
    // resumable record is durable when a crash can lose the rename.
    #[cfg(feature = "sandbox-exec")]
    #[test]
    fn template_gaps_write_propagates_a_directory_sync_failure() {
        let root = TempDir::new().unwrap();
        let path = root.path().join(TEMPLATE_GAPS_FILE);
        let failing_sync =
            |_: &Path| -> Result<()> { Err(anyhow::anyhow!("injected directory sync failure")) };
        let error = write_template_gaps_with_dir_sync(&path, b"[]\n", &failing_sync).unwrap_err();
        assert!(
            format!("{error:#}").contains("injected directory sync failure"),
            "unexpected error: {error:#}"
        );
    }

    // #16274 oracle: removing the gaps file syncs the parent, and a
    // sync failure there is likewise reported instead of success.
    #[cfg(feature = "sandbox-exec")]
    #[test]
    fn template_gaps_remove_propagates_a_directory_sync_failure() {
        let root = TempDir::new().unwrap();
        let path = root.path().join(TEMPLATE_GAPS_FILE);
        std::fs::write(&path, b"[]\n").unwrap();
        remove_template_gaps(&path).unwrap();
        assert!(!path.exists());
        std::fs::write(&path, b"[]\n").unwrap();
        let failing_sync =
            |_: &Path| -> Result<()> { Err(anyhow::anyhow!("injected directory sync failure")) };
        let error = remove_template_gaps_with_dir_sync(&path, &failing_sync).unwrap_err();
        assert!(
            format!("{error:#}").contains("injected directory sync failure"),
            "unexpected error: {error:#}"
        );
    }

    #[cfg(feature = "sandbox-exec")]
    mod from_template {
        use super::*;
        use crate::program_bundle::{ProgramBundle, ProgramSpec, export};
        use crate::world_template::{
            RoleDefinition, TemplateImport, TemplateSource, export_template, import_template,
        };
        use ed25519_dalek::SigningKey;
        use std::collections::BTreeMap;

        fn counter(author: &SigningKey) -> ProgramBundle {
            let wasm = include_bytes!("../../../examples/roc-counter/counter.wasm").to_vec();
            export(
                wasm,
                ProgramSpec {
                    name: "counter",
                    version: 1,
                    licence: None,
                    description: None,
                    categories: &[],
                    http_fetch_sources: &[],
                    level: None,
                },
                author,
            )
            .unwrap()
        }

        fn template_import(
            bundle: &ProgramBundle,
            state: &[(&str, &str)],
            held: &[ProgramBundle],
        ) -> TemplateImport {
            let source = TemplateSource {
                programs: vec![bundle.identity()],
                roles: Vec::new(),
                credentials: Vec::new(),
                per_user_data: Vec::new(),
                grants: Vec::new(),
                state: state
                    .iter()
                    .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
                    .collect(),
            };
            import_template(&export_template(&source).unwrap(), "copy", held).unwrap()
        }

        #[tokio::test]
        async fn a_template_world_starts_with_its_state_and_installs_the_held_bundle() {
            // Oracle: exporting the new world again yields the template's
            // own program reference and state, so the install recorded
            // the bundle's identity and the state survived the install.
            let author = SigningKey::from_bytes(&[51; 32]);
            let bundle = counter(&author);
            let mut import =
                template_import(&bundle, &[("layout", "1")], std::slice::from_ref(&bundle));
            import.roles.push(RoleDefinition {
                name: "editor".to_owned(),
                description: "Can edit shared notes".to_owned(),
            });
            let dir = TempDir::new().unwrap();
            let world = create_world_from_template(
                dir.path(),
                &import,
                vec![author.verifying_key().to_bytes()],
                5,
            )
            .await
            .unwrap();
            assert_eq!(world.installed, vec![bundle.identity().content_hash]);
            assert!(world.gaps.is_empty());
            assert!(!dir.path().join(TEMPLATE_GAPS_FILE).exists());

            let again = template_source_from_dir(dir.path(), &["layout".to_owned()]).unwrap();
            assert_eq!(again.programs, vec![bundle.identity()]);
            assert_eq!(
                again
                    .roles
                    .iter()
                    .map(|role| &role.definition)
                    .collect::<Vec<_>>(),
                vec![&RoleDefinition {
                    name: "editor".to_owned(),
                    description: "Can edit shared notes".to_owned(),
                }]
            );
            assert_eq!(
                again.state,
                BTreeMap::from([("layout".to_owned(), "1".to_owned())])
            );
        }

        #[tokio::test]
        async fn an_unheld_reference_creates_the_world_with_the_gap_recorded() {
            let bundle = counter(&SigningKey::from_bytes(&[52; 32]));
            let import = template_import(&bundle, &[("layout", "1")], &[]);
            let dir = TempDir::new().unwrap();
            let world = create_world_from_template(dir.path(), &import, Vec::new(), 5)
                .await
                .unwrap();
            assert!(world.installed.is_empty());
            assert_eq!(world.gaps, vec![bundle.identity()]);
            let recorded: Vec<crate::program_bundle::ProgramIdentity> = serde_json::from_slice(
                &std::fs::read(dir.path().join(TEMPLATE_GAPS_FILE)).unwrap(),
            )
            .unwrap();
            assert_eq!(recorded, vec![bundle.identity()]);
            let again = template_source_from_dir(dir.path(), &["layout".to_owned()]).unwrap();
            assert!(again.programs.is_empty());
        }

        #[tokio::test]
        async fn a_refused_create_leaves_the_directory_as_it_found_it() {
            let author = SigningKey::from_bytes(&[53; 32]);
            let stranger = SigningKey::from_bytes(&[54; 32]);
            let bundle = counter(&author);
            let held = std::slice::from_ref(&bundle);
            let cases = [
                // The trust list governs whose bundles install.
                (
                    template_import(&bundle, &[], held),
                    vec![stranger.verifying_key().to_bytes()],
                ),
                // State the world store would refuse to hold.
                (
                    template_import(&bundle, &[("layout", "{")], held),
                    Vec::new(),
                ),
            ];
            for (import, trusted) in cases {
                let dir = TempDir::new().unwrap();
                assert!(
                    create_world_from_template(dir.path(), &import, trusted, 5)
                        .await
                        .is_err()
                );
                assert!(dir.path().is_dir());
                assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
            }

            let absent = TempDir::new().unwrap();
            let target = absent.path().join("new-world");
            let import = template_import(&bundle, &[("layout", "{")], held);
            assert!(
                create_world_from_template(&target, &import, Vec::new(), 5)
                    .await
                    .is_err()
            );
            assert!(!target.exists());
        }

        #[tokio::test]
        async fn a_non_empty_directory_or_a_second_program_is_refused() {
            let bundle = counter(&SigningKey::from_bytes(&[55; 32]));
            let dir = TempDir::new().unwrap();
            std::fs::write(dir.path().join("mine"), b"x").unwrap();
            let import = template_import(&bundle, &[], &[]);
            assert!(
                create_world_from_template(dir.path(), &import, Vec::new(), 5)
                    .await
                    .is_err()
            );
            assert_eq!(std::fs::read(dir.path().join("mine")).unwrap(), b"x");

            let mut two = import.clone();
            two.gaps.push(bundle.identity());
            let empty = TempDir::new().unwrap();
            let error = create_world_from_template(empty.path(), &two, Vec::new(), 5)
                .await
                .unwrap_err();
            assert!(error.to_string().contains("one program"), "{error:#}");
            assert_eq!(std::fs::read_dir(empty.path()).unwrap().count(), 0);
        }

        #[tokio::test]
        async fn a_recorded_gap_resumes_once_the_bundle_is_held() {
            let author = SigningKey::from_bytes(&[56; 32]);
            let bundle = counter(&author);
            let import = template_import(&bundle, &[("layout", "1")], &[]);
            let dir = TempDir::new().unwrap();
            create_world_from_template(dir.path(), &import, Vec::new(), 5)
                .await
                .unwrap();
            let gaps_file = dir.path().join(TEMPLATE_GAPS_FILE);
            let recorded = std::fs::read(&gaps_file).unwrap();

            // Nothing held yet: the gap stays as it was.
            let nothing = resume_template_world(dir.path(), &[], Vec::new(), 5)
                .await
                .unwrap();
            assert!(nothing.installed.is_empty());
            assert_eq!(nothing.gaps, vec![bundle.identity()]);
            assert_eq!(std::fs::read(&gaps_file).unwrap(), recorded);

            // The same version under other content is a violation, not a fill.
            let impostor = export(
                b"not the counter".to_vec(),
                ProgramSpec {
                    name: "counter",
                    version: 1,
                    licence: None,
                    description: None,
                    categories: &[],
                    http_fetch_sources: &[],
                    level: None,
                },
                &author,
            )
            .unwrap();
            assert!(
                resume_template_world(dir.path(), &[impostor], Vec::new(), 5)
                    .await
                    .is_err()
            );
            assert_eq!(std::fs::read(&gaps_file).unwrap(), recorded);

            let resumed = resume_template_world(
                dir.path(),
                std::slice::from_ref(&bundle),
                vec![author.verifying_key().to_bytes()],
                5,
            )
            .await
            .unwrap();
            assert_eq!(resumed.installed, vec![bundle.identity().content_hash]);
            assert!(resumed.gaps.is_empty());
            assert!(!gaps_file.exists());
            let again = template_source_from_dir(dir.path(), &["layout".to_owned()]).unwrap();
            assert_eq!(again.programs, vec![bundle.identity()]);

            // With the gap filled there is nothing left to resume.
            assert!(
                resume_template_world(dir.path(), std::slice::from_ref(&bundle), Vec::new(), 5)
                    .await
                    .is_err()
            );
        }

        /// #8282 acceptance: export world W, import it as W', and W' has
        /// the same program (hash-verified on install), the template
        /// state and its own identity, and none of W's people or grants.
        #[tokio::test]
        async fn a_world_round_trips_through_a_template_without_its_people() {
            use crate::world_limits::RuntimeLimits;
            use iroh_blobs::store::mem::MemStore;

            let author = SigningKey::from_bytes(&[57; 32]);
            let bundle = counter(&author);
            let role_definitions = vec![
                crate::world_template::RoleDefinition {
                    name: "editor".to_owned(),
                    description: "Can edit shared notes".to_owned(),
                },
                crate::world_template::RoleDefinition {
                    name: "reader".to_owned(),
                    description: "Can read shared notes".to_owned(),
                },
            ];
            let source_dir = TempDir::new().unwrap();
            {
                let (mut journal, _) =
                    FileJournal::open(&source_dir.path().join("journal.jsonl"), "w").unwrap();
                for entry in [
                    JournalEntry::TemplateRolesSet {
                        roles: role_definitions.clone(),
                    },
                    JournalEntry::KvSet {
                        key: "layout".to_owned(),
                        value: "1".to_owned(),
                    },
                    JournalEntry::KvSet {
                        key: "scratch".to_owned(),
                        value: "2".to_owned(),
                    },
                    JournalEntry::PortalGrantSet {
                        peer: "north".to_owned(),
                        granted: true,
                    },
                ] {
                    journal.append(&entry).unwrap();
                }
            }
            let blobs: iroh_blobs::api::Store = MemStore::new().into();
            let (service, _) = open_world(
                source_dir.path(),
                "w",
                WorldLimits::default(),
                RuntimeLimits::default(),
                move |handle| {
                    WorldService::new(handle, Some("admin".to_owned())).with_blob_store(blobs)
                },
            )
            .await
            .unwrap();
            service
                .install_bundle(Some("admin"), &bundle.to_bytes(), 3)
                .await
                .unwrap();
            for name in ["alice", "bob"] {
                service
                    .world()
                    .issue(name, WorldScopes::GUEST)
                    .await
                    .unwrap();
            }
            drop(service);

            let source =
                template_source_from_dir(source_dir.path(), &["layout".to_owned()]).unwrap();
            // The source's role definitions project into the template
            // source with no membership attached (#8282 slice, #18323).
            let projected: Vec<&crate::world_template::RoleDefinition> =
                source.roles.iter().map(|role| &role.definition).collect();
            assert_eq!(projected, role_definitions.iter().collect::<Vec<_>>());
            assert!(source.roles.iter().all(|role| role.members.is_empty()));
            let template = export_template(&source).unwrap();
            assert_eq!(template.manifest.roles, role_definitions);
            for stripped in ["credentials:2", "grants:1"] {
                assert!(
                    template
                        .manifest
                        .stripped
                        .iter()
                        .any(|entry| entry == stripped),
                    "{stripped} missing from {:?}",
                    template.manifest.stripped
                );
            }

            let import =
                import_template(&template, "w-prime", std::slice::from_ref(&bundle)).unwrap();
            let copy_dir = TempDir::new().unwrap();
            create_world_from_template(copy_dir.path(), &import, Vec::new(), 3)
                .await
                .unwrap();

            let entries = read_journal_entries(&copy_dir.path().join("journal.jsonl")).unwrap();
            assert!(matches!(
                entries.first(),
                Some(JournalEntry::Created { world_id, .. }) if world_id == "w-prime"
            ));
            assert!(
                !entries
                    .iter()
                    .any(|entry| matches!(entry, JournalEntry::Issued { .. })),
                "the copy holds no capability of the source's people"
            );
            let text = std::fs::read_to_string(copy_dir.path().join("journal.jsonl")).unwrap();
            for leaked in ["alice", "bob", "north", "scratch"] {
                assert!(!text.contains(leaked), "{leaked} reached the copy");
            }
            let copy = template_source_from_dir(copy_dir.path(), &["layout".to_owned()]).unwrap();
            assert_eq!(copy.programs, source.programs);
            assert_eq!(copy.state, source.state);
            assert!(copy.credentials.is_empty() && copy.grants.is_empty());
            // The created world holds the same role definitions, empty
            // of members: the durable round-trip carries roles end to
            // end (#8282 acceptance, #18323).
            let copy_roles: Vec<&crate::world_template::RoleDefinition> =
                copy.roles.iter().map(|role| &role.definition).collect();
            assert_eq!(copy_roles, role_definitions.iter().collect::<Vec<_>>());
            assert!(copy.roles.iter().all(|role| role.members.is_empty()));
        }
    }

    #[test]
    fn a_world_on_disk_projects_its_kept_state_into_a_template_source() {
        // Oracle: the store reads the journal as fork does, a torn
        // final entry included, and only the named kv keys come along.
        let dir = TempDir::new().unwrap();
        let mut bytes = Vec::new();
        for entry in [
            JournalEntry::Created {
                world_id: "w".to_owned(),
                version: JOURNAL_VERSION,
            },
            JournalEntry::KvSet {
                key: "layout".to_owned(),
                value: "1".to_owned(),
            },
            JournalEntry::KvSet {
                key: "scratch".to_owned(),
                value: "2".to_owned(),
            },
        ] {
            bytes.extend(journal_line(&entry));
        }
        bytes.extend_from_slice(b"{torn");
        std::fs::write(dir.path().join("journal.jsonl"), bytes).unwrap();

        let source = template_source_from_dir(dir.path(), &["layout".to_owned()]).unwrap();
        assert!(source.programs.is_empty());
        assert_eq!(
            source.state.into_iter().collect::<Vec<_>>(),
            vec![("layout".to_owned(), "1".to_owned())]
        );
        assert!(template_source_from_dir(dir.path(), &["absent".to_owned()]).is_err());
    }

    #[test]
    fn partition_fence_unscoped_open_refuses_before_tail_repair() {
        // Oracle: an assigned journal is inaccessible without trusted partition
        // context, and refusal preserves even an unacknowledged torn tail.
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        drop(FileJournal::open(&path, "w").unwrap());
        std::fs::write(
            dir.path().join("journal.jsonl.partition.json"),
            br#"{"version":1,"world_id":"w","jurisdiction":"eu"}"#,
        )
        .unwrap();
        OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(b"{torn")
            .unwrap();
        let before = std::fs::read(&path).unwrap();
        assert!(FileJournal::open(&path, "w").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    #[test]
    fn partition_fence_matching_reopen_can_append_foreign_cannot() {
        // Oracle: the creation binding survives handle drops and only that
        // partition can acquire an append-capable journal.
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        let (mut journal, _) =
            FileJournal::open_in_partition(&path, "w", "eu", JournalAckMode::Sync).unwrap();
        journal
            .append(&JournalEntry::CapsGranted {
                granted: vec!["a".into()],
            })
            .unwrap();
        drop(journal);
        let before = std::fs::read(&path).unwrap();
        for world_id in ["w", "other"] {
            assert!(
                FileJournal::open_in_partition(&path, world_id, "us", JournalAckMode::Sync)
                    .is_err()
            );
        }
        assert!(
            FileJournal::open_in_partition(&path, "other", "eu", JournalAckMode::Sync).is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let (mut journal, entries) =
            FileJournal::open_in_partition(&path, "w", "eu", JournalAckMode::Sync).unwrap();
        assert_eq!(entries.len(), 2);
        journal.compact(&entries).unwrap();
        journal
            .append(&JournalEntry::CapsGranted {
                granted: vec!["b".into()],
            })
            .unwrap();
        drop(journal);
        let (_, entries) =
            FileJournal::open_in_partition(&path, "w", "eu", JournalAckMode::Sync).unwrap();
        assert_eq!(entries.len(), 3);
    }

    #[test]
    fn partition_fence_never_adopts_legacy_or_creates_for_invalid_context() {
        // Oracle: explicit local/unassigned history is never relabelled; bad
        // trusted context refuses before any directory or journal side effect.
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        drop(FileJournal::open(&path, "w").unwrap());
        let before = std::fs::read(&path).unwrap();
        assert!(FileJournal::open_in_partition(&path, "w", "eu", JournalAckMode::Sync).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert!(!dir.path().join("journal.jsonl.partition.json").exists());
        FileJournal::open(&path, "w").unwrap();
        let absent = dir.path().join("absent/journal.jsonl");
        for invalid in ["", "EU", "../eu", "eu/us"] {
            assert!(
                FileJournal::open_in_partition(&absent, "w", invalid, JournalAckMode::Sync)
                    .is_err()
            );
        }
        assert!(!absent.parent().unwrap().exists());
    }

    #[test]
    fn partition_fence_malformed_metadata_denies_without_repair() {
        // Oracle: corrupt/unknown-version bindings never downgrade to local.
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        drop(FileJournal::open_in_partition(&path, "w", "eu", JournalAckMode::Sync).unwrap());
        let before = std::fs::read(&path).unwrap();
        for corrupt in ["{", r#"{"version":2,"world_id":"w","jurisdiction":"eu"}"#] {
            std::fs::write(dir.path().join("journal.jsonl.partition.json"), corrupt).unwrap();
            assert!(FileJournal::open(&path, "w").is_err());
            assert!(
                FileJournal::open_in_partition(&path, "w", "eu", JournalAckMode::Sync).is_err()
            );
            assert_eq!(std::fs::read(&path).unwrap(), before);
        }
    }

    #[tokio::test]
    async fn partition_fence_production_world_open_cannot_bypass_binding() {
        // Oracle: the production service opener inherits the same fence and
        // never reaches restoration/directory/outbox creation for a scoped world.
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        drop(FileJournal::open_in_partition(&path, "w", "eu", JournalAckMode::Sync).unwrap());
        let result = open_world(
            dir.path(),
            "w",
            WorldLimits::default(),
            RuntimeLimits::default(),
            |handle| WorldService::new(handle, None),
        )
        .await;
        assert!(result.is_err());
        assert!(!dir.path().join("directory.jsonl").exists());
        assert!(!dir.path().join("outbox.jsonl").exists());
    }

    #[tokio::test]
    async fn partition_scoped_world_open_binds_and_refuses_other_scopes() {
        // Oracle: a world created through the scoped opener is bound to its
        // partition, reopens there, and every other scope (another partition
        // or the unscoped opener) is refused before directory/outbox files
        // are created.
        let dir = TempDir::new().unwrap();
        let open = |jurisdiction: &'static str| {
            open_world_in_partition(
                dir.path(),
                "w",
                jurisdiction,
                WorldLimits::default(),
                RuntimeLimits::default(),
                None,
                |handle| WorldService::new(handle, None),
            )
        };
        let (service, _) = open("eu").await.unwrap();
        service.world().shutdown().await.unwrap();
        drop(service);
        assert!(world_bound_to_partition(dir.path(), "w", "eu"));
        assert!(!world_bound_to_partition(dir.path(), "w", "us"));
        assert!(!world_bound_to_partition(dir.path(), "other", "eu"));
        assert!(open("us").await.is_err());
        assert!(
            open_world(
                dir.path(),
                "w",
                WorldLimits::default(),
                RuntimeLimits::default(),
                |handle| WorldService::new(handle, None),
            )
            .await
            .is_err()
        );
        let (service, _) = open("eu").await.unwrap();
        service.world().shutdown().await.unwrap();

        let fresh = TempDir::new().unwrap();
        assert!(
            open_world_in_partition(
                fresh.path(),
                "w",
                "EU",
                WorldLimits::default(),
                RuntimeLimits::default(),
                None,
                |handle| WorldService::new(handle, None),
            )
            .await
            .is_err()
        );
        assert!(!fresh.path().join("directory.jsonl").exists());
        assert!(!fresh.path().join("journal.jsonl").exists());
    }

    #[tokio::test]
    async fn partition_scoped_world_open_never_adopts_a_legacy_world() {
        // Oracle: an unassigned local world is invisible to a partition and
        // is not relabelled by a scoped open; it still opens unscoped.
        let dir = TempDir::new().unwrap();
        let (service, _) = open_world(
            dir.path(),
            "w",
            WorldLimits::default(),
            RuntimeLimits::default(),
            |handle| WorldService::new(handle, None),
        )
        .await
        .unwrap();
        service.world().shutdown().await.unwrap();
        drop(service);
        assert!(!world_bound_to_partition(dir.path(), "w", "eu"));
        assert!(
            open_world_in_partition(
                dir.path(),
                "w",
                "eu",
                WorldLimits::default(),
                RuntimeLimits::default(),
                None,
                |handle| WorldService::new(handle, None),
            )
            .await
            .is_err()
        );
        assert!(!dir.path().join("journal.jsonl.partition.json").exists());
        let (service, _) = open_world(
            dir.path(),
            "w",
            WorldLimits::default(),
            RuntimeLimits::default(),
            |handle| WorldService::new(handle, None),
        )
        .await
        .unwrap();
        service.world().shutdown().await.unwrap();
    }

    #[test]
    fn partition_visibility_treats_bad_bindings_as_absent() {
        // Oracle: discovery never reveals a world through a malformed,
        // aliased or missing binding; only an exact v1 record is visible.
        let dir = TempDir::new().unwrap();
        assert!(!world_bound_to_partition(dir.path(), "w", "eu"));
        let path = dir.path().join("journal.jsonl");
        drop(FileJournal::open_in_partition(&path, "w", "eu", JournalAckMode::Sync).unwrap());
        assert!(world_bound_to_partition(dir.path(), "w", "eu"));
        let sidecar = dir.path().join("journal.jsonl.partition.json");
        for corrupt in [
            "{",
            r#"{"version":2,"world_id":"w","jurisdiction":"eu"}"#,
            r#"{"version":1,"world_id":"w","jurisdiction":"eu","extra":1}"#,
        ] {
            std::fs::write(&sidecar, corrupt).unwrap();
            assert!(!world_bound_to_partition(dir.path(), "w", "eu"));
        }
        std::fs::write(
            &sidecar,
            br#"{"version":1,"world_id":"w","jurisdiction":"eu"}"#,
        )
        .unwrap();
        assert!(world_bound_to_partition(dir.path(), "w", "eu"));
        std::fs::remove_file(&path).unwrap();
        assert!(!world_bound_to_partition(dir.path(), "w", "eu"));
        #[cfg(unix)]
        {
            let real = TempDir::new().unwrap();
            let real_path = real.path().join("journal.jsonl");
            drop(
                FileJournal::open_in_partition(&real_path, "w", "eu", JournalAckMode::Sync)
                    .unwrap(),
            );
            std::os::unix::fs::symlink(&real_path, &path).unwrap();
            assert!(!world_bound_to_partition(dir.path(), "w", "eu"));
        }
    }

    #[test]
    fn partition_fence_concurrent_creation_has_one_binding() {
        // Oracle: exactly one of two competing first jurisdiction assignments
        // succeeds; the other cannot replace it, even after the lock is freed.
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let tasks: Vec<_> = ["eu", "us"]
            .into_iter()
            .map(|jurisdiction| {
                let path = path.clone();
                let barrier = std::sync::Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    (
                        jurisdiction,
                        FileJournal::open_in_partition(
                            &path,
                            "w",
                            jurisdiction,
                            JournalAckMode::Sync,
                        )
                        .is_ok(),
                    )
                })
            })
            .collect();
        let results: Vec<_> = tasks.into_iter().map(|task| task.join().unwrap()).collect();
        assert_eq!(results.iter().filter(|(_, opened)| *opened).count(), 1);
        for (jurisdiction, won) in results {
            assert_eq!(
                FileJournal::open_in_partition(&path, "w", jurisdiction, JournalAckMode::Sync)
                    .is_ok(),
                won
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn partition_fence_symlinks_are_not_authority() {
        // Oracle: a symlink cannot supply a trusted creation record or make a
        // scoped open create/mutate a journal through an alias.
        let dir = TempDir::new().unwrap();
        let outside = dir.path().join("outside");
        std::fs::write(
            &outside,
            br#"{"version":1,"world_id":"w","jurisdiction":"eu"}"#,
        )
        .unwrap();
        let path = dir.path().join("journal.jsonl");
        std::os::unix::fs::symlink(&outside, dir.path().join("journal.jsonl.partition.json"))
            .unwrap();
        assert!(FileJournal::open_in_partition(&path, "w", "eu", JournalAckMode::Sync).is_err());
        assert!(!path.exists());
        let alias = dir.path().join("alias.jsonl");
        std::os::unix::fs::symlink(&outside, &alias).unwrap();
        let before = std::fs::read(&outside).unwrap();
        assert!(FileJournal::open_in_partition(&alias, "w", "eu", JournalAckMode::Sync).is_err());
        assert_eq!(std::fs::read(&outside).unwrap(), before);

        let assigned = dir.path().join("assigned.jsonl");
        drop(FileJournal::open_in_partition(&assigned, "w", "eu", JournalAckMode::Sync).unwrap());
        OpenOptions::new()
            .append(true)
            .open(&assigned)
            .unwrap()
            .write_all(b"{torn")
            .unwrap();
        let before = std::fs::read(&assigned).unwrap();
        let unscoped_alias = dir.path().join("unscoped.jsonl");
        std::os::unix::fs::symlink(&assigned, &unscoped_alias).unwrap();
        assert!(FileJournal::open(&unscoped_alias, "w").is_err());
        let hard_alias = dir.path().join("hard.jsonl");
        std::fs::hard_link(&assigned, &hard_alias).unwrap();
        assert!(FileJournal::open(&hard_alias, "w").is_err());
        assert_eq!(std::fs::read(&assigned).unwrap(), before);
    }

    #[test]
    fn partition_fence_bare_relative_path() {
        // Oracle: relative and absolute journal paths have identical creation
        // semantics. A subprocess avoids changing the other tests' cwd.
        const CHILD: &str = "ID_PARTITION_RELATIVE_TEST";
        if std::env::var_os(CHILD).is_some() {
            drop(
                FileJournal::open_in_partition(
                    Path::new("journal.jsonl"),
                    "w",
                    "eu",
                    JournalAckMode::Sync,
                )
                .unwrap(),
            );
            FileJournal::open_in_partition(
                Path::new("journal.jsonl"),
                "w",
                "eu",
                JournalAckMode::Sync,
            )
            .unwrap();
            return;
        }
        let dir = TempDir::new().unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "world_store::tests::partition_fence_bare_relative_path",
            ])
            .env(CHILD, "1")
            .current_dir(dir.path())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(dir.path().join("journal.jsonl").exists());
    }

    proptest::proptest! {
        #[test]
        fn partition_fence_binding_is_immutable(home in "[a-z]{1,8}", foreign in "[a-z]{1,8}") {
            // Oracle: immutable binding invariant for every distinct label pair.
            proptest::prop_assume!(home != foreign);
            let dir = TempDir::new().unwrap();
            let path = dir.path().join("journal.jsonl");
            drop(FileJournal::open_in_partition(&path, "w", &home, JournalAckMode::Sync).unwrap());
            let metadata = dir.path().join("journal.jsonl.partition.json");
            let before = std::fs::read(&metadata).unwrap();
            proptest::prop_assert!(FileJournal::open_in_partition(&path, "w", &foreign, JournalAckMode::Sync).is_err());
            proptest::prop_assert!(FileJournal::open(&path, "w").is_err());
            proptest::prop_assert_eq!(std::fs::read(&metadata).unwrap(), before);
            proptest::prop_assert!(FileJournal::open_in_partition(&path, "w", &home, JournalAckMode::Sync).is_ok());
        }
    }

    #[test]
    fn journal_rejects_a_second_live_handle_and_reopens_after_drop() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        let (journal, _) = FileJournal::open(&path, "w").unwrap();

        let error = FileJournal::open(&path, "w")
            .expect_err("a second handle must not own the same journal");
        let message = format!("{error:#}");
        assert!(message.contains(&path.display().to_string()), "{message}");
        assert!(message.contains("already open"), "{message}");

        drop(journal);
        FileJournal::open(&path, "w").expect("the lock is released when the handle drops");
    }

    // #8239 group commit: a batch lands every entry in order, readable
    // back exactly, after the one concatenated write + sync.
    #[test]
    fn journal_append_batch_lands_every_entry_in_order() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        let batch: Vec<JournalEntry> = ["a", "b", "c"]
            .iter()
            .map(|name| JournalEntry::CapsGranted {
                granted: vec![(*name).to_owned()],
            })
            .collect();
        {
            let (mut journal, entries) = FileJournal::open(&path, "w").unwrap();
            assert_eq!(entries.len(), 1, "a fresh journal holds only its header");
            journal.append_batch(&batch).unwrap();
        }
        let entries = journal_entries(dir.path());
        assert_eq!(entries.len(), 1 + batch.len(), "{entries:?}");
        assert_eq!(&entries[1..], batch.as_slice());
    }

    // #8239: the byte cap is checked on the batch total before writing,
    // so a refused batch writes nothing - never a prefix of the batch.
    #[test]
    fn journal_append_batch_over_the_cap_writes_nothing() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        let (mut journal, _) = FileJournal::open_with_max_bytes(&path, "w", 512).unwrap();
        let batch: Vec<JournalEntry> = (0..8)
            .map(|n| JournalEntry::CapsGranted {
                granted: vec![format!("capability-number-{n}-with-a-long-name")],
            })
            .collect();
        let error = journal.append_batch(&batch).unwrap_err();
        assert!(error.to_string().contains("byte cap"), "{error:#}");
        drop(journal);
        let entries = journal_entries(dir.path());
        assert_eq!(
            entries.len(),
            1,
            "only the header survives a refused batch: {entries:?}"
        );
    }

    #[test]
    fn older_reader_refuses_new_header_before_decoding_or_mutating_journal() {
        // Oracle: an older reader's supported-version ceiling rejects the v2
        // header before decoding either a real ExecutionProfile entry or the
        // following malformed payload; the file remains byte-for-byte
        // unchanged. This drives FileJournal's actual open path with the old
        // reader's v1 ceiling.
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        let mut bytes = b"\n".to_vec();
        bytes.extend(journal_line(&JournalEntry::Created {
            world_id: "w".to_owned(),
            version: crate::world::JOURNAL_VERSION_EXECUTION_PROFILE,
        }));
        bytes.extend(journal_line(&JournalEntry::ExecutionProfile {
            profile: crate::world_limits::WorldExecutionProfile {
                wasm_fuel: Some(7),
                ..Default::default()
            },
        }));
        bytes.extend_from_slice(
            b"{\"entry\":\"execution_profile\",\"profile\":\"not-an-object\"}\n",
        );
        std::fs::write(&path, &bytes).unwrap();

        let error = FileJournal::open_impl(
            &path,
            "w",
            MAX_JOURNAL_BYTES,
            JournalAckMode::Sync,
            None,
            JOURNAL_VERSION,
        )
        .unwrap_err();
        assert!(
            format!("{error:#}").contains("unsupported world journal version 2"),
            "the header refusal must win over entry decoding: {error:#}"
        );
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }

    // #8239: a batch containing an entry that needs a header version bump
    // falls back to the per-entry path, whose bump semantics are unchanged.
    #[test]
    fn journal_append_batch_with_a_bump_entry_bumps_the_header() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        let profile = crate::world_limits::WorldExecutionProfile {
            wasm_fuel: Some(7),
            ..Default::default()
        };
        let (mut journal, _) = FileJournal::open(&path, "w").unwrap();
        journal
            .append_batch(&[
                JournalEntry::CapsGranted {
                    granted: vec!["chat".to_owned()],
                },
                JournalEntry::ExecutionProfile { profile },
            ])
            .unwrap();
        drop(journal);
        let entries = journal_entries(dir.path());
        assert_eq!(entries.len(), 3, "{entries:?}");
        assert!(matches!(
            entries[0],
            JournalEntry::Created {
                version: crate::world::JOURNAL_VERSION_EXECUTION_PROFILE,
                ..
            }
        ));
        assert!(matches!(entries[2], JournalEntry::ExecutionProfile { .. }));
    }

    // #557 (ack modes): the default journal is Sync, and its on-disk
    // image is byte-for-byte the pre-mode contract — the header and
    // each entry as one JSON line, every append synced before it
    // returns (unsynced_appends never leaves zero).
    #[test]
    fn journal_default_ack_mode_is_sync_and_writes_the_exact_old_bytes() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        let entries: Vec<JournalEntry> = (0..3)
            .map(|n| JournalEntry::CapsGranted {
                granted: vec![format!("cap-{n}")],
            })
            .collect();
        let mut expected = journal_line(&JournalEntry::Created {
            world_id: "w".to_owned(),
            version: JOURNAL_VERSION,
        });
        {
            let (mut journal, _) = FileJournal::open(&path, "w").unwrap();
            assert_eq!(journal.ack_mode(), JournalAckMode::Sync);
            assert_eq!(
                <FileJournal as WorldJournal>::ack_mode(&journal),
                JournalAckMode::Sync
            );
            assert_eq!(journal.unsynced_appends(), 0, "the header append syncs");
            for entry in &entries {
                journal.append(entry).unwrap();
                assert_eq!(
                    journal.unsynced_appends(),
                    0,
                    "a sync-mode append is durable when it returns"
                );
                expected.extend_from_slice(&journal_line(entry));
            }
        }
        assert_eq!(
            std::fs::read(&path).unwrap(),
            expected,
            "the default mode writes exactly the bytes the old code wrote"
        );
    }

    // #16131 (creation durability): a newly created journal filename is
    // durable before `open` reports success — the parent directory entry
    // (and any ancestor entries this open created) is synced after the
    // header append and before the successful return. This exercises the
    // full creation path through nested new directories, then proves the
    // returned journal replays.
    #[test]
    fn new_journal_creation_syncs_parent_dirs_before_success() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("a").join("b").join("journal.jsonl");
        let (mut journal, opened) = FileJournal::open(&path, "w").unwrap();
        assert!(
            matches!(
                opened.first(),
                Some(JournalEntry::Created { world_id, .. }) if world_id == "w"
            ),
            "creation writes the header before returning success"
        );
        let entry = JournalEntry::CapsGranted {
            granted: vec!["chat".to_owned()],
        };
        journal.append(&entry).unwrap();
        drop(journal);
        let (_journal, replayed) = FileJournal::open(&path, "w").unwrap();
        assert_eq!(replayed.len(), 2);
        assert_eq!(&replayed[1..], &[entry]);
    }

    // #16131 (creation durability): a directory-sync failure cannot report
    // success. Fault injection at the sync helper: a directory entry that
    // vanishes before its sync must surface as an error, never `Ok`.
    #[test]
    fn created_journal_dir_sync_failure_is_not_success() {
        let dir = TempDir::new().unwrap();
        let existing = dir.path().join("existing");
        std::fs::create_dir_all(&existing).unwrap();
        let missing_child = existing.join("vanished");
        let error = sync_created_journal_dirs(&missing_child, Some(dir.path()))
            .expect_err("syncing a missing directory must fail");
        let message = format!("{error:#}");
        assert!(
            message.contains("vanished"),
            "the failure names the unsyncable directory, got: {message}"
        );
    }

    // #16131 (creation durability): the ancestor snapshot stops the sync
    // walk before already-durable directories — pre-existing parents are
    // left alone while newly created ones sync innermost-first.
    #[test]
    fn created_journal_dir_sync_covers_only_new_dirs() {
        let dir = TempDir::new().unwrap();
        let parent = dir.path().join("new-parent");
        std::fs::create_dir_all(&parent).unwrap();
        sync_created_journal_dirs(&parent, Some(dir.path()))
            .expect("a created parent under a durable ancestor syncs cleanly");
        let ancestor = nearest_existing_ancestor(&parent.join("deeper").join("x"))
            .expect("ancestor probe reads metadata cleanly");
        assert_eq!(ancestor.as_deref(), Some(parent.as_path()));
    }
    // #557 (ack modes): WorldLimits carries the mode and defaults to
    // Sync, so every existing world keeps the old contract.
    #[test]
    fn world_limits_default_ack_mode_is_sync() {
        assert_eq!(
            WorldLimits::default().journal_ack_mode,
            JournalAckMode::Sync
        );
    }

    // #557 (ack modes): Async acknowledges after the write and before
    // any sync — the journal's own accounting shows the appends
    // uncovered — and an explicit sync point flushes them; everything
    // written replays on reopen, in order.
    #[test]
    fn journal_async_mode_acks_before_sync_and_sync_point_flushes() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        let entries: Vec<JournalEntry> = (0..3)
            .map(|n| JournalEntry::CapsGranted {
                granted: vec![format!("cap-{n}")],
            })
            .collect();
        {
            let (mut journal, _) =
                FileJournal::open_with_ack_mode(&path, "w", JournalAckMode::Async).unwrap();
            assert_eq!(journal.ack_mode(), JournalAckMode::Async);
            assert_eq!(
                journal.unsynced_appends(),
                1,
                "even the header waits for a sync point in async mode"
            );
            for entry in &entries {
                journal.append(entry).unwrap();
            }
            assert_eq!(
                journal.unsynced_appends(),
                1 + entries.len() as u64,
                "no append synced on the ack path"
            );
            // The bytes are written (a reopen would read them); they
            // are simply not durable yet.
            assert_eq!(journal_entries(dir.path()).len(), 1 + entries.len());
            <FileJournal as WorldJournal>::sync(&mut journal).unwrap();
            assert_eq!(journal.unsynced_appends(), 0, "the sync point flushes");
        }
        let (_journal, replayed) = FileJournal::open(&path, "w").unwrap();
        assert_eq!(&replayed[1..], entries.as_slice());
    }

    // #557 (ack modes): Batched syncs exactly when the pending count
    // reaches JOURNAL_ACK_BATCH_SIZE — never before — counted across
    // append and append_batch entries; the loss window is the partial
    // batch, and a sync point flushes it early.
    #[test]
    fn journal_batched_mode_syncs_once_per_batch() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        let entry = JournalEntry::CapsGranted {
            granted: vec!["chat".to_owned()],
        };
        let (mut journal, _) =
            FileJournal::open_with_ack_mode(&path, "w", JournalAckMode::Batched).unwrap();
        assert_eq!(journal.unsynced_appends(), 1, "the header is pending");
        // Fill to one short of the bound: still no sync.
        for _ in 1..JOURNAL_ACK_BATCH_SIZE - 1 {
            journal.append(&entry).unwrap();
        }
        assert_eq!(journal.unsynced_appends(), JOURNAL_ACK_BATCH_SIZE - 1);
        // The append that fills the batch flushes it.
        journal.append(&entry).unwrap();
        assert_eq!(
            journal.unsynced_appends(),
            0,
            "the batch boundary syncs exactly once"
        );
        // A batch append counts its entries toward the same bound:
        // BATCH-1 entries pend without flushing, and one more single
        // append crosses the bound and flushes for all of them.
        let batch = vec![entry.clone(); (JOURNAL_ACK_BATCH_SIZE - 1) as usize];
        journal.append_batch(&batch).unwrap();
        assert_eq!(journal.unsynced_appends(), JOURNAL_ACK_BATCH_SIZE - 1);
        journal.append(&entry).unwrap();
        assert_eq!(journal.unsynced_appends(), 0);
        // A partial batch waits, and sync() flushes it early.
        journal.append(&entry).unwrap();
        assert_eq!(journal.unsynced_appends(), 1);
        <FileJournal as WorldJournal>::sync(&mut journal).unwrap();
        assert_eq!(journal.unsynced_appends(), 0);
        drop(journal);
        let (_journal, replayed) = FileJournal::open(&path, "w").unwrap();
        assert_eq!(
            replayed.len() as u64,
            1 + 2 * JOURNAL_ACK_BATCH_SIZE,
            "every batched append replayed: {replayed:?}"
        );
    }

    // #557 (ack modes): the mode never reinterprets existing state —
    // a journal written under one mode replays identically under any
    // other, including async appends that never reached a sync point
    // (written bytes survive a process exit; only an OS crash could
    // have dropped them, which is the mode's documented window).
    #[test]
    fn journal_mode_switch_on_reopen_replays_identically() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        let entries: Vec<JournalEntry> = (0..4)
            .map(|n| JournalEntry::CapsGranted {
                granted: vec![format!("cap-{n}")],
            })
            .collect();
        {
            let (mut journal, _) =
                FileJournal::open_with_ack_mode(&path, "w", JournalAckMode::Async).unwrap();
            for entry in &entries {
                journal.append(entry).unwrap();
            }
            // No sync point: drop is a process exit, not an OS crash.
        }
        {
            let (mut journal, replayed) = FileJournal::open(&path, "w").unwrap();
            assert_eq!(&replayed[1..], entries.as_slice());
            journal.append(&entries[0]).unwrap();
        }
        let (_journal, replayed) =
            FileJournal::open_with_ack_mode(&path, "w", JournalAckMode::Batched).unwrap();
        assert_eq!(replayed.len(), 1 + entries.len() + 1);
        assert_eq!(&replayed[1..=entries.len()], entries.as_slice());
    }

    // #557 (ack modes): a compaction is a sync point in every mode —
    // the rewrite is built, synced and renamed, so afterwards nothing
    // acknowledged is left uncovered.
    #[test]
    fn journal_async_mode_compaction_is_a_sync_point() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        let (mut journal, mut entries) =
            FileJournal::open_with_ack_mode(&path, "w", JournalAckMode::Async).unwrap();
        let entry = JournalEntry::CapsGranted {
            granted: vec!["chat".to_owned()],
        };
        journal.append(&entry).unwrap();
        entries.push(entry);
        assert!(journal.unsynced_appends() > 0);
        journal.compact(&entries).unwrap();
        assert_eq!(journal.unsynced_appends(), 0);
        drop(journal);
        let (_journal, replayed) = FileJournal::open(&path, "w").unwrap();
        assert_eq!(replayed, entries);
    }

    // #560 (option B): appends refuse at the byte cap, the file never
    // exceeds it, and the accepted prefix is exactly what a reopen reads.
    #[test]
    fn journal_appends_are_refused_at_the_byte_cap() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        let (mut journal, entries) = FileJournal::open_with_max_bytes(&path, "w", 512).unwrap();
        assert_eq!(entries.len(), 1, "a fresh journal holds only its header");
        let entry = JournalEntry::CapsGranted {
            granted: vec!["chat".to_owned()],
        };
        let mut appended = 0usize;
        let refusal = loop {
            match journal.append(&entry) {
                Ok(()) => appended += 1,
                Err(error) => break error,
            }
        };
        assert!(appended > 0, "some entries fit under the cap");
        assert!(
            refusal.to_string().contains("byte cap"),
            "the refusal names the cap: {refusal}"
        );
        let file_len = std::fs::metadata(&path).unwrap().len();
        assert!(
            file_len <= 512,
            "the file never exceeds the cap: {file_len}"
        );
        drop(journal);
        let (_journal, replayed) = FileJournal::open_with_max_bytes(&path, "w", 512).unwrap();
        assert_eq!(replayed.len(), 1 + appended);
    }

    // #10730: the transaction path is the same byte cap, refused BEFORE the
    // rewrite. A refusal writes nothing (the file is byte-identical), never a
    // prefix of the transaction, and the accepted prefix replays exactly.
    #[test]
    fn journal_transactions_are_refused_at_the_byte_cap() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        let cap = 512;
        let (mut journal, entries) = FileJournal::open_with_max_bytes(&path, "w", cap).unwrap();
        assert_eq!(entries.len(), 1, "a fresh journal holds only its header");
        let entry = JournalEntry::CapsGranted {
            granted: vec!["chat".to_owned()],
        };
        let mut appended = 0usize;
        while journal.append(&entry).is_ok() {
            appended += 1;
        }
        assert!(appended > 0, "some entries fit under the cap");
        let accepted = std::fs::read(&path).unwrap();
        assert!(
            accepted.len() as u64 <= cap,
            "the cap held before the transaction"
        );

        // One entry of the transaction fits; the other cannot, so the whole
        // transaction must be refused and nothing may land.
        let transaction = vec![
            entry.clone(),
            JournalEntry::CapsGranted {
                granted: vec!["x".repeat(cap as usize)],
            },
        ];
        let refusal = journal.append_transaction(&transaction).unwrap_err();
        assert!(
            refusal.to_string().contains("byte cap"),
            "the refusal names the cap: {refusal}"
        );
        assert_eq!(
            std::fs::read(&path).unwrap(),
            accepted,
            "a refused transaction writes nothing, not even its fitting prefix"
        );
        assert!(
            std::fs::metadata(&path).unwrap().len() <= cap,
            "the file never exceeds the cap"
        );
        drop(journal);
        let (_journal, replayed) = FileJournal::open_with_max_bytes(&path, "w", cap).unwrap();
        assert_eq!(
            replayed.len(),
            1 + appended,
            "replay equals the accepted prefix"
        );

        // A transaction that fits still commits as one unit.
        let fitting_path = dir.path().join("fitting.jsonl");
        let (mut fitting, _entries) =
            FileJournal::open_with_max_bytes(&fitting_path, "w", cap).unwrap();
        let fitting_transaction = vec![entry.clone(), entry.clone()];
        fitting.append_transaction(&fitting_transaction).unwrap();
        drop(fitting);
        let (_journal, replayed) =
            FileJournal::open_with_max_bytes(&fitting_path, "w", cap).unwrap();
        assert_eq!(
            replayed.len(),
            1 + fitting_transaction.len(),
            "a fitting transaction commits atomically"
        );
    }

    // #10730 acceptance 2: `compact` stays the shrink path. An over-cap
    // journal still opens, still refuses growth through both append paths,
    // and a checkpoint-sized rewrite brings it back under the cap so writes
    // resume.
    #[test]
    fn journal_compact_trims_an_over_cap_journal() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        let cap = 512;
        let (mut journal, entries) = FileJournal::open_with_max_bytes(&path, "w", cap).unwrap();
        let bulk = JournalEntry::CapsGranted {
            granted: vec!["x".repeat(200)],
        };
        let mut over_cap = entries.clone();
        over_cap.extend((0..4).map(|_| bulk.clone()));
        // A rewrite is not capped: this is how a checkpoint shrinks a
        // journal, and how a journal can legitimately be over its cap.
        journal.compact(&over_cap).unwrap();
        assert!(
            std::fs::metadata(&path).unwrap().len() > cap,
            "the rewrite produced an over-cap journal"
        );
        assert!(
            journal.append(&bulk).is_err(),
            "appends refuse while over the cap"
        );
        assert!(
            journal
                .append_transaction(std::slice::from_ref(&bulk))
                .is_err(),
            "transactions refuse while over the cap"
        );
        // The checkpoint trim (one snapshot entry) is the remedy.
        let trimmed = vec![
            entries[0].clone(),
            JournalEntry::CapsGranted {
                granted: vec!["checkpoint".to_owned()],
            },
        ];
        journal.compact(&trimmed).unwrap();
        assert!(
            std::fs::metadata(&path).unwrap().len() <= cap,
            "the trim brings the journal back under the cap"
        );
        journal.append(&bulk).unwrap();
        drop(journal);
        let (_journal, replayed) = FileJournal::open_with_max_bytes(&path, "w", cap).unwrap();
        assert_eq!(replayed.len(), trimmed.len() + 1, "writes resumed");
    }

    #[test]
    fn journal_reopen_ignores_unfinished_compaction_then_replaces_it() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        let sibling = path.with_extension("jsonl.tmp");
        let (mut journal, entries) = FileJournal::open(&path, "w").unwrap();
        let old = JournalEntry::CapsGranted {
            granted: vec!["old-durable-entry".to_owned()],
        };
        journal.append(&old).unwrap();
        let durable = std::fs::read(&path).unwrap();
        drop(journal);

        // Model a crash before rename without killing a process: the temporary
        // file has a valid header followed by a large incomplete entry.
        let mut abandoned = journal_line(&entries[0]);
        abandoned.extend_from_slice(b"{\"granted\":\"unfinished");
        abandoned.extend(std::iter::repeat_n(b'x', 4096));
        std::fs::write(&sibling, abandoned).unwrap();

        let (mut journal, replayed) = FileJournal::open(&path, "w").unwrap();
        assert_eq!(replayed.iter().flat_map(journal_line).collect::<Vec<_>>(), durable);
        assert_eq!(std::fs::read(&path).unwrap(), durable);

        let compacted = [
            replayed[0].clone(),
            JournalEntry::CapsGranted {
                granted: vec!["compacted-checkpoint".to_owned()],
            },
        ];
        journal.compact(&compacted).unwrap();
        assert!(!sibling.exists());
        let tail = JournalEntry::CapsGranted {
            granted: vec!["after-reopen".to_owned()],
        };
        journal.append(&tail).unwrap();
        drop(journal);

        let expected = compacted.iter().chain(std::iter::once(&tail))
            .flat_map(journal_line).collect::<Vec<_>>();
        assert_eq!(std::fs::read(&path).unwrap(), expected);
        let (_journal, replayed) = FileJournal::open(&path, "w").unwrap();
        assert_eq!(replayed.iter().flat_map(journal_line).collect::<Vec<_>>(), expected);
    }

    #[test]
    fn journal_failed_compaction_before_replace_keeps_live_log_appendable() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        let sibling = path.with_extension("jsonl.tmp");
        let (mut journal, mut entries) = FileJournal::open(&path, "w").unwrap();
        let before = JournalEntry::CapsGranted {
            granted: vec!["before-failure".to_owned()],
        };
        journal.append(&before).unwrap();
        entries.push(before);
        let prior_bytes = std::fs::read(&path).unwrap();

        // A directory at the replacement path makes temporary-file creation
        // fail on ordinary local filesystems, including when tests run as root.
        std::fs::create_dir(&sibling).unwrap();
        let error = journal.compact(&entries).unwrap_err();
        assert!(error.to_string().starts_with("create "));
        assert!(sibling.is_dir());
        assert_eq!(std::fs::read(&path).unwrap(), prior_bytes);

        let after = JournalEntry::CapsGranted {
            granted: vec!["after-failure".to_owned()],
        };
        journal.append(&after).unwrap();
        entries.push(after);
        let expected = entries.iter().flat_map(journal_line).collect::<Vec<_>>();
        assert_eq!(std::fs::read(&path).unwrap(), expected);

        std::fs::remove_dir(&sibling).unwrap();
        journal.compact(&entries).unwrap();
        assert!(!sibling.exists());
        drop(journal);
        let (_journal, replayed) = FileJournal::open(&path, "w").unwrap();
        assert_eq!(replayed.iter().flat_map(journal_line).collect::<Vec<_>>(), expected);
        assert_eq!(std::fs::read(&path).unwrap(), expected);
    }

    // A failed parent-directory sync happens after rename: the live path may
    // already name the replacement, while a crash could still restore the
    // previous directory entry. Fail closed so no later append is acknowledged
    // across that uncertain durability boundary. The injected error is the
    // oracle; the test does not claim to simulate a power loss.
    #[test]
    fn journal_directory_sync_failure_refuses_later_appends() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        let (mut journal, mut entries) = FileJournal::open(&path, "w").unwrap();
        let before = JournalEntry::CapsGranted {
            granted: vec!["before-directory-sync-failure".to_owned()],
        };
        journal.append(&before).unwrap();
        entries.push(before);

        let compacted = JournalEntry::CapsGranted {
            granted: vec!["compacted-before-failed-directory-sync".to_owned()],
        };
        entries.push(compacted);
        let error = journal
            .compact_with_directory_sync(&entries, |_| {
                Err(std::io::Error::other("injected directory sync failure"))
            })
            .expect_err("a failed directory sync cannot report compaction success");
        assert!(format!("{error:#}").contains("sync world directory"));

        let replacement = entries.iter().flat_map(journal_line).collect::<Vec<_>>();
        assert_eq!(std::fs::read(&path).unwrap(), replacement);
        let after = JournalEntry::CapsGranted {
            granted: vec!["must-not-be-acknowledged".to_owned()],
        };
        let append_error = journal
            .append(&after)
            .expect_err("the journal stays unusable after uncertain directory durability");
        assert!(
            append_error
                .to_string()
                .contains("unusable after a failed compaction")
        );
        assert_eq!(std::fs::read(&path).unwrap(), replacement);

        drop(journal);
        let (_journal, replayed) = FileJournal::open(&path, "w").unwrap();
        assert_eq!(
            replayed, entries,
            "only the fully renamed replacement replays"
        );
    }

    // The production cap leaves ordinary appends untouched, and a capped
    // journal does not disturb a healthy neighbour (the DoS probe shape).
    #[test]
    fn journal_under_the_production_cap_appends_normally() {
        let dir = TempDir::new().unwrap();
        let entry = JournalEntry::CapsGranted {
            granted: vec!["chat".to_owned()],
        };
        let capped_path = dir.path().join("capped.jsonl");
        let (mut capped, _entries) =
            FileJournal::open_with_max_bytes(&capped_path, "w", 128).unwrap();
        let big_entry = JournalEntry::CapsGranted {
            granted: vec!["x".repeat(200)],
        };
        assert!(capped.append(&big_entry).is_err(), "a tiny cap refuses");
        let probe_path = dir.path().join("probe.jsonl");
        let (mut probe, _entries) = FileJournal::open(&probe_path, "probe").unwrap();
        probe.append(&entry).unwrap();
        assert!(MAX_JOURNAL_BYTES >= 64 * 1024 * 1024);
    }

    fn scan(data: Vec<u8>) -> (anyhow::Result<(Vec<JournalEntry>, u64, bool)>, usize) {
        let counting = CountingRead {
            inner: std::io::Cursor::new(data),
            served: 0,
        };
        let mut reader = BufReader::with_capacity(64, counting);
        let result = FileJournal::scan_entries(&mut reader, Path::new("journal.jsonl"));
        (result, reader.into_inner().served)
    }

    #[test]
    fn journal_scan_reports_complete_corruption_without_reading_the_remainder() {
        let good = journal_line(&JournalEntry::Created {
            world_id: "w".to_owned(),
            version: JOURNAL_VERSION,
        });
        let mut data = good.clone();
        data.extend_from_slice(b"{\"not\":\"an entry\"}\n");
        let tail_start = data.len();
        data.extend(std::iter::repeat_n(b'x', 1 << 20));
        let (result, served) = scan(data);
        let err = result
            .err()
            .expect("a malformed complete line is corruption, not a torn tail");
        assert!(
            err.to_string()
                .contains(&format!("corrupt at byte {}", good.len())),
            "diagnostic keeps the path/offset form: {err}"
        );
        assert!(
            served <= tail_start + 64,
            "scan served {served} bytes of a {}-byte journal: it drained the remainder",
            tail_start + (1 << 20)
        );
    }

    #[test]
    fn journal_scan_complete_corrupt_last_line_is_corruption_not_torn() {
        let good = journal_line(&JournalEntry::Created {
            world_id: "w".to_owned(),
            version: JOURNAL_VERSION,
        });
        let mut data = good.clone();
        data.extend_from_slice(b"garbage\n");
        let (result, _) = scan(data);
        let err = result.err().expect("complete corrupt line must fail");
        assert!(
            err.to_string()
                .contains(&format!("corrupt at byte {}", good.len())),
            "{err}"
        );
    }

    #[test]
    fn journal_scan_recovers_a_torn_unterminated_tail() {
        let good = journal_line(&JournalEntry::Created {
            world_id: "w".to_owned(),
            version: JOURNAL_VERSION,
        });
        let mut data = good.clone();
        data.extend_from_slice(b"{\"Created\":{\"wor");
        let (result, _) = scan(data);
        let (entries, good_len, torn) = result.expect("a torn tail recovers");
        assert_eq!(entries.len(), 1);
        assert_eq!(good_len, good.len() as u64);
        assert!(torn);
    }

    #[test]
    fn journal_scan_reads_a_clean_journal_to_eof() {
        let first = journal_line(&JournalEntry::Created {
            world_id: "w".to_owned(),
            version: JOURNAL_VERSION,
        });
        let mut data = first.clone();
        data.extend_from_slice(&first);
        let (result, _) = scan(data);
        let (entries, good_len, torn) = result.expect("clean journal scans");
        assert_eq!(entries.len(), 2);
        assert_eq!(good_len, (first.len() * 2) as u64);
        assert!(!torn);
    }

    fn service(admin: Option<&str>) -> impl FnOnce(WorldHandle) -> WorldService {
        let admin = admin.map(str::to_owned);
        move |handle| WorldService::new(handle, admin)
    }

    struct DenyAccountAndMembershipGate;

    impl BoundaryGate for DenyAccountAndMembershipGate {
        fn check(&self, point: EnforcementPoint, _: &str) -> FrameworkOutcome {
            match point {
                EnforcementPoint::AccountCreation
                | EnforcementPoint::WorldMembership
                | EnforcementPoint::BlobStorage => FrameworkOutcome::Deny {
                    placement: Vec::new(),
                    assurance: Vec::new(),
                },
                _ => FrameworkOutcome::Allow,
            }
        }
    }

    #[test]
    fn world_store_gate_installer_applies_account_and_world_membership_guards() {
        // Oracle: id-directory's BoundaryGate contract refuses signup for a
        // Deny outcome. The same configured gate must protect account signup
        // and account-bound world membership before the core is spawned.
        let mut core = WorldCore::new("lobby", WorldLimits::default()).unwrap();
        let (credential, _) = core.directory_mut().sign_up("ann").unwrap();
        install_world_boundary_gate(&mut core, Some(Arc::new(DenyAccountAndMembershipGate)));
        assert!(core.directory_mut().sign_up("bo").is_err());
        assert!(
            core.issue_for_account(
                &credential,
                WorldScopes::JOIN,
                CapabilityBounds::default(),
                "ann",
            )
            .is_err()
        );
        assert!(core.check_blob_boundary_for(None).is_err());
    }

    #[tokio::test]
    async fn replication_feed_snapshots_exact_bytes_and_follows_durable_appends() {
        let dir = TempDir::new().unwrap();
        let (service, _) = open_world(
            dir.path(),
            "lobby",
            WorldLimits::default(),
            RuntimeLimits::default(),
            service(None),
        )
        .await
        .unwrap();
        let world = service.world();
        let (world_id, first_source, mut first_updates) = world.replication_feed().await.unwrap();
        let (second_world_id, second_source, mut second_updates) =
            world.replication_feed().await.unwrap();
        let durable_bytes = std::fs::read(dir.path().join("journal.jsonl")).unwrap();
        assert_eq!(world_id, "lobby");
        assert_eq!(second_world_id, world_id);
        assert_eq!(first_source.header_version, second_source.header_version);
        assert_eq!(first_source.byte_len, durable_bytes.len() as u64);

        // The actor is free to append before the network materializes either
        // source. The captured length still bounds both snapshots to this cut.
        world
            .set_isolation(Authority::Admin, Isolation::Unisolated)
            .await
            .unwrap();
        let first = first_source.read().unwrap();
        let second = second_source.read().unwrap();
        assert_eq!(first, second);
        assert_eq!(first.bytes, durable_bytes);
        assert!(first.bytes.ends_with(b"\n"));
        // The persist journals its append stamp ahead of the entry
        // (#13938 item 1), and the stamp raises the journal's header
        // version to the append-stamp version — a header version
        // change resets each feed from a snapshot, so both feeds
        // receive one Reset whose bytes are the whole journal after
        // the durable appends: header at version 19, the stamp, then
        // the isolation entry.
        let durable_after = std::fs::read(dir.path().join("journal.jsonl")).unwrap();
        for update in [
            first_updates.recv().await.unwrap(),
            second_updates.recv().await.unwrap(),
        ] {
            match update {
                crate::world::ReplicationUpdate::Reset(source) => {
                    let snapshot = source.read().unwrap();
                    assert_eq!(
                        snapshot.header_version,
                        crate::world::JOURNAL_VERSION_APPEND_STAMP
                    );
                    assert_eq!(snapshot.bytes, durable_after);
                    let lines: Vec<JournalEntry> = snapshot
                        .bytes
                        .split(|byte| *byte == b'\n')
                        .filter(|line| !line.is_empty())
                        .map(|line| serde_json::from_slice(line).unwrap())
                        .collect();
                    assert!(matches!(
                        lines[lines.len() - 2],
                        JournalEntry::AppendStamp { .. }
                    ));
                    assert!(matches!(
                        lines.last(),
                        Some(JournalEntry::Isolation {
                            isolation: Isolation::Unisolated
                        })
                    ));
                }
                other => panic!("expected a reset snapshot, got {other:?}"),
            }
        }
        world.shutdown().await.unwrap();
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn verified_replica_opens_offline_and_matches_writer_records_without_mutating_journal() {
        use crate::world::{
            DurableReceiver, JOURNAL_VERSION, ReplicationEnvelope, SignedReplicationEnvelope,
            frame_digest,
        };
        use ed25519_dalek::SigningKey;
        use iroh_blobs::store::mem::MemStore;

        let writer_dir = TempDir::new().unwrap();
        let replica_dir = TempDir::new().unwrap();
        let blobs: iroh_blobs::api::Store = MemStore::new().into();
        let (writer, _) = open_world(
            writer_dir.path(),
            "replica-offline",
            WorldLimits::default(),
            RuntimeLimits::default(),
            move |handle| {
                WorldService::new(handle, Some("writer-admin".to_owned())).with_blob_store(blobs)
            },
        )
        .await
        .unwrap();
        let wasm = include_bytes!("../../../examples/roc-counter/counter.wasm").to_vec();
        let hash = module_hash(&wasm);
        writer
            .install_wasm(Some("writer-admin"), wasm, 42, &hash)
            .await
            .unwrap();
        let (_, spectator) = writer
            .world()
            .issue("spectator", WorldScopes::GUEST)
            .await
            .unwrap();
        for _ in 0..3 {
            writer
                .world()
                .input(spectator.clone(), b"inc".to_vec())
                .await
                .unwrap();
        }
        let (writer_sequence, writer_records) = writer.world().records();
        assert_eq!(writer_sequence, 4);
        assert_eq!(
            writer_records
                .get("count")
                .and_then(serde_json::Value::as_i64),
            Some(3)
        );

        // Copy the active content-addressed module to the replica directory;
        // the journal receiver verifies only the journal bytes in this phase.
        let replica_modules = replica_dir.path().join("modules");
        std::fs::create_dir_all(&replica_modules).unwrap();
        std::fs::copy(
            writer_dir
                .path()
                .join("modules")
                .join(format!("{hash}.wasm")),
            replica_modules.join(format!("{hash}.wasm")),
        )
        .unwrap();
        let journal_bytes = std::fs::read(writer_dir.path().join("journal.jsonl")).unwrap();
        let receiver_key = SigningKey::from_bytes(&[81; 32]);
        let pinned_source = *receiver_key.verifying_key().as_bytes();
        let nonce = [19; crate::world::SESSION_NONCE_BYTES];
        // The snapshot must carry the writer journal's own header version:
        // issuing the spectator records its join time, which raises the
        // header to JOURNAL_VERSION_JOIN_TIMES (#11960).
        let header_version = match serde_json::from_slice::<JournalEntry>(
            journal_bytes.split(|byte| *byte == b'\n').next().unwrap(),
        )
        .unwrap()
        {
            JournalEntry::Created { version, .. } => version,
            other => panic!("writer journal must open with its header, got {other:?}"),
        };
        assert!(header_version >= JOURNAL_VERSION);
        let mut receiver =
            DurableReceiver::open(replica_dir.path(), "replica-offline", pinned_source).unwrap();
        receiver.begin_session(nonce);
        let snapshot = ReplicationEnvelope::snapshot(
            "replica-offline",
            pinned_source,
            header_version,
            nonce,
            [0; 32],
            journal_bytes.clone(),
        )
        .unwrap();
        let snapshot_cursor = snapshot.cursor_after;
        let snapshot_frame = SignedReplicationEnvelope::sign(snapshot, &receiver_key)
            .unwrap()
            .encode_frame()
            .unwrap();
        let previous = frame_digest(&snapshot_frame);
        receiver.accept_frame(&snapshot_frame).unwrap();
        let terminal = ReplicationEnvelope::terminal(
            "replica-offline",
            pinned_source,
            header_version,
            nonce,
            snapshot_cursor,
            previous,
        );
        let terminal_frame = SignedReplicationEnvelope::sign(terminal, &receiver_key)
            .unwrap()
            .encode_frame()
            .unwrap();
        receiver.accept_frame(&terminal_frame).unwrap();
        drop(receiver);

        let expected_bytes = std::fs::read(replica_dir.path().join("journal.jsonl")).unwrap();
        assert_eq!(expected_bytes, journal_bytes);
        // The writer is unreachable before replica open.
        writer.world().shutdown().await.unwrap();
        let (replica, report, cursor) = open_replica(
            replica_dir.path(),
            "replica-offline",
            pinned_source,
            WorldLimits::default(),
            RuntimeLimits::default(),
            service(Some("must-be-stripped")),
        )
        .await
        .unwrap();
        assert!(replica.world().is_read_only());
        assert_eq!(report.program_error, None);
        assert_eq!(report.sequence, writer_sequence);
        assert_eq!(cursor.sequence, writer_sequence);
        assert_eq!(report.module_hash.as_deref(), Some(hash.as_str()));
        // PR #4708 Codex P2: the replica cleared its blob store, leaving
        // the spectator module download with no source. The restored
        // module is served read-only from the replica's module
        // directory, while uploads stay refused (the writer admin token
        // was stripped at replica open).
        let expected_wasm = include_bytes!("../../../examples/roc-counter/counter.wasm").to_vec();
        assert_eq!(replica.module_bytes(&hash).await.unwrap(), expected_wasm);
        assert!(
            replica
                .install_wasm(Some("must-be-stripped"), expected_wasm, 42, &hash)
                .await
                .is_err()
        );
        assert_eq!(report.replayed_inputs, 3);
        let (replica_sequence, replica_records) = replica.world().records();
        assert_eq!(replica_sequence, writer_sequence);
        assert_eq!(*replica_records, *writer_records);
        assert!(
            replica
                .world()
                .input(spectator, b"no".to_vec())
                .await
                .is_err()
        );
        replica.world().shutdown().await.unwrap();
        assert_eq!(
            std::fs::read(replica_dir.path().join("journal.jsonl")).unwrap(),
            expected_bytes,
            "serving never mutates the verified journal"
        );
    }

    #[tokio::test]
    async fn offline_replica_serves_friend_delegation_from_directory_facts_without_writer() {
        use crate::directory::Actor;
        use crate::world::{
            DurableReceiver, JournalEntry, MAX_JOURNAL_VERSION as JOURNAL_VERSION,
            ReplicationEnvelope, SignedReplicationEnvelope, WorldCore, frame_digest,
            journal_entry_line,
        };
        use ed25519_dalek::SigningKey;

        let world_id = "replica-directory-offline";
        let mut writer_core = WorldCore::new(world_id, WorldLimits::default()).unwrap();
        let (ann_credential, _) = writer_core.directory_mut().sign_up("Ann").unwrap();
        let ann = writer_core
            .directory()
            .account_for(&ann_credential)
            .unwrap();
        let (bo_credential, _) = writer_core.directory_mut().sign_up("Bo").unwrap();
        let bo = writer_core.directory().account_for(&bo_credential).unwrap();
        writer_core
            .directory_mut()
            .verify_account(Actor::Server, &ann)
            .unwrap();
        writer_core
            .directory_mut()
            .request_friend(&ann_credential, &bo, world_id, 1)
            .unwrap();
        writer_core
            .directory_mut()
            .accept_friend(&bo_credential, &ann, world_id, 2)
            .unwrap();
        let (owner, owner_token) = writer_core
            .issue_for_account(
                &ann_credential,
                crate::world::WorldScopes::ALL,
                CapabilityBounds::default(),
                "Ann",
            )
            .unwrap();
        let (spectator, spectator_token) = writer_core
            .delegate_to_friend(
                &owner_token,
                &bo,
                crate::world::WorldScopes::JOIN,
                CapabilityBounds::default(),
                "Bo spectator",
            )
            .unwrap();
        let subjects = std::collections::BTreeSet::from([ann, bo]);
        let directory_facts = writer_core
            .directory()
            .replica_facts_for(&subjects)
            .unwrap();
        let entries = vec![
            JournalEntry::Created {
                world_id: world_id.to_owned(),
                version: JOURNAL_VERSION,
            },
            writer_core.issued_entry(owner.id).unwrap(),
            writer_core.issued_entry(spectator.id).unwrap(),
        ];
        let journal_bytes: Vec<u8> = entries.iter().flat_map(journal_entry_line).collect();
        drop(writer_core);

        let replica_dir = TempDir::new().unwrap();
        let directory_path = replica_dir.path().join("directory.jsonl");
        let mut directory_bytes = Vec::new();
        for entry in &directory_facts {
            serde_json::to_writer(&mut directory_bytes, entry).unwrap();
            directory_bytes.push(b'\n');
        }
        // A crash-debris fragment is ignored in memory and is not repaired by
        // the replica's read-only open path.
        directory_bytes.extend_from_slice(b"{\"torn\":");
        std::fs::write(&directory_path, &directory_bytes).unwrap();

        let source_key = SigningKey::from_bytes(&[82; 32]);
        let source = *source_key.verifying_key().as_bytes();
        let nonce = [21; crate::world::SESSION_NONCE_BYTES];
        let mut receiver = DurableReceiver::open(replica_dir.path(), world_id, source).unwrap();
        receiver.begin_session(nonce);
        let snapshot = ReplicationEnvelope::snapshot(
            world_id,
            source,
            JOURNAL_VERSION,
            nonce,
            [0; 32],
            journal_bytes.clone(),
        )
        .unwrap();
        let cursor = snapshot.cursor_after;
        let snapshot_frame = SignedReplicationEnvelope::sign(snapshot, &source_key)
            .unwrap()
            .encode_frame()
            .unwrap();
        let previous = frame_digest(&snapshot_frame);
        receiver.accept_frame(&snapshot_frame).unwrap();
        let terminal = ReplicationEnvelope::terminal(
            world_id,
            source,
            JOURNAL_VERSION,
            nonce,
            cursor,
            previous,
        );
        let terminal_frame = SignedReplicationEnvelope::sign(terminal, &source_key)
            .unwrap()
            .encode_frame()
            .unwrap();
        receiver.accept_frame(&terminal_frame).unwrap();
        drop(receiver);

        // No writer world/handle is alive or reachable after this point.
        let (replica, _, _) = open_replica(
            replica_dir.path(),
            world_id,
            source,
            WorldLimits::default(),
            RuntimeLimits::default(),
            service(Some("writer-admin")),
        )
        .await
        .unwrap();
        let snapshot = replica
            .world()
            .snapshot(spectator_token.clone())
            .await
            .unwrap();
        assert_eq!(snapshot.current_sequence, 0);
        assert!(
            replica
                .world()
                .chat(spectator_token, "read only")
                .await
                .is_err()
        );
        replica.world().shutdown().await.unwrap();
        assert_eq!(
            std::fs::read(&directory_path).unwrap(),
            directory_bytes,
            "read-only startup must not repair the directory sidecar"
        );
        assert_eq!(
            std::fs::read(replica_dir.path().join("journal.jsonl")).unwrap(),
            journal_bytes
        );
    }

    /// Fixture for the gated replica open (F12.13 phase 5): a durable
    /// replica directory whose journal carries an owner, Bo — present
    /// at the verified cursor via a journaled join — and Cy, who holds
    /// a journal-issued JOIN capability but was never present (the NEW
    /// spectator of the policy-B ruling). The replication source key
    /// doubles as the admission-lease issuer, as it does for a pinned
    /// writer.
    struct GatedReplicaFixture {
        dir: TempDir,
        source: [u8; 32],
        source_key: ed25519_dalek::SigningKey,
        present_token: crate::world::JoinCapability,
        present_id: u64,
        new_token: crate::world::JoinCapability,
        new_id: u64,
    }

    fn gated_replica_fixture(world_id: &str) -> GatedReplicaFixture {
        use ed25519_dalek::SigningKey;

        use crate::directory::Actor;
        use crate::world::{
            DurableReceiver, JournalEntry, MAX_JOURNAL_VERSION as JOURNAL_VERSION,
            ReplicationEnvelope, SignedReplicationEnvelope, WorldCore, WorldEvent, WorldEventKind,
            frame_digest, journal_entry_line,
        };

        let mut writer_core = WorldCore::new(world_id, WorldLimits::default()).unwrap();
        let (ann_credential, _) = writer_core.directory_mut().sign_up("Ann").unwrap();
        let (bo_credential, _) = writer_core.directory_mut().sign_up("Bo").unwrap();
        let (cy_credential, _) = writer_core.directory_mut().sign_up("Cy").unwrap();
        let ann = writer_core
            .directory()
            .account_for(&ann_credential)
            .unwrap();
        let bo = writer_core.directory().account_for(&bo_credential).unwrap();
        let cy = writer_core.directory().account_for(&cy_credential).unwrap();
        for account in [&ann, &bo, &cy] {
            writer_core
                .directory_mut()
                .verify_account(Actor::Server, account)
                .unwrap();
        }
        let (owner, _owner_token) = writer_core
            .issue_for_account(
                &ann_credential,
                crate::world::WorldScopes::ALL,
                CapabilityBounds::default(),
                "Ann",
            )
            .unwrap();
        let (present, present_token) = writer_core
            .issue_for_account(
                &bo_credential,
                crate::world::WorldScopes::JOIN,
                CapabilityBounds::default(),
                "Bo spectator",
            )
            .unwrap();
        let (newcomer, new_token) = writer_core
            .issue_for_account(
                &cy_credential,
                crate::world::WorldScopes::JOIN,
                CapabilityBounds::default(),
                "Cy spectator",
            )
            .unwrap();
        let subjects = std::collections::BTreeSet::from([ann, bo, cy]);
        let directory_facts = writer_core
            .directory()
            .replica_facts_for(&subjects)
            .unwrap();
        let entries = vec![
            JournalEntry::Created {
                world_id: world_id.to_owned(),
                version: JOURNAL_VERSION,
            },
            writer_core.issued_entry(owner.id).unwrap(),
            writer_core.issued_entry(present.id).unwrap(),
            writer_core.issued_entry(newcomer.id).unwrap(),
            JournalEntry::System {
                event: WorldEvent {
                    sequence: 0,
                    participant_id: 0,
                    kind: WorldEventKind::System {
                        event: serde_json::json!({
                            "cap": "players",
                            "event": "joined",
                            "participant": {"id": present.id, "name": "Bo spectator"}
                        })
                        .to_string(),
                    },
                },
            },
        ];
        let journal_bytes: Vec<u8> = entries.iter().flat_map(journal_entry_line).collect();
        drop(writer_core);

        let dir = TempDir::new().unwrap();
        let mut directory_bytes = Vec::new();
        for entry in &directory_facts {
            serde_json::to_writer(&mut directory_bytes, entry).unwrap();
            directory_bytes.push(b'\n');
        }
        std::fs::write(dir.path().join("directory.jsonl"), &directory_bytes).unwrap();

        let source_key = SigningKey::from_bytes(&[82; 32]);
        let source = *source_key.verifying_key().as_bytes();
        let nonce = [23; crate::world::SESSION_NONCE_BYTES];
        let mut receiver = DurableReceiver::open(dir.path(), world_id, source).unwrap();
        receiver.begin_session(nonce);
        let snapshot = ReplicationEnvelope::snapshot(
            world_id,
            source,
            JOURNAL_VERSION,
            nonce,
            [0; 32],
            journal_bytes,
        )
        .unwrap();
        let cursor = snapshot.cursor_after;
        let snapshot_frame = SignedReplicationEnvelope::sign(snapshot, &source_key)
            .unwrap()
            .encode_frame()
            .unwrap();
        let previous = frame_digest(&snapshot_frame);
        receiver.accept_frame(&snapshot_frame).unwrap();
        let terminal = ReplicationEnvelope::terminal(
            world_id,
            source,
            JOURNAL_VERSION,
            nonce,
            cursor,
            previous,
        );
        let terminal_frame = SignedReplicationEnvelope::sign(terminal, &source_key)
            .unwrap()
            .encode_frame()
            .unwrap();
        receiver.accept_frame(&terminal_frame).unwrap();
        drop(receiver);
        GatedReplicaFixture {
            dir,
            source,
            source_key,
            present_token,
            present_id: present.id,
            new_token,
            new_id: newcomer.id,
        }
    }

    // Oracle: policy B ruling (#806 comment 6634842315) on the durable
    // open path — a valid writer-signed lease admits the new spectator,
    // and the status reports source, world, cursor and the remaining
    // admission window.
    #[tokio::test]
    async fn gated_replica_open_with_a_valid_lease_admits_and_reports() {
        use crate::world::SignedAdmissionLease;

        let world_id = "replica-gated-valid";
        let fixture = gated_replica_fixture(world_id);
        let now = crate::world::unix_ms();
        let lease =
            SignedAdmissionLease::issue(world_id, &fixture.source_key, now, 3_600_000).unwrap();
        let (replica, _report, cursor, status) = open_replica_with_admission(
            fixture.dir.path(),
            world_id,
            fixture.source,
            WorldLimits::default(),
            RuntimeLimits::default(),
            service(Some("writer-admin")),
            Some(lease),
            now,
        )
        .await
        .unwrap();
        assert_eq!(status.world_id, world_id);
        assert_eq!(status.source, fixture.source);
        assert_eq!(status.cursor, cursor);
        assert_eq!(status.cursor.entries, 5);
        assert_eq!(status.lease_expires_at_unix_ms, Some(now + 3_600_000));
        let remaining = status.lease_remaining_ms.unwrap();
        assert!(remaining > 0 && remaining <= 3_600_000, "{remaining}");
        assert!(status.admits_new_spectators);
        assert_eq!(
            replica
                .world()
                .participant_id(fixture.present_token.clone())
                .await
                .unwrap(),
            fixture.present_id
        );
        assert_eq!(
            replica
                .world()
                .participant_id(fixture.new_token.clone())
                .await
                .unwrap(),
            fixture.new_id
        );
        replica.world().shutdown().await.unwrap();
    }

    // Oracle: policy B — an expired lease does NOT fail the durable
    // open: reads keep serving, the participant present at the cursor
    // is unaffected, and only new admissions stop.
    #[tokio::test]
    async fn gated_replica_open_with_an_expired_lease_serves_but_admits_no_one_new() {
        use crate::world::SignedAdmissionLease;

        let world_id = "replica-gated-expired";
        let fixture = gated_replica_fixture(world_id);
        let now = crate::world::unix_ms();
        let lease =
            SignedAdmissionLease::issue(world_id, &fixture.source_key, now - 7_200_000, 3_600_000)
                .unwrap();
        let (replica, _report, _cursor, status) = open_replica_with_admission(
            fixture.dir.path(),
            world_id,
            fixture.source,
            WorldLimits::default(),
            RuntimeLimits::default(),
            service(Some("writer-admin")),
            Some(lease),
            now,
        )
        .await
        .unwrap();
        assert_eq!(status.lease_remaining_ms, Some(0));
        assert!(!status.admits_new_spectators);
        assert!(
            replica
                .world()
                .snapshot(fixture.present_token.clone())
                .await
                .is_ok()
        );
        assert!(
            replica
                .world()
                .participant_id(fixture.new_token.clone())
                .await
                .is_err(),
            "expired lease must refuse the new spectator"
        );
        replica.world().shutdown().await.unwrap();
    }

    // Oracle: policy B — gated open holding no lease serves existing
    // participants and admits no new spectator.
    #[tokio::test]
    async fn gated_replica_open_without_a_lease_admits_no_one_new() {
        let world_id = "replica-gated-no-lease";
        let fixture = gated_replica_fixture(world_id);
        let now = crate::world::unix_ms();
        let (replica, _report, _cursor, status) = open_replica_with_admission(
            fixture.dir.path(),
            world_id,
            fixture.source,
            WorldLimits::default(),
            RuntimeLimits::default(),
            service(Some("writer-admin")),
            None,
            now,
        )
        .await
        .unwrap();
        assert_eq!(status.lease_expires_at_unix_ms, None);
        assert_eq!(status.lease_remaining_ms, None);
        assert!(!status.admits_new_spectators);
        assert!(
            replica
                .world()
                .snapshot(fixture.present_token.clone())
                .await
                .is_ok()
        );
        assert!(
            replica
                .world()
                .participant_id(fixture.new_token.clone())
                .await
                .is_err()
        );
        replica.world().shutdown().await.unwrap();
    }

    // A lease signed by anyone other than the pinned source is an
    // operator misconfiguration: the open fails before serving.
    #[tokio::test]
    async fn gated_replica_open_refuses_a_lease_from_another_source() {
        use crate::world::SignedAdmissionLease;

        let world_id = "replica-gated-wrong-source";
        let fixture = gated_replica_fixture(world_id);
        let now = crate::world::unix_ms();
        let foreign_key = ed25519_dalek::SigningKey::from_bytes(&[99; 32]);
        let lease = SignedAdmissionLease::issue(world_id, &foreign_key, now, 3_600_000).unwrap();
        let error = open_replica_with_admission(
            fixture.dir.path(),
            world_id,
            fixture.source,
            WorldLimits::default(),
            RuntimeLimits::default(),
            service(Some("writer-admin")),
            Some(lease),
            now,
        )
        .await
        .unwrap_err();
        assert!(
            format!("{error:#}").contains("pinned source"),
            "unexpected error: {error:#}"
        );
    }

    #[test]
    fn write_lease_entries_survive_jsonl_reopen_with_epoch_intact() {
        // Design #2819 phase 2 (#3804): lease entries appended to a
        // fresh (version 1) journal bump its header to version 16 on
        // first write (#13711: stamped positions), and a reopen +
        // replay rebuilds the same lease: holder, monotonic epoch,
        // term, and transition history.
        use crate::world::{
            JOURNAL_VERSION_LEASE_POSITION, JournalEntry as Entry, WorldCore, WorldJournal,
            WorldLimits,
        };
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        let (mut journal, _) = FileJournal::open(&path, "w").unwrap();
        journal
            .append(&Entry::LeaseHandedOff {
                from: "do".to_owned(),
                to: "native-1".to_owned(),
                epoch: 1,
                expires_at_ms: Some(30_000),
                position: 1,
            })
            .unwrap();
        journal
            .append(&Entry::LeaseRenewed {
                holder: "native-1".to_owned(),
                epoch: 1,
                expires_at_ms: 40_000,
                position: 2,
            })
            .unwrap();
        drop(journal);

        let (_journal, entries) = FileJournal::open(&path, "w").unwrap();
        assert!(matches!(
            entries[0],
            Entry::Created {
                version: JOURNAL_VERSION_LEASE_POSITION,
                ..
            }
        ));
        let restored = WorldCore::restore("w", WorldLimits::default(), entries).unwrap();
        let lease = restored.core.write_lease();
        assert_eq!(lease.holder.as_deref(), Some("native-1"));
        assert_eq!(lease.epoch, 1);
        assert_eq!(lease.expires_at_ms, Some(40_000));
        assert_eq!(lease.transitions().count(), 2);
    }

    #[test]
    fn replication_snapshot_repairs_an_unterminated_torn_tail() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        let (journal, _) = FileJournal::open(&path, "lobby").unwrap();
        let expected = std::fs::read(&path).unwrap();
        drop(journal);

        OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(br#"{"torn":"entry""#)
            .unwrap();
        assert_ne!(std::fs::read(&path).unwrap(), expected);

        let (mut journal, _) = FileJournal::open(&path, "lobby").unwrap();
        let snapshot = journal.replication_snapshot().unwrap();
        assert_eq!(snapshot.bytes, expected);
        assert_eq!(std::fs::read(&path).unwrap(), expected);
    }

    #[test]
    fn replication_snapshot_source_is_pinned_and_reads_only_its_captured_length() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        let (mut journal, entries) = FileJournal::open(&path, "lobby").unwrap();
        journal
            .append(&JournalEntry::Isolation {
                isolation: Isolation::Unisolated,
            })
            .unwrap();
        let expected = std::fs::read(&path).unwrap();
        let source = journal.replication_snapshot_source().unwrap();
        assert_eq!(source.byte_len, expected.len() as u64);

        // Replacing the path after capture must not redirect the reader to a
        // compacted image; the source owns the old inode and captured length.
        journal.compact(&entries).unwrap();
        let snapshot = source.read().unwrap();
        assert_eq!(snapshot.bytes, expected);
        assert!(snapshot.bytes.ends_with(b"\n"));
        assert_ne!(std::fs::read(&path).unwrap(), snapshot.bytes);
    }

    #[tokio::test]
    async fn isolation_survives_a_restart() {
        let dir = TempDir::new().unwrap();
        let open = || {
            open_world(
                dir.path(),
                "lobby",
                WorldLimits::default(),
                RuntimeLimits::default(),
                service(None),
            )
        };
        let (svc, _) = open().await.unwrap();
        assert_eq!(svc.world().isolation().await.unwrap(), Isolation::Isolated);
        svc.world()
            .set_isolation(Authority::Admin, Isolation::Unisolated)
            .await
            .unwrap();
        svc.world().shutdown().await.unwrap();

        let (svc, _) = open().await.unwrap();
        assert_eq!(
            svc.world().isolation().await.unwrap(),
            Isolation::Unisolated
        );
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn function_runtime_production_open_reconciles_interrupted_delivery() {
        // Oracle: the private write-ahead state table. Prepare and orphan-stamp
        // states recover exactly one public intent; delivered/clean states do
        // not redeliver. A second production open must leave the count at one.
        use crate::world::{WorldEvent, WorldEventKind};
        use crate::world_function_host::FunctionHost;
        use crate::world_function_tick::FunctionTickDriver;
        use crate::world_intent::IntentResolver;

        for stage in ["prepared", "orphan_stamp", "delivered", "clean"] {
            let dir = TempDir::new().unwrap();
            let path = dir.path().join("journal.jsonl");
            let id = "function-recovery";
            // Explicitly exercise relaxed append acknowledgement: the private
            // checkpoint must force source/result journal sync itself.
            let (mut journal, entries) =
                FileJournal::open_with_ack_mode(&path, id, JournalAckMode::Async).unwrap();
            let mut core = WorldCore::restore(id, WorldLimits::default(), entries)
                .unwrap()
                .core;
            let source = JournalEntry::System {
                event: WorldEvent {
                    sequence: 0,
                    participant_id: 0,
                    kind: WorldEventKind::System {
                        event: serde_json::json!({"cap": "time.tick", "now": 123, "interval": 20})
                            .to_string(),
                    },
                },
            };
            let stamp = core.append_stamp();
            journal.append_batch(&[stamp.clone(), source]).unwrap();
            core.note_append_stamp(&stamp);
            let driver = FunctionTickDriver::new(FunctionHost::new(
                crate::sandbox::SandboxLimits::default(),
            ));
            let mut resolver = IntentResolver::new(7);
            let intent_tick = resolver.close();
            let text = serde_json::json!({"cap": "world.intent.tick", "tick": 7,
                "intent_tick": intent_tick, "function_submissions": []})
            .to_string();
            let prepared_at = journal.function_tick_position().unwrap();
            save_function_tick_runtime(
                dir.path(),
                &driver,
                &resolver,
                prepared_at,
                Some(text.clone()),
            )
            .unwrap();
            if stage != "prepared" {
                journal.append(&core.append_stamp()).unwrap();
            }
            if stage == "delivered" || stage == "clean" {
                journal
                    .append(&JournalEntry::System {
                        event: WorldEvent {
                            sequence: 0,
                            participant_id: 0,
                            kind: WorldEventKind::System {
                                event: text.clone(),
                            },
                        },
                    })
                    .unwrap();
            }
            if stage == "clean" {
                let position = journal.function_tick_position().unwrap();
                save_function_tick_runtime(dir.path(), &driver, &resolver, position, None).unwrap();
            }
            drop(journal); // Simulate interruption without the clear step.
            for _ in 0..2 {
                let (opened, _) = open_world(
                    dir.path(),
                    id,
                    WorldLimits::default(),
                    RuntimeLimits::default(),
                    service(None),
                )
                .await
                .unwrap();
                opened.world().shutdown().await.unwrap();
                drop(opened);
                let (mut journal, _) = FileJournal::open(&path, id).unwrap();
                let runtime = load_function_tick_runtime(
                    dir.path(),
                    crate::sandbox::SandboxLimits::default(),
                    &mut journal,
                )
                .unwrap()
                .unwrap();
                assert_eq!(runtime.resolver.open_tick(), 8, "{stage}");
                assert!(runtime.pending_intent.is_none(), "{stage}");
                let entries = read_journal_entries(&path).unwrap();
                let count = entries
                    .iter()
                    .filter(|entry| {
                        matches!(entry, JournalEntry::System { event }
                    if event.kind == (WorldEventKind::System { event: text.clone() }))
                    })
                    .count();
                assert_eq!(
                    count, 1,
                    "{stage}: recovery must not lose or duplicate the saved intent"
                );
                assert!(
                    !std::fs::read_to_string(&path)
                        .unwrap()
                        .contains("tail_hash")
                );
            }
        }
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn function_runtime_installed_guest_recovers_intent_exactly_once() {
        // Oracle: the write-ahead recovery state table, observed through an
        // installed guest rather than only journal contents. Its ASCII counter
        // increments only on world.intent.tick. Every crash cut must produce
        // exactly one guest effect, including after a second production reopen.
        use crate::world::{WorldEvent, WorldEventKind};
        use crate::world_compile::FunctionBinding;
        use crate::world_function_host::FunctionHost;
        use crate::world_function_host::tests::{Fault, artifact, counter, named_interface};
        use crate::world_function_tick::FunctionTickDriver;
        use crate::world_intent::IntentResolver;

        // Real Wasm ABI guest: scan system-event bytes for the intent tag.
        // No subscriptions/timers: crash positions are deterministic, not sleeps.
        let wasm = wat::parse_str(
            r#"
            (module
              (memory (export "memory") 1)
              (data (i32.const 64) "world.intent.tick")
              (global $heap (mut i32) (i32.const 4096))
              (func (export "plaza_alloc") (param $n i32) (result i32)
                (local $p i32)
                (local.set $p (global.get $heap))
                (global.set $heap (i32.add (global.get $heap) (local.get $n)))
                (local.get $p))
              (func (export "plaza_free") (param i32 i32))
              (func (export "plaza_init") (param i64) (result i32)
                (i32.store8 (i32.const 16) (i32.const 48)) (i32.const 16))
              (func (export "plaza_update")
                (param $m i32) (param $who i32) (param $p i32) (param $n i32)
                (result i32) (local $i i32) (local $j i32)
                (block $done (loop $scan
                  (br_if $done (i32.gt_u (i32.add (local.get $i) (i32.const 17)) (local.get $n)))
                  (local.set $j (i32.const 0))
                  (block $mismatch (loop $compare
                    (br_if $mismatch (i32.ne
                      (i32.load8_u (i32.add (i32.add (local.get $p) (local.get $i)) (local.get $j)))
                      (i32.load8_u (i32.add (i32.const 64) (local.get $j)))))
                    (local.set $j (i32.add (local.get $j) (i32.const 1)))
                    (br_if $compare (i32.lt_u (local.get $j) (i32.const 17)))
                    (i32.store8 (local.get $m) (i32.add (i32.load8_u (local.get $m)) (i32.const 1)))
                    (br $done)))
                  (local.set $i (i32.add (local.get $i) (i32.const 1)))
                  (br $scan)))
                (local.get $m))
              (func (export "plaza_view") (param $m i32) (result i32) (local.get $m))
              (func (export "plaza_out_len") (result i32) (i32.const 1))
              (func (export "plaza_snapshot") (param $m i32) (result i32) (local.get $m))
              (func (export "plaza_restore") (param $p i32) (param $n i32) (result i32)
                (if (i32.ne (local.get $n) (i32.const 1)) (then unreachable))
                (i32.store8 (i32.const 16) (i32.load8_u (local.get $p))) (i32.const 16)))
        "#,
        )
        .unwrap();
        let hash = module_hash(&wasm);
        let make = || {
            let blobs: iroh_blobs::api::Store = iroh_blobs::store::mem::MemStore::new().into();
            move |handle| WorldService::new(handle, Some("admin".to_owned())).with_blob_store(blobs)
        };

        for stage in ["prepared", "orphan_stamp", "delivered", "clean"] {
            let dir = TempDir::new().unwrap();
            let id = "installed-function-recovery";
            let open = || {
                open_world(
                    dir.path(),
                    id,
                    WorldLimits::default(),
                    RuntimeLimits::default(),
                    make(),
                )
            };
            let (svc, _) = open().await.unwrap();
            svc.install_wasm(Some("admin"), wasm.clone(), 0, &hash)
                .await
                .unwrap();
            let (_, viewer) = svc
                .world()
                .issue("viewer", WorldScopes::GUEST)
                .await
                .unwrap();
            assert_eq!(view(&svc, &viewer).await, "0");
            svc.world().shutdown().await.unwrap();
            drop(svc);

            let path = dir.path().join("journal.jsonl");
            let (mut journal, entries) =
                FileJournal::open_with_ack_mode(&path, id, JournalAckMode::Async).unwrap();
            let mut core = WorldCore::restore(id, WorldLimits::default(), entries)
                .unwrap()
                .core;
            let stamp = core.append_stamp();
            journal.append_batch(&[stamp.clone(), JournalEntry::System { event: WorldEvent {
                sequence: 0, participant_id: 0, kind: WorldEventKind::System {
                    event: serde_json::json!({"cap": "time.tick", "now": 123, "interval": 20}).to_string()
                }
            }}]).unwrap();
            core.note_append_stamp(&stamp);

            // Include a real persisted function artifact and mapped binding;
            // open_world must restore it, not just an empty resolver sidecar.
            let interface = named_interface("counter", "counter-u32");
            let mut driver = FunctionTickDriver::new(FunctionHost::new(
                crate::sandbox::SandboxLimits::default(),
            ));
            driver
                .host_mut()
                .set_expectation("alice", FunctionBinding::expecting(&interface));
            driver
                .host_mut()
                .publish(
                    "alice",
                    "counter",
                    &artifact(interface, counter(1, Fault::Healthy)),
                    0,
                )
                .unwrap();
            driver.host_mut().tick_boundary("alice", "counter");
            driver.bind("alice", "counter");
            let mut resolver = IntentResolver::new(7);
            let text = serde_json::json!({"cap": "world.intent.tick", "tick": 7,
                "intent_tick": resolver.close(), "function_submissions": []})
            .to_string();
            let position = journal.function_tick_position().unwrap();
            save_function_tick_runtime(
                dir.path(),
                &driver,
                &resolver,
                position,
                Some(text.clone()),
            )
            .unwrap();
            if stage != "prepared" {
                journal.append(&core.append_stamp()).unwrap();
            }
            if stage == "delivered" || stage == "clean" {
                journal
                    .append(&JournalEntry::System {
                        event: WorldEvent {
                            sequence: 0,
                            participant_id: 0,
                            kind: WorldEventKind::System {
                                event: text.clone(),
                            },
                        },
                    })
                    .unwrap();
            }
            if stage == "clean" {
                let position = journal.function_tick_position().unwrap();
                save_function_tick_runtime(dir.path(), &driver, &resolver, position, None).unwrap();
            }
            drop(journal);
            for reopen in 0..2 {
                let (svc, report) = open().await.unwrap();
                assert_eq!(report.program_error, None, "{stage}/{reopen}");
                assert_eq!(report.module_hash.as_deref(), Some(hash.as_str()));
                assert_eq!(
                    view(&svc, &viewer).await,
                    "1",
                    "{stage}/{reopen}: guest must consume the intent exactly once"
                );
                svc.world().shutdown().await.unwrap();
                drop(svc);
                let (mut journal, entries) = FileJournal::open(&path, id).unwrap();
                assert_eq!(
                    entries
                        .iter()
                        .filter(|entry| matches!(entry, JournalEntry::System { event }
                    if event.kind == (WorldEventKind::System { event: text.clone() })))
                        .count(),
                    1
                );
                let runtime = load_function_tick_runtime(
                    dir.path(),
                    crate::sandbox::SandboxLimits::default(),
                    &mut journal,
                )
                .unwrap()
                .unwrap();
                assert!(runtime.pending_intent.is_none());
                assert_eq!(runtime.resolver.open_tick(), 8);
                assert_eq!(runtime.driver.checkpoint_modules().len(), 1);
            }
        }
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn function_runtime_production_open_refuses_unprepared_or_conflicting_tick() {
        // Oracle: the protocol refuses an unmatched source tick or any effect
        // replacing a prepared intent; it never guesses by rerunning functions.
        use crate::world::{WorldEvent, WorldEventKind};
        use crate::world_function_host::FunctionHost;
        use crate::world_function_tick::FunctionTickDriver;
        use crate::world_intent::IntentResolver;
        for pending in [false, true] {
            let dir = TempDir::new().unwrap();
            let path = dir.path().join("journal.jsonl");
            let id = "function-gap";
            let (mut journal, entries) = FileJournal::open(&path, id).unwrap();
            let core = WorldCore::restore(id, WorldLimits::default(), entries)
                .unwrap()
                .core;
            let driver = FunctionTickDriver::new(FunctionHost::new(
                crate::sandbox::SandboxLimits::default(),
            ));
            let mut resolver = IntentResolver::new(7);
            let text = pending.then(|| {
                serde_json::json!({"cap": "world.intent.tick", "intent_tick": resolver.close()})
                    .to_string()
            });
            let position = journal.function_tick_position().unwrap();
            save_function_tick_runtime(dir.path(), &driver, &resolver, position, text).unwrap();
            journal.append_batch(&[core.append_stamp(), JournalEntry::System { event: WorldEvent {
                sequence: 0, participant_id: 0, kind: WorldEventKind::System {
                    event: serde_json::json!({"cap": "time.tick", "interval": 20, "now": 1}).to_string()
                }
            }}]).unwrap();
            drop(journal);
            let before = std::fs::read(&path).unwrap();
            let result = open_world(
                dir.path(),
                id,
                WorldLimits::default(),
                RuntimeLimits::default(),
                service(None),
            )
            .await;
            assert!(
                result.is_err(),
                "pending={pending}: ambiguous history must fail closed"
            );
            assert_eq!(std::fs::read(&path).unwrap(), before);
        }
    }

    #[cfg(all(feature = "sandbox-exec", unix))]
    #[tokio::test]
    async fn function_source_submission_updates_live_binding_and_preserves_prior_on_failure() {
        // Oracle: #5964 publish-then-swap contract. A real actor's next tick
        // activates server output; counter deltas identify the callable version.
        // The compiler fixture tests orchestration, not Roc language correctness.
        use crate::sandbox::SandboxLimits;
        use crate::world::{WorldEvent, WorldEventKind};
        use crate::world_compile::{Compiler, FunctionBinding, FunctionShape, FunctionSpec};
        use crate::world_function_host::tests::{Fault, artifact, counter, named_interface};
        use crate::world_function_host::{CallOutcome, FunctionHost};
        use crate::world_function_tick::FunctionTickDriver;
        use crate::world_intent::IntentResolver;
        use std::os::unix::fs::PermissionsExt;
        use std::time::Duration;

        // The live actor owns the exclusive journal writer lock. Read its
        // committed private checkpoint after a command barrier instead of
        // opening a second journal writer merely to observe the function host.
        fn observed_driver(dir: &Path) -> FunctionTickDriver {
            let saved: FunctionTickRuntimeSidecar =
                serde_json::from_slice(&function_publication_checkpoint(dir).unwrap()).unwrap();
            FunctionTickDriver::from_checkpoint(SandboxLimits::default(), saved.driver, |hash| {
                std::fs::read(
                    function_tick_module_path(&dir.join(FUNCTION_TICK_MODULE_DIR), hash).ok()?,
                )
                .ok()
            })
            .unwrap()
        }

        struct Ticker(tokio::sync::mpsc::UnboundedSender<()>);
        impl WorldProgram for Ticker {
            fn wants(&mut self) -> Result<Option<String>> {
                Ok(Some(r#"{"v":1,"subscribe":["time.tick:20"]}"#.to_owned()))
            }
            fn function_view(&mut self, _: &str, _: &str) -> Vec<u8> {
                b"tick".to_vec()
            }
            fn update(&mut self, event: &WorldEvent) -> Result<()> {
                if let WorldEventKind::System { event } = &event.kind {
                    if event.contains("world.intent.tick") {
                        let _ = self.0.send(());
                    }
                }
                Ok(())
            }
        }
        let dir = TempDir::new().unwrap();
        let tool = TempDir::new().unwrap();
        let platform = tool.path().join("platform");
        std::fs::create_dir_all(platform.join("targets/wasm32")).unwrap();
        std::fs::write(platform.join("platform.roc"), "platform fixture").unwrap();
        std::fs::write(platform.join("targets/wasm32/host.wasm"), b"fixture host").unwrap();
        std::fs::write(tool.path().join("two.wasm"), counter(2, Fault::Healthy)).unwrap();
        std::fs::write(
            tool.path().join("bad.wasm"),
            counter(9, Fault::RestoreTraps),
        )
        .unwrap();
        let roc = tool.path().join("roc");
        // The compiler runs with a cleared environment, so the fixture
        // names its tools by absolute path. They are looked up on this
        // process's PATH: the Nix build sandbox has no /bin/cat or
        // /bin/cp, and a fixture that silently copied nothing made the
        // compile read a missing module.
        let tool_path = |name: &str| {
            std::env::var_os("PATH")
                .and_then(|path| {
                    std::env::split_paths(&path)
                        .map(|dir| dir.join(name))
                        .find(|candidate| candidate.is_file())
                })
                .unwrap_or_else(|| std::path::Path::new("/bin").join(name))
        };
        std::fs::write(
            &roc,
            format!(
                r#"#!/bin/sh
if [ "$1" = version ]; then echo fixture-compiler; exit 0; fi
case "$({cat} main.roc)" in
  *compile-fails*) echo source-refused >&2; exit 1;;
  *restore-fails*) module='{tool}/bad.wasm';;
  *) module='{tool}/two.wasm';;
esac
for arg in "$@"; do case "$arg" in --output=*) {cp} "$module" "${{arg#--output=}}" || exit 1;; esac; done
"#,
                cat = tool_path("cat").display(),
                cp = tool_path("cp").display(),
                tool = tool.path().display(),
            ),
        )
        .unwrap();
        std::fs::set_permissions(&roc, std::fs::Permissions::from_mode(0o700)).unwrap();
        let compiler = Compiler::new(platform, roc.to_str().unwrap().to_owned()).unwrap();
        let spec = |marker: &str| FunctionSpec {
            function: "counter".to_owned(),
            files: vec![(
                "main.roc".to_owned(),
                format!("app [program] {{ pf: platform \"platform.roc\" }}\n# {marker}\n"),
            )],
            seed: 0,
            granted: vec![],
            shape: FunctionShape {
                input: "Str".to_owned(),
                output: "U32".to_owned(),
                state_schema: "counter-u32".to_owned(),
            },
        };
        let mut core = WorldCore::new(
            "source-live",
            WorldLimits {
                min_tick_ms: 20,
                ..WorldLimits::default()
            },
        )
        .unwrap();
        core.ledger
            .set_granted(std::collections::BTreeSet::from(["time.tick".to_owned()]));
        let (journal, _) =
            FileJournal::open(&dir.path().join("journal.jsonl"), "source-live").unwrap();
        let (tx, mut ticks) = tokio::sync::mpsc::unbounded_channel();
        let handle =
            WorldHandle::spawn_durable(core, Box::new(Ticker(tx)), Some(Box::new(journal)));
        let svc = WorldService::new(handle, Some("admin".to_owned())).with_compiler(compiler);
        let interface = named_interface("counter", "counter-u32");
        let mut driver = FunctionTickDriver::new(FunctionHost::new(SandboxLimits::default()));
        driver
            .host_mut()
            .set_expectation("alice", FunctionBinding::expecting(&interface));
        driver
            .host_mut()
            .publish(
                "alice",
                "counter",
                &artifact(interface, counter(1, Fault::Healthy)),
                0,
            )
            .unwrap();
        driver.host_mut().tick_boundary("alice", "counter");
        driver.bind("alice", "counter");
        svc.world()
            .install_function_tick_runtime(driver, IntentResolver::new(1))
            .await
            .unwrap();
        let before_install = svc.world().active_install().await.unwrap();
        assert!(
            svc.compile_and_publish_function(Some("wrong"), "alice", &spec("two"))
                .await
                .is_err()
        );
        assert!(
            svc.compile_and_publish_function(Some("admin"), "bob", &spec("two"))
                .await
                .is_err()
        );
        // Red before implementation: the old server has no source publication path.
        svc.compile_and_publish_function(Some("admin"), "alice", &spec("two"))
            .await
            .unwrap();
        // No participant presence yet: publication cannot activate before a tick.
        let mut pending_driver = observed_driver(dir.path());
        assert!(
            pending_driver
                .host()
                .registry()
                .pending("alice", "counter")
                .is_some()
        );
        let mut old_call = || match pending_driver.host_mut().call("alice", "counter", b"tick") {
            CallOutcome::Returned { output, .. } => u32::from_le_bytes(output.try_into().unwrap()),
            other => panic!("before tick: {other:?}"),
        };
        let first = old_call();
        assert_eq!(
            old_call() - first,
            1,
            "pending code must not be callable before the tick"
        );
        drop(pending_driver);
        // Refusals cannot supersede the already pending healthy candidate.
        let mut widened = spec("two");
        widened.granted.push("http.fetch".to_owned());
        assert!(
            svc.compile_and_publish_function(Some("admin"), "alice", &widened)
                .await
                .is_err()
        );
        let mut mismatch = spec("two");
        mismatch.shape.state_schema = "another-schema".to_owned();
        assert!(
            svc.compile_and_publish_function(Some("admin"), "alice", &mismatch)
                .await
                .is_err()
        );
        let modules = dir.path().join(FUNCTION_TICK_MODULE_DIR);
        let saved_modules = dir.path().join("saved-function-modules");
        let sidecar_before = function_publication_checkpoint(dir.path()).unwrap();
        std::fs::rename(&modules, &saved_modules).unwrap();
        std::fs::write(&modules, b"placement fault").unwrap();
        let refused = svc
            .compile_and_publish_function(Some("admin"), "alice", &spec("restore-fails"))
            .await;
        assert!(refused.unwrap_err().contains("place function artifact"));
        assert_eq!(
            function_publication_checkpoint(dir.path()).unwrap(),
            sidecar_before
        );
        std::fs::remove_file(&modules).unwrap();
        std::fs::rename(&saved_modules, &modules).unwrap();
        for marker in ["healthy", "compile-fails", "restore-fails"] {
            if marker != "healthy" {
                let result = svc
                    .compile_and_publish_function(Some("admin"), "alice", &spec(marker))
                    .await;
                assert_eq!(result.is_err(), marker == "compile-fails");
            }
            // Presence is currently off and the previous command barrier
            // completed: discard older tick notifications before this window.
            while ticks.try_recv().is_ok() {}
            svc.world().presence(1, true).await;
            tokio::time::timeout(Duration::from_secs(5), ticks.recv())
                .await
                .unwrap()
                .unwrap();
            svc.world().presence(1, false).await;
            // A command round trip is a barrier after tick persistence.
            assert_eq!(svc.world().active_install().await.unwrap(), before_install);
            let mut observed = observed_driver(dir.path());
            assert!(
                observed
                    .host()
                    .registry()
                    .pending("alice", "counter")
                    .is_none(),
                "{marker}: candidate must have crossed the activation boundary"
            );
            let mut call = || match observed.host_mut().call("alice", "counter", b"tick") {
                CallOutcome::Returned { output, .. } => {
                    u32::from_le_bytes(output.try_into().unwrap())
                }
                other => panic!("{marker}: {other:?}"),
            };
            let first = call();
            assert_eq!(
                call() - first,
                2,
                "{marker}: prior callable must survive failure"
            );
        }
        svc.world().shutdown().await.unwrap();
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn world_actor_function_runtime_survives_restart() {
        // Oracle: the function tick state machine's contract from #5964
        // §3.2/§4. After one successful call and one trap, a strike limit
        // of one suspends the binding. A durable restart must restore that
        // suspension and resolver tick position: the next actor tick is 3,
        // the function view is not called again, and the journal contains
        // exactly one resolved function tick per delivered time tick.
        use crate::sandbox::SandboxLimits;
        use crate::world::{WorldEvent, WorldEventKind};
        use crate::world_compile::FunctionBinding;
        use crate::world_function_host::FunctionHost;
        use crate::world_function_host::tests::{Fault, artifact, counter, named_interface};
        use crate::world_function_tick::FunctionTickDriver;
        use crate::world_intent::IntentResolver;
        use std::time::Duration;

        const WORLD_ID: &str = "function-runtime-restart";

        struct Probe {
            views: Arc<AtomicUsize>,
            intent_ticks: Arc<Mutex<Vec<u64>>>,
        }

        impl WorldProgram for Probe {
            fn update(&mut self, event: &WorldEvent) -> Result<()> {
                let WorldEventKind::System { event } = &event.kind else {
                    return Ok(());
                };
                let Ok(value) = serde_json::from_str::<serde_json::Value>(event) else {
                    return Ok(());
                };
                if value["cap"] == "world.intent.tick"
                    && let Some(tick) = value["intent_tick"]["tick_id"].as_u64()
                {
                    self.intent_ticks.lock().unwrap().push(tick);
                }
                Ok(())
            }

            fn wants(&mut self) -> Result<Option<String>> {
                Ok(Some(
                    serde_json::json!({"v": 1, "subscribe": ["time.tick:20"]}).to_string(),
                ))
            }

            fn function_view(&mut self, user: &str, binding: &str) -> Vec<u8> {
                assert_eq!((user, binding), ("alice", "counter"));
                if self.views.fetch_add(1, Ordering::SeqCst) == 1 {
                    Vec::new()
                } else {
                    b"tick".to_vec()
                }
            }
        }

        fn program(
            views: Arc<AtomicUsize>,
            intent_ticks: Arc<Mutex<Vec<u64>>>,
        ) -> Box<dyn WorldProgram> {
            Box::new(Probe {
                views,
                intent_ticks,
            })
        }

        fn driver() -> FunctionTickDriver {
            let interface = named_interface("counter", "counter-u32");
            let mut driver = FunctionTickDriver::new(FunctionHost::new(SandboxLimits::default()));
            driver.set_strike_limit(1);
            driver
                .host_mut()
                .set_expectation("alice", FunctionBinding::expecting(&interface));
            driver
                .host_mut()
                .publish(
                    "alice",
                    "counter",
                    &artifact(interface, counter(1, Fault::UpdateTrapsOnEmpty)),
                    0,
                )
                .unwrap();
            let _ = driver.host_mut().tick_boundary("alice", "counter");
            driver.bind("alice", "counter");
            driver
        }

        let dir = TempDir::new().unwrap();
        let journal_path = dir.path().join("journal.jsonl");
        let views = Arc::new(AtomicUsize::new(0));
        let intent_ticks = Arc::new(Mutex::new(Vec::new()));
        let limits = WorldLimits {
            min_tick_ms: 20,
            ..WorldLimits::default()
        };
        let mut core = WorldCore::new(WORLD_ID, limits.clone()).unwrap();
        core.ledger
            .set_granted(std::collections::BTreeSet::from(["time.tick".to_owned()]));
        let (journal, _) = FileJournal::open(&journal_path, WORLD_ID).unwrap();
        let mut live = crate::world::WorldActor::for_test(
            core,
            program(views.clone(), intent_ticks.clone()),
            Some(Box::new(journal)),
        );
        live.after_change().await;
        let (reply, response) = tokio::sync::oneshot::channel();
        live.handle(crate::world::WorldCommand::InstallFunctionTickRuntime {
            driver: driver(),
            resolver: IntentResolver::new(1),
            reply,
        })
        .await;
        response.await.unwrap().unwrap();
        live.handle(crate::world::WorldCommand::Presence {
            participant: 1,
            joined: true,
        })
        .await;
        for _ in 0..2 {
            tokio::time::sleep(Duration::from_millis(25)).await;
            live.fire_ticks().await;
        }
        assert_eq!(views.load(Ordering::SeqCst), 2);
        assert_eq!(*intent_ticks.lock().unwrap(), [1, 2]);
        let interface = named_interface("counter", "counter-u32");
        live.function_tick_driver
            .as_mut()
            .unwrap()
            .host_mut()
            .publish(
                "alice",
                "counter",
                &artifact(interface, counter(2, Fault::Healthy)),
                0,
            )
            .unwrap();
        live.persist_function_tick_runtime().unwrap();
        drop(live);

        let (journal, entries) = FileJournal::open(&journal_path, WORLD_ID).unwrap();
        let mut restored = WorldCore::restore(WORLD_ID, limits, entries).unwrap();
        restored
            .core
            .ledger
            .set_granted(std::collections::BTreeSet::from(["time.tick".to_owned()]));
        let mut reopened = crate::world::WorldActor::for_test(
            restored.core,
            program(views.clone(), intent_ticks.clone()),
            Some(Box::new(journal)),
        );
        reopened.after_change().await;
        reopened
            .handle(crate::world::WorldCommand::Presence {
                participant: 1,
                joined: true,
            })
            .await;
        let restored_checkpoint = serde_json::to_value(
            reopened
                .function_tick_driver
                .as_ref()
                .expect("actor restored its function mapper")
                .checkpoint(),
        )
        .unwrap();
        assert_eq!(restored_checkpoint["strike_limit"], 1);
        assert_eq!(restored_checkpoint["bindings"][0]["record"]["strikes"], 1);
        assert_eq!(
            restored_checkpoint["bindings"][0]["record"]["suspended"],
            true
        );
        assert_eq!(
            restored_checkpoint["host"]["bindings"][0]["active"]["version"],
            1
        );
        assert!(restored_checkpoint["host"]["bindings"][0]["active"]["last_good"].is_array());
        assert_eq!(
            restored_checkpoint["host"]["bindings"][0]["pending"]["version"],
            2
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
        reopened.fire_ticks().await;
        assert_eq!(
            *intent_ticks.lock().unwrap(),
            [1, 2, 3],
            "a restart resumes at the next resolver tick without duplicate delivery"
        );
        assert_eq!(
            views.load(Ordering::SeqCst),
            3,
            "the restored pending version activates and invokes the binding once"
        );
        let resumed =
            serde_json::to_value(reopened.function_tick_driver.as_ref().unwrap().checkpoint())
                .unwrap();
        assert_eq!(resumed["host"]["bindings"][0]["active"]["version"], 2);
        assert_eq!(
            resumed["host"]["bindings"][0]["active"]["last_good"],
            serde_json::json!([3, 0, 0, 0]),
            "the pending module resumes from the active version's last-good snapshot"
        );
        let journal_text = std::fs::read_to_string(&journal_path).unwrap();
        assert!(journal_text.contains("world.intent.tick"));
        assert!(
            !journal_text.contains("function_tick_runtime") && !journal_text.contains("last_good"),
            "private runtime checkpoints stay out of the participant-visible journal"
        );
        let (module_hash, module_bytes) = reopened
            .function_tick_driver
            .as_ref()
            .unwrap()
            .checkpoint_modules()
            .into_iter()
            .next()
            .unwrap();
        let module_path = dir
            .path()
            .join(FUNCTION_TICK_MODULE_DIR)
            .join(format!("{module_hash}.wasm"));
        std::fs::remove_file(&module_path).unwrap();
        assert!(
            load_function_tick_runtime(
                dir.path(),
                SandboxLimits::default(),
                reopened.journal.as_mut().unwrap().as_mut()
            )
            .is_err(),
            "restore refuses a missing content-addressed function module"
        );
        std::fs::write(&module_path, b"mismatched module bytes").unwrap();
        assert!(
            load_function_tick_runtime(
                dir.path(),
                SandboxLimits::default(),
                reopened.journal.as_mut().unwrap().as_mut()
            )
            .is_err(),
            "restore refuses module bytes that do not match their checkpoint hash"
        );
        std::fs::write(&module_path, module_bytes).unwrap();
        drop(reopened);
    }

    #[tokio::test]
    async fn sharing_settings_survive_a_restart() {
        let dir = TempDir::new().unwrap();
        let open = || {
            open_world(
                dir.path(),
                "lobby",
                WorldLimits::default(),
                RuntimeLimits::default(),
                service(None),
            )
        };
        let (svc, _) = open().await.unwrap();
        svc.world()
            .set_isolation(Authority::Admin, Isolation::Unisolated)
            .await
            .unwrap();
        svc.world()
            .set_cross_world_write(Authority::Admin, true)
            .await
            .unwrap();
        svc.world()
            .force_cross_world_write(Authority::Admin)
            .await
            .unwrap();
        svc.world()
            .set_file_scope(Authority::Admin, FileScope::Unrestricted, Some(true))
            .await
            .unwrap();
        let before = svc.world().policy().await.unwrap();
        assert!(before.cross_world_write && before.cross_world_forced);
        assert!(before.file_write_override);
        svc.world().shutdown().await.unwrap();

        let (svc, _) = open().await.unwrap();
        assert_eq!(svc.world().policy().await.unwrap(), before);
    }

    #[tokio::test]
    async fn execution_profile_survives_restart_and_current_server_limits_win() {
        let dir = TempDir::new().unwrap();
        let mut tighter_server = RuntimeLimits::default();
        tighter_server.native.cpu_seconds = 2;
        let open = |runtime| {
            open_world(
                dir.path(),
                "profiled",
                WorldLimits::default(),
                runtime,
                move |handle| {
                    WorldService::new(handle, Some("admin".to_owned())).with_runtime_limits(runtime)
                },
            )
        };
        let (service, _) = open(RuntimeLimits::default()).await.unwrap();
        let requested = crate::world_limits::WorldExecutionProfile {
            native_cpu_seconds: Some(100),
            ..Default::default()
        };
        service
            .set_execution_profile(Some("admin"), requested)
            .await
            .unwrap();
        service.world().shutdown().await.unwrap();

        let (service, _) = open(tighter_server).await.unwrap();
        assert_eq!(
            service.world().execution_profile().await.unwrap(),
            requested
        );
        assert_eq!(
            requested
                .resolve(tighter_server)
                .unwrap()
                .native
                .cpu_seconds,
            2,
            "a persisted request must not raise the new server's hard ceiling"
        );
    }

    #[tokio::test]
    async fn presentation_policy_is_admin_only_and_survives_restart() {
        // #14731 slice 2b: the policy is journaled before the reply, the
        // journal header is raised to the version that names the entry,
        // and a reopened world reads the same policy.
        let dir = TempDir::new().unwrap();
        let open = || {
            open_world(
                dir.path(),
                "presented",
                WorldLimits::default(),
                RuntimeLimits::default(),
                |handle| WorldService::new(handle, Some("admin".to_owned())),
            )
        };
        let policy = id_core::presentation_policy::PresentationPolicy::from_json(
            r#"{"filters":{"disguise":"allow"},"shaders":{"enabled":true}}"#,
        )
        .unwrap();
        let (service, _) = open().await.unwrap();
        let refused = service
            .set_presentation_policy(Some("wrong"), policy.clone())
            .await
            .unwrap_err();
        assert!(refused.to_string().contains("admin denied"), "{refused:#}");
        assert_eq!(
            service.presentation_policy().await.unwrap(),
            id_core::presentation_policy::PresentationPolicy::default()
        );
        assert_eq!(
            service
                .set_presentation_policy(Some("admin"), policy.clone())
                .await
                .unwrap(),
            policy
        );
        service.world().shutdown().await.unwrap();

        let (service, _) = open().await.unwrap();
        assert_eq!(service.presentation_policy().await.unwrap(), policy);
        service.world().shutdown().await.unwrap();
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn a_lower_server_ceiling_refuses_a_restored_grant_and_the_default_keeps_it() {
        // Lounge subscribes to `time.tick` in every `wants`, so the restored
        // instance decides that grant on the real restore path.
        async fn open_lounge(dir: &Path, limits: WorldLimits) -> WorldService {
            let blobs: iroh_blobs::api::Store = iroh_blobs::store::mem::MemStore::new().into();
            let (service, _) = open_world(
                dir,
                "ceilinged",
                limits,
                RuntimeLimits::default(),
                move |handle| {
                    WorldService::new(handle, Some("admin".to_owned())).with_blob_store(blobs)
                },
            )
            .await
            .unwrap();
            service
        }
        let wasm = include_bytes!("../../../examples/lounge/lounge.wasm").to_vec();
        let hash = module_hash(&wasm);
        let dir = TempDir::new().unwrap();

        let service = open_lounge(dir.path(), WorldLimits::default()).await;
        service
            .install_wasm(Some("admin"), wasm, 1, &hash)
            .await
            .unwrap();
        service
            .world()
            .update_caps(vec!["time.tick".to_owned()], Vec::new())
            .await
            .unwrap();
        service.world().shutdown().await.unwrap();

        let without_tick: std::collections::BTreeSet<String> = crate::world_caps::catalog_names()
            .into_iter()
            .filter(|name| name != "time.tick")
            .collect();
        let lower = WorldLimits {
            server_caps: without_tick,
            ..WorldLimits::default()
        };
        let service = open_lounge(dir.path(), lower).await;
        let report = service.world().caps_report().await.unwrap();
        assert!(
            report.granted.contains(&"time.tick".to_owned()),
            "the grant is kept"
        );
        assert!(!report.effective.contains(&"time.tick".to_owned()));
        assert!(
            report
                .usage
                .get("time.tick")
                .is_some_and(|usage| usage.denied > 0),
            "{report:?}"
        );
        service.world().shutdown().await.unwrap();

        let service = open_lounge(dir.path(), WorldLimits::default()).await;
        let report = service.world().caps_report().await.unwrap();
        assert!(report.effective.contains(&"time.tick".to_owned()));
        assert!(
            report
                .usage
                .get("time.tick")
                .is_some_and(|usage| usage.allowed > 0 && usage.denied == 0),
            "{report:?}"
        );
        service.world().shutdown().await.unwrap();
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn restored_program_uses_the_current_server_runtime_ceiling() {
        use iroh_blobs::store::mem::MemStore;

        let wasm = include_bytes!("../../../examples/roc-counter/counter.wasm").to_vec();
        let hash = module_hash(&wasm);
        let dir = TempDir::new().unwrap();
        let blobs: iroh_blobs::api::Store = MemStore::new().into();
        let (service, _) = open_world(
            dir.path(),
            "profiled-restore",
            WorldLimits::default(),
            RuntimeLimits::default(),
            move |handle| {
                WorldService::new(handle, Some("admin".to_owned()))
                    .with_blob_store(blobs)
                    .with_runtime_limits(RuntimeLimits::default())
            },
        )
        .await
        .unwrap();

        service
            .set_execution_profile(
                Some("admin"),
                crate::world_limits::WorldExecutionProfile {
                    wasm_fuel: Some(u64::MAX),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        service
            .install_wasm(Some("admin"), wasm, 1, &hash)
            .await
            .unwrap();
        service.world().shutdown().await.unwrap();

        let constrained_server = RuntimeLimits {
            sandbox: crate::sandbox::SandboxLimits {
                fuel: 1,
                ..crate::sandbox::SandboxLimits::default()
            },
            ..RuntimeLimits::default()
        };
        let fresh_blobs: iroh_blobs::api::Store = MemStore::new().into();
        let (restored, report) = open_world(
            dir.path(),
            "profiled-restore",
            WorldLimits::default(),
            constrained_server,
            move |handle| {
                WorldService::new(handle, Some("admin".to_owned()))
                    .with_blob_store(fresh_blobs)
                    .with_runtime_limits(constrained_server)
            },
        )
        .await
        .unwrap();

        assert_eq!(report.module_hash.as_deref(), Some(hash.as_str()));
        assert!(
            report.program_error.is_some(),
            "restoration should use the server's stricter fuel ceiling"
        );
        assert_eq!(restored.active_module_hash().await, None);
    }

    #[tokio::test]
    async fn chat_and_capabilities_survive_a_restart() {
        let dir = TempDir::new().unwrap();
        let (svc, report) = open_world(
            dir.path(),
            "lobby",
            WorldLimits::default(),
            RuntimeLimits::default(),
            service(None),
        )
        .await
        .unwrap();
        assert_eq!(report.sequence, 0);
        let (_, ann) = svc.world().issue("ann", WorldScopes::GUEST).await.unwrap();
        let (bob_p, bob) = svc.world().issue("bob", WorldScopes::GUEST).await.unwrap();
        svc.world().chat(ann.clone(), "first").await.unwrap();
        svc.world().chat(bob.clone(), "second").await.unwrap();
        assert!(svc.world().revoke(bob_p.id).await.unwrap());
        svc.world().shutdown().await.unwrap();

        let (svc, report) = open_world(
            dir.path(),
            "lobby",
            WorldLimits::default(),
            RuntimeLimits::default(),
            service(None),
        )
        .await
        .unwrap();
        assert_eq!(report.sequence, 2);
        let snapshot = svc.world().snapshot(ann.clone()).await.unwrap();
        let text = serde_json::to_string(&snapshot.events).unwrap();
        assert!(text.contains("first") && text.contains("second"));
        assert!(
            svc.world().snapshot(bob).await.is_err(),
            "revocation is durable"
        );
        // New participants never reuse an old ID.
        let (carl, _) = svc.world().issue("carl", WorldScopes::GUEST).await.unwrap();
        assert_eq!(carl.id, 3);
        let event = svc.world().chat(ann, "third").await.unwrap();
        assert_eq!(event.sequence, 3);
    }

    #[test]
    fn journal_never_contains_capability_secrets() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        let (mut journal, _) = FileJournal::open(&path, "w").unwrap();
        let mut core = WorldCore::new("w", WorldLimits::default()).unwrap();
        let (participant, token) = core
            .issue_capability("ann", WorldScopes::GUEST, CapabilityBounds::default())
            .unwrap();
        journal
            .append(&JournalEntry::Issued {
                issued_at: None,
                participant,
                digest: "00".repeat(32),
                scopes: WorldScopes::GUEST.bits(),
                parent: None,
                expires_at: None,
                uses: None,
                used: 0,
                subject: None,
            })
            .unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let secret = token.expose().split_once('.').unwrap().1;
        assert!(!text.contains(secret));
    }

    #[tokio::test]
    async fn a_revoked_delegation_subtree_stays_revoked_after_restart() {
        let dir = TempDir::new().unwrap();
        let (svc, _) = open_world(
            dir.path(),
            "lobby",
            WorldLimits::default(),
            RuntimeLimits::default(),
            service(None),
        )
        .await
        .unwrap();
        let (owner, owner_token) = svc.world().issue("ann", WorldScopes::ALL).await.unwrap();
        let (_, child_token) = svc
            .world()
            .attenuate(
                owner_token.clone(),
                WorldScopes::JOIN.union(WorldScopes::DELEGATE),
                CapabilityBounds::default(),
                "bo",
            )
            .await
            .unwrap();
        let (_, grandchild_token) = svc
            .world()
            .attenuate(
                child_token.clone(),
                WorldScopes::JOIN,
                CapabilityBounds::default(),
                "cy",
            )
            .await
            .unwrap();
        let (_, bob_token) = svc.world().issue("dee", WorldScopes::GUEST).await.unwrap();
        assert!(svc.world().revoke(owner.id).await.unwrap());
        svc.world().shutdown().await.unwrap();

        let (svc, _) = open_world(
            dir.path(),
            "lobby",
            WorldLimits::default(),
            RuntimeLimits::default(),
            service(None),
        )
        .await
        .unwrap();
        for token in [owner_token, child_token, grandchild_token] {
            assert!(svc.world().snapshot(token).await.is_err());
        }
        assert!(svc.world().snapshot(bob_token).await.is_ok());
    }

    #[tokio::test]
    async fn attenuated_capability_secrets_never_reach_the_journal() {
        let dir = TempDir::new().unwrap();
        let (svc, _) = open_world(
            dir.path(),
            "lobby",
            WorldLimits::default(),
            RuntimeLimits::default(),
            service(None),
        )
        .await
        .unwrap();
        let (owner, owner_token) = svc.world().issue("ann", WorldScopes::ALL).await.unwrap();
        let (_, child_token) = svc
            .world()
            .attenuate(
                owner_token.clone(),
                WorldScopes::JOIN.union(WorldScopes::DELEGATE),
                CapabilityBounds::default(),
                "bo",
            )
            .await
            .unwrap();
        assert!(svc.world().revoke(owner.id).await.unwrap());
        svc.world().shutdown().await.unwrap();

        let journal = std::fs::read_to_string(dir.path().join("journal.jsonl")).unwrap();
        assert!(journal.contains("revoked"), "revocation is journaled");
        for token in [&owner_token, &child_token] {
            let secret = token.expose().split_once('.').unwrap().1;
            assert!(
                !journal.contains(secret),
                "a capability secret was journaled"
            );
        }
    }

    #[test]
    fn torn_final_entry_is_dropped_but_mid_file_corruption_is_refused() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        drop(FileJournal::open(&path, "w").unwrap());
        let good = std::fs::read(&path).unwrap();

        let mut torn = good.clone();
        torn.extend_from_slice(b"{\"entry\":\"revoked\",\"partic");
        std::fs::write(&path, &torn).unwrap();
        let (_, entries) = FileJournal::open(&path, "w").unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(std::fs::read(&path).unwrap(), good, "torn tail truncated");

        let mut corrupt = good.clone();
        corrupt.extend_from_slice(b"garbage\n");
        corrupt.extend_from_slice(&good);
        std::fs::write(&path, &corrupt).unwrap();
        let err = FileJournal::open(&path, "w").unwrap_err();
        assert!(err.to_string().contains("corrupt"), "{err:#}");
    }

    #[test]
    fn blank_lines_before_between_and_after_entries_are_skipped() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        drop(FileJournal::open(&path, "w").unwrap());
        let created = std::fs::read(&path).unwrap();
        let revoked = serde_json::to_vec(&JournalEntry::Revoked {
            revoked_at: None,
            participant_id: 1,
            by: None,
        })
        .unwrap();

        let mut with_blanks = b"\n".to_vec();
        with_blanks.extend_from_slice(&created);
        with_blanks.extend_from_slice(b"\n");
        with_blanks.extend_from_slice(&revoked);
        with_blanks.extend_from_slice(b"\n\n");
        std::fs::write(&path, &with_blanks).unwrap();

        let (_, entries) = FileJournal::open(&path, "w").unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(std::fs::read(&path).unwrap(), with_blanks);
    }

    #[test]
    fn a_terminated_entry_this_binary_cannot_read_is_refused_not_dropped() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        drop(FileJournal::open(&path, "w").unwrap());
        let good = std::fs::read(&path).unwrap();

        // An entry from a newer binary, fully written, as the final line.
        let mut newer = good.clone();
        newer.extend_from_slice(b"{\"entry\":\"future_variant\",\"x\":1}\n");
        std::fs::write(&path, &newer).unwrap();
        let err = FileJournal::open(&path, "w").unwrap_err();
        assert!(err.to_string().contains("corrupt"), "{err:#}");
        assert_eq!(
            std::fs::read(&path).unwrap(),
            newer,
            "the unreadable entry is left in place, not truncated"
        );
    }

    #[tokio::test]
    async fn a_journal_for_another_world_is_refused() {
        let dir = TempDir::new().unwrap();
        // Capture the first world's handle so it can be shut down
        // explicitly: dropping the service alone leaves its actor -
        // and the actor's journal ownership (#8459) - alive, so the
        // second open would be refused as a concurrent open instead
        // of reaching the belongs-to check below.
        let first_handle = std::sync::Arc::new(std::sync::Mutex::new(None));
        let captured = first_handle.clone();
        drop(
            open_world(
                dir.path(),
                "one",
                WorldLimits::default(),
                RuntimeLimits::default(),
                move |handle| {
                    *captured.lock().unwrap() = Some(handle.clone());
                    service(None)(handle)
                },
            )
            .await
            .unwrap(),
        );
        first_handle
            .lock()
            .unwrap()
            .take()
            .unwrap()
            .shutdown()
            .await
            .unwrap();
        let err = open_world(
            dir.path(),
            "two",
            WorldLimits::default(),
            RuntimeLimits::default(),
            service(None),
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("belongs to world"), "{err:#}");
    }

    #[test]
    fn module_dir_rejects_tampered_files_and_bad_hashes() {
        let dir = TempDir::new().unwrap();
        let modules = ModuleDir::new(dir.path().join("modules"));
        let hash = modules.save(b"\0asm\x01\0\0\0").unwrap();
        assert_eq!(modules.load(&hash).unwrap(), b"\0asm\x01\0\0\0");
        std::fs::write(
            dir.path().join("modules").join(format!("{hash}.wasm")),
            b"x",
        )
        .unwrap();
        assert!(modules.load(&hash).is_err());
        assert!(modules.load("../../etc/passwd").is_err());
    }

    #[test]
    fn module_dir_save_round_trips_across_handles() {
        let dir = TempDir::new().unwrap();
        let modules = ModuleDir::new(dir.path().join("modules"));
        let wasm = b"\0asm\x01\0\0\0";
        let hash = modules.save(wasm).unwrap();
        // A fresh handle over the same directory observes the save. This is
        // the post-crash restore shape: `Ok(hash)` means the module is
        // loadable, never a journal reference to a missing file.
        let reopened = ModuleDir::new(dir.path().join("modules"));
        assert_eq!(reopened.load(&hash).unwrap(), wasm);
        // Re-saving an installed module is idempotent.
        assert_eq!(modules.save(wasm).unwrap(), hash);
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn roc_program_state_is_rebuilt_by_replay() {
        let wasm = include_bytes!("../../../examples/roc-counter/counter.wasm").to_vec();
        let dir = TempDir::new().unwrap();
        let blobs: iroh_blobs::api::Store = iroh_blobs::store::mem::MemStore::new().into();
        let make = |blobs: iroh_blobs::api::Store| {
            move |handle| WorldService::new(handle, Some("admin".to_owned())).with_blob_store(blobs)
        };
        let (svc, _) = open_world(
            dir.path(),
            "lobby",
            WorldLimits::default(),
            RuntimeLimits::default(),
            make(blobs.clone()),
        )
        .await
        .unwrap();
        let hash = module_hash(&wasm);
        svc.install_wasm(Some("admin"), wasm, 42, &hash)
            .await
            .unwrap();
        let (_, ann) = svc.world().issue("ann", WorldScopes::GUEST).await.unwrap();
        for _ in 0..3 {
            svc.world()
                .input(ann.clone(), b"inc".to_vec())
                .await
                .unwrap();
        }
        svc.world().chat(ann.clone(), "hi").await.unwrap();
        assert!(view(&svc, &ann).await.contains("count=3"));
        svc.world().shutdown().await.unwrap();

        let fresh_blobs: iroh_blobs::api::Store = iroh_blobs::store::mem::MemStore::new().into();
        let (svc, report) = open_world(
            dir.path(),
            "lobby",
            WorldLimits::default(),
            RuntimeLimits::default(),
            make(fresh_blobs),
        )
        .await
        .unwrap();
        assert_eq!(report.program_error, None);
        assert_eq!(report.replayed_inputs, 3);
        assert_eq!(report.module_hash.as_deref(), Some(hash.as_str()));
        assert!(
            view(&svc, &ann).await.contains("count=3"),
            "state rebuilt by replay"
        );
        assert_eq!(
            svc.active_module_hash().await.as_deref(),
            Some(hash.as_str()),
            "the restored module is downloadable again"
        );
        svc.world()
            .input(ann.clone(), b"inc".to_vec())
            .await
            .unwrap();
        assert!(view(&svc, &ann).await.contains("count=4"));
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn a_native_world_installs_and_plays_in_process() {
        let wasm = include_bytes!("../../../examples/roc-counter/counter-native").to_vec();
        let dir = TempDir::new().unwrap();
        let blobs: iroh_blobs::api::Store = iroh_blobs::store::mem::MemStore::new().into();
        let make = |blobs: iroh_blobs::api::Store| {
            move |handle| {
                WorldService::new(handle, Some("admin".to_owned()))
                    .with_blob_store(blobs)
                    .with_native_enabled()
            }
        };
        let (svc, _) = open_world(
            dir.path(),
            "lobby",
            WorldLimits::default(),
            RuntimeLimits::default(),
            make(blobs.clone()),
        )
        .await
        .unwrap();
        let hash = module_hash(&wasm);
        svc.install_wasm(Some("admin"), wasm, 7, &hash)
            .await
            .unwrap();
        let (_, ann) = svc.world().issue("ann", WorldScopes::GUEST).await.unwrap();
        // The actor reads records and wants right after install, like it
        // does in production.
        let records = svc.world().records().1;
        assert_eq!(
            records.get("count").and_then(serde_json::Value::as_i64),
            Some(0)
        );
        let _wants = svc.world().caps_report().await.unwrap();
        svc.world()
            .input(ann.clone(), b"inc".to_vec())
            .await
            .unwrap();
        assert!(view(&svc, &ann).await.contains("count=1"));
        svc.world().shutdown().await.unwrap();
    }

    fn journal_entries(dir: &Path) -> Vec<JournalEntry> {
        std::fs::read_to_string(dir.join("journal.jsonl"))
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn the_journal_is_trimmed_behind_a_checkpoint_and_restart_resumes_from_it() {
        let wasm = include_bytes!("../../../examples/roc-counter/counter.wasm").to_vec();
        let dir = TempDir::new().unwrap();
        let blobs: iroh_blobs::api::Store = iroh_blobs::store::mem::MemStore::new().into();
        let limits = WorldLimits {
            checkpoint_every: 5,
            ..WorldLimits::default()
        };
        let make = |blobs: iroh_blobs::api::Store| {
            move |handle| WorldService::new(handle, Some("admin".to_owned())).with_blob_store(blobs)
        };
        let (svc, _) = open_world(
            dir.path(),
            "lobby",
            limits.clone(),
            RuntimeLimits::default(),
            make(blobs.clone()),
        )
        .await
        .unwrap();
        let hash = module_hash(&wasm);
        svc.install_wasm(Some("admin"), wasm, 42, &hash)
            .await
            .unwrap();
        let (_, ann) = svc.world().issue("ann", WorldScopes::GUEST).await.unwrap();
        let (bob_participant, bob) = svc.world().issue("bob", WorldScopes::GUEST).await.unwrap();
        for _ in 0..13 {
            svc.world()
                .input(ann.clone(), b"inc".to_vec())
                .await
                .unwrap();
        }
        svc.world().chat(ann.clone(), "hi").await.unwrap();
        assert!(svc.world().revoke(bob_participant.id).await.unwrap());
        assert!(view(&svc, &ann).await.contains("count=13"));
        let sequence = svc
            .world()
            .snapshot(ann.clone())
            .await
            .unwrap()
            .current_sequence;
        svc.world().shutdown().await.unwrap();

        // 13 inputs + install + chat, yet the journal is a handful of lines.
        let entries = journal_entries(dir.path());
        let checkpoints = entries
            .iter()
            .filter(|entry| matches!(entry, JournalEntry::Checkpoint { .. }))
            .count();
        let committed = entries
            .iter()
            .filter(|entry| matches!(entry, JournalEntry::Committed { .. }))
            .count();
        assert_eq!(checkpoints, 1, "{entries:?}");
        assert!(
            committed < 5,
            "history behind the checkpoint is gone: {entries:?}"
        );
        assert!(matches!(entries[0], JournalEntry::Created { .. }));
        assert!(
            !dir.path().join("journal.jsonl.tmp").exists(),
            "no staging file is left behind"
        );

        let fresh: iroh_blobs::api::Store = iroh_blobs::store::mem::MemStore::new().into();
        let (svc, report) = open_world(
            dir.path(),
            "lobby",
            limits,
            RuntimeLimits::default(),
            make(fresh),
        )
        .await
        .unwrap();
        assert_eq!(report.program_error, None);
        assert_eq!(report.sequence, sequence, "sequence continues");
        assert!(
            report.replayed_inputs < 5,
            "replay starts at the checkpoint"
        );
        assert!(
            view(&svc, &ann).await.contains("count=13"),
            "state from checkpoint + tail"
        );
        assert_eq!(
            svc.active_module_hash().await.as_deref(),
            Some(hash.as_str())
        );
        assert!(
            svc.world().view(bob).await.is_err(),
            "a revocation survives compaction"
        );
        svc.world()
            .input(ann.clone(), b"inc".to_vec())
            .await
            .unwrap();
        assert!(view(&svc, &ann).await.contains("count=14"));
        let page = svc
            .world()
            .events_after(ann.clone(), sequence)
            .await
            .unwrap();
        assert_eq!(page.events.len(), 1, "catch-up works across the checkpoint");
    }

    #[tokio::test]
    async fn a_program_that_cannot_snapshot_keeps_its_full_journal() {
        struct Plain;
        impl WorldProgram for Plain {
            fn update(&mut self, _: &crate::world::WorldEvent) -> Result<()> {
                Ok(())
            }
        }
        let dir = TempDir::new().unwrap();
        let limits = WorldLimits {
            checkpoint_every: 2,
            ..WorldLimits::default()
        };
        let (svc, _) = open_world(
            dir.path(),
            "lobby",
            limits,
            RuntimeLimits::default(),
            service(None),
        )
        .await
        .unwrap();
        svc.world()
            .install_program("hash".to_owned(), 1, Box::new(Plain))
            .await
            .unwrap();
        let (_, ann) = svc.world().issue("ann", WorldScopes::GUEST).await.unwrap();
        for _ in 0..6 {
            svc.world().input(ann.clone(), b"x".to_vec()).await.unwrap();
        }
        svc.world().shutdown().await.unwrap();
        let entries = journal_entries(dir.path());
        assert!(
            !entries
                .iter()
                .any(|entry| matches!(entry, JournalEntry::Checkpoint { .. })),
            "nothing is trimmed without a verified snapshot"
        );
        assert_eq!(
            entries
                .iter()
                .filter(|entry| matches!(entry, JournalEntry::Committed { .. }))
                .count(),
            7
        );
    }

    #[tokio::test]
    async fn a_failing_snapshot_leaves_the_journal_and_the_world_untouched() {
        struct Flaky;
        impl WorldProgram for Flaky {
            fn snapshot(&mut self) -> Result<Option<String>> {
                bail!("snapshot does not round-trip")
            }
        }
        let dir = TempDir::new().unwrap();
        let limits = WorldLimits {
            checkpoint_every: 2,
            ..WorldLimits::default()
        };
        let (svc, _) = open_world(
            dir.path(),
            "lobby",
            limits,
            RuntimeLimits::default(),
            service(None),
        )
        .await
        .unwrap();
        svc.world()
            .install_program("hash".to_owned(), 1, Box::new(Flaky))
            .await
            .unwrap();
        let (_, ann) = svc.world().issue("ann", WorldScopes::GUEST).await.unwrap();
        for _ in 0..5 {
            svc.world()
                .input(ann.clone(), b"x".to_vec())
                .await
                .expect("the world keeps accepting inputs");
        }
        svc.world().shutdown().await.unwrap();
        assert!(
            !journal_entries(dir.path())
                .iter()
                .any(|entry| matches!(entry, JournalEntry::Checkpoint { .. }))
        );
    }

    #[test]
    fn a_checkpoint_after_events_is_refused_on_restore() {
        let mut entries = vec![JournalEntry::Created {
            world_id: "w".to_owned(),
            version: JOURNAL_VERSION,
        }];
        entries.push(JournalEntry::Committed {
            event: crate::world::WorldEvent {
                sequence: 1,
                participant_id: 0,
                kind: crate::world::WorldEventKind::ProgramInstalled {
                    module_hash: "h".to_owned(),
                    seed: 1,
                    provenance: None,
                    trust: None,
                },
            },
        });
        entries.push(JournalEntry::Checkpoint {
            sequence: 1,
            module_hash: "h".to_owned(),
            seed: 1,
            provenance: None,
            execution_profile: None,
            caps_ceiling: None,
            schedules: None,
            kv: None,
            blobs: None,
            transfers: None,
            lease: None,
            snapshot: "s".to_owned(),
            events: Vec::new(),
            admin_history: None,
            open_presence: None,
        });
        let error = WorldCore::restore("w", WorldLimits::default(), entries).unwrap_err();
        assert!(error.to_string().contains("checkpoint"), "{error:#}");
    }

    #[test]
    fn schedule_entries_survive_the_file_journal() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        let written = [
            JournalEntry::ScheduleSet {
                id: "a".to_owned(),
                at_ms: 9,
                interval_ms: None,
                remaining: None,
                target: None,
            },
            JournalEntry::ScheduleCancelled { id: "a".to_owned() },
            JournalEntry::ScheduleSet {
                id: "b".to_owned(),
                at_ms: 10,
                interval_ms: None,
                remaining: None,
                target: None,
            },
            JournalEntry::ScheduleFired { id: "b".to_owned() },
        ];
        {
            // Opening a new journal writes its header first.
            let (mut journal, header) = FileJournal::open(&path, "w").unwrap();
            assert_eq!(header.len(), 1);
            for entry in &written {
                journal.append(entry).unwrap();
            }
        }
        let (_, reread) = FileJournal::open(&path, "w").unwrap();
        assert_eq!(reread[1..], written);
    }

    #[tokio::test]
    async fn durable_world_metrics_count_journal_appends() {
        // F11.7 slice 1: on a journaled world, the actor's metrics count
        // every durable append (fsync included) — the journal half of the
        // registry the session test cannot reach with an in-memory world.
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        let (journal, entries) = FileJournal::open(&path, "lobby").unwrap();
        let core = WorldCore::restore("lobby", WorldLimits::default(), entries)
            .unwrap()
            .core;
        let world = WorldHandle::spawn_durable(
            core,
            Box::<crate::world::EmptyWorldProgram>::default(),
            Some(Box::new(journal)),
        );
        world
            .set_isolation(
                crate::world::Authority::Admin,
                crate::world::Isolation::Unisolated,
            )
            .await
            .unwrap();
        let metrics = world.metrics().await.unwrap();
        assert!(
            metrics.journal_appends_total >= 1,
            "the isolation change was journaled: {metrics:?}"
        );
        assert_eq!(
            metrics.journal_append_latency.count, metrics.journal_appends_total,
            "every append lands in the latency histogram: {metrics:?}"
        );
        assert!(metrics.commands_total >= 1, "{metrics:?}");
        assert_eq!(metrics.command_latency.count, metrics.commands_total);
        world.shutdown().await.unwrap();
    }

    #[test]
    fn first_execution_profile_append_bumps_the_journal_header() {
        // Cross-version fixture for the issue-#227 contract: a version-1
        // journal stays version 1 until the first entry a version-1 binary
        // cannot read, then its header is bumped before that entry lands.
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        let profile = crate::world_limits::WorldExecutionProfile {
            wasm_fuel: Some(7),
            ..Default::default()
        };
        {
            let (mut journal, entries) = FileJournal::open(&path, "w").unwrap();
            assert!(matches!(
                entries[0],
                JournalEntry::Created {
                    version: JOURNAL_VERSION,
                    ..
                }
            ));
            journal
                .append(&JournalEntry::ScheduleSet {
                    id: "a".to_owned(),
                    at_ms: 9,
                    interval_ms: None,
                    remaining: None,
                    target: None,
                })
                .unwrap();
            // A v1-readable entry does not bump the header.
            let on_disk = journal_entries(dir.path());
            assert!(matches!(
                on_disk[0],
                JournalEntry::Created {
                    version: JOURNAL_VERSION,
                    ..
                }
            ));
            journal
                .append(&JournalEntry::ExecutionProfile { profile })
                .unwrap();
        }
        let entries = journal_entries(dir.path());
        assert_eq!(entries.len(), 3, "{entries:?}");
        assert!(
            matches!(
                entries[0],
                JournalEntry::Created {
                    version: crate::world::JOURNAL_VERSION_EXECUTION_PROFILE,
                    ..
                }
            ),
            "header bumped before the profile entry: {entries:?}"
        );
        assert!(matches!(entries[1], JournalEntry::ScheduleSet { .. }));
        assert!(matches!(entries[2], JournalEntry::ExecutionProfile { .. }));
        assert!(
            !dir.path().join("journal.jsonl.tmp").exists(),
            "the atomic bump leaves no staging file behind"
        );
        // The new binary reads the bumped journal back, profile included.
        let restored = WorldCore::restore("w", WorldLimits::default(), entries).unwrap();
        assert_eq!(restored.core.execution_profile(), profile);
    }

    #[test]
    fn a_legacy_v1_journal_holding_a_profile_entry_is_bumped_on_open() {
        // A journal written before the issue-#227 contract: profile entry
        // already sitting under a version-1 header. Opening it with the new
        // binary bumps the header, so a rollback refuses it early.
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        let legacy = [
            JournalEntry::Created {
                world_id: "w".to_owned(),
                version: JOURNAL_VERSION,
            },
            JournalEntry::ExecutionProfile {
                profile: crate::world_limits::WorldExecutionProfile {
                    wasm_fuel: Some(3),
                    ..Default::default()
                },
            },
        ];
        let text: String = legacy
            .iter()
            .map(|entry| format!("{}\n", serde_json::to_string(entry).unwrap()))
            .collect();
        std::fs::write(&path, text).unwrap();

        let (_, entries) = FileJournal::open(&path, "w").unwrap();
        assert!(matches!(
            entries[0],
            JournalEntry::Created {
                version: crate::world::JOURNAL_VERSION_EXECUTION_PROFILE,
                ..
            }
        ));
        let on_disk = journal_entries(dir.path());
        assert!(matches!(
            on_disk[0],
            JournalEntry::Created {
                version: crate::world::JOURNAL_VERSION_EXECUTION_PROFILE,
                ..
            }
        ));
        assert_eq!(
            on_disk.len(),
            2,
            "no entry is lost in the bump: {on_disk:?}"
        );
    }

    #[test]
    fn a_legacy_v1_journal_holding_builder_audit_is_bumped_on_open() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        let legacy = [
            JournalEntry::Created {
                world_id: "w".to_owned(),
                version: JOURNAL_VERSION,
            },
            JournalEntry::BuilderInstalled {
                by: 7,
                module_hash: "module".to_owned(),
                seed: 9,
            },
        ];
        let text: String = legacy
            .iter()
            .map(|entry| format!("{}\n", serde_json::to_string(entry).unwrap()))
            .collect();
        std::fs::write(&path, text).unwrap();

        let (_, entries) = FileJournal::open(&path, "w").unwrap();
        assert!(matches!(
            entries[0],
            JournalEntry::Created {
                version: crate::world::JOURNAL_VERSION_EXECUTION_PROFILE,
                ..
            }
        ));
        assert!(matches!(
            entries[1],
            JournalEntry::BuilderInstalled { by: 7, .. }
        ));
        assert_eq!(journal_entries(dir.path()), entries);
    }

    #[test]
    fn install_event_and_builder_audit_are_one_journal_transaction() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        let transaction = [
            JournalEntry::Committed {
                event: crate::world::WorldEvent {
                    sequence: 1,
                    participant_id: 0,
                    kind: WorldEventKind::ProgramInstalled {
                        module_hash: "module".to_owned(),
                        seed: 9,
                        provenance: None,
                        trust: None,
                    },
                },
            },
            JournalEntry::BuilderInstalled {
                by: 7,
                module_hash: "module".to_owned(),
                seed: 9,
            },
        ];
        let (mut journal, _) = FileJournal::open(&path, "w").unwrap();

        // A staging-file failure happens before replacement, leaving the
        // original complete journal and neither half of the transaction.
        let staging_dir = path.with_extension("jsonl.tmp");
        std::fs::create_dir(&staging_dir).unwrap();
        assert!(journal.append_transaction(&transaction).is_err());
        std::fs::remove_dir(&staging_dir).unwrap();
        let unchanged = journal_entries(dir.path());
        assert_eq!(unchanged.len(), 1, "failed transaction was not appended");
        WorldCore::restore("w", WorldLimits::default(), unchanged).unwrap();

        journal.append_transaction(&transaction).unwrap();
        drop(journal);
        let committed = journal_entries(dir.path());
        assert!(matches!(
            committed[0],
            JournalEntry::Created {
                version: crate::world::JOURNAL_VERSION_EXECUTION_PROFILE,
                ..
            }
        ));
        assert!(matches!(committed[1], JournalEntry::Committed { .. }));
        assert!(matches!(
            committed[2],
            JournalEntry::BuilderInstalled { by: 7, .. }
        ));
        WorldCore::restore("w", WorldLimits::default(), committed).unwrap();
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn a_missing_module_leaves_chat_working_and_the_program_unavailable() {
        let wasm = include_bytes!("../../../examples/roc-counter/counter.wasm").to_vec();
        let dir = TempDir::new().unwrap();
        let blobs: iroh_blobs::api::Store = iroh_blobs::store::mem::MemStore::new().into();
        let (svc, _) = open_world(
            dir.path(),
            "lobby",
            WorldLimits::default(),
            RuntimeLimits::default(),
            {
                let blobs = blobs.clone();
                move |handle| WorldService::new(handle, Some("a".to_owned())).with_blob_store(blobs)
            },
        )
        .await
        .unwrap();
        let hash = module_hash(&wasm);
        svc.install_wasm(Some("a"), wasm, 1, &hash).await.unwrap();
        let (_, ann) = svc.world().issue("ann", WorldScopes::GUEST).await.unwrap();
        svc.world().shutdown().await.unwrap();
        std::fs::remove_dir_all(dir.path().join("modules")).unwrap();

        let (svc, report) = open_world(
            dir.path(),
            "lobby",
            WorldLimits::default(),
            RuntimeLimits::default(),
            {
                move |handle| WorldService::new(handle, Some("a".to_owned())).with_blob_store(blobs)
            },
        )
        .await
        .unwrap();
        assert!(report.program_error.is_some());
        assert!(svc.world().view(ann.clone()).await.is_err());
        assert!(
            svc.world()
                .input(ann.clone(), b"inc".to_vec())
                .await
                .is_err()
        );
        svc.world().chat(ann, "still here").await.unwrap();
    }

    #[cfg(feature = "sandbox-exec")]
    async fn view(svc: &WorldService, token: &crate::world::JoinCapability) -> String {
        svc.world().view(token.clone()).await.unwrap().unwrap()
    }

    #[test]
    fn storage_failure_makes_the_world_read_only() {
        struct Broken;
        impl WorldJournal for Broken {
            fn append(&mut self, _: &JournalEntry) -> Result<()> {
                bail!("disk full")
            }
        }
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let core = WorldCore::new("w", WorldLimits::default()).unwrap();
            let handle =
                WorldHandle::spawn_durable(core, Box::new(EmptyProgram), Some(Box::new(Broken)));
            let err = handle.issue("ann", WorldScopes::GUEST).await.unwrap_err();
            assert!(format!("{err:#}").contains("read-only"), "{err:#}");
            assert!(handle.issue("bob", WorldScopes::GUEST).await.is_err());
        });
    }

    fn remote_request(to: &str) -> crate::directory_view::DirectoryAction {
        crate::directory_view::DirectoryAction::RequestFriend {
            to: to.to_owned(),
            remote: Some(crate::directory_view::RemoteFriend {
                node: iroh::SecretKey::from_bytes(&[7; 32]).public().to_string(),
                audience: "lobby".to_owned(),
            }),
        }
    }

    async fn signed_up(svc: &WorldService, name: &str) -> crate::directory_auth::Caller {
        let secret = svc
            .directory(
                crate::directory_auth::Caller::default(),
                crate::directory_view::DirectoryAction::SignUp {
                    name: name.to_owned(),
                },
            )
            .await
            .unwrap()
            .credential
            .unwrap();
        crate::directory_auth::Caller::from_secret(&secret)
    }

    #[tokio::test]
    async fn a_remote_friend_request_whose_envelope_cannot_be_queued_changes_nothing() {
        let dir = TempDir::new().unwrap();
        let (svc, _) = open_world(
            dir.path(),
            "lobby",
            WorldLimits::default(),
            RuntimeLimits::default(),
            service(None),
        )
        .await
        .unwrap();
        let ann = signed_up(&svc, "Ann").await;
        let outbox_path = dir.path().join("outbox.jsonl");
        let _ = std::fs::remove_file(&outbox_path);
        std::fs::create_dir_all(&outbox_path).unwrap();

        let bo = "ab".repeat(32);
        assert!(
            svc.directory(ann.clone(), remote_request(&bo))
                .await
                .is_err()
        );
        let view = svc
            .directory(ann, crate::directory_view::DirectoryAction::View)
            .await
            .unwrap()
            .view;
        let me = view.accounts.iter().find(|a| a.name == "Ann").unwrap();
        assert_eq!(
            me.outgoing.as_deref().unwrap_or_default(),
            [] as [String; 0]
        );
    }

    #[tokio::test]
    async fn a_remote_friend_request_is_queued_once_and_a_refused_repeat_queues_nothing() {
        let dir = TempDir::new().unwrap();
        let (svc, _) = open_world(
            dir.path(),
            "lobby",
            WorldLimits::default(),
            RuntimeLimits::default(),
            service(None),
        )
        .await
        .unwrap();
        let ann = signed_up(&svc, "Ann").await;
        let bo = "ab".repeat(32);

        svc.directory(ann.clone(), remote_request(&bo))
            .await
            .unwrap();
        assert!(
            svc.directory(ann.clone(), remote_request(&bo))
                .await
                .is_err()
        );
        let view = svc
            .directory(ann, crate::directory_view::DirectoryAction::View)
            .await
            .unwrap()
            .view;
        let me = view.accounts.iter().find(|a| a.name == "Ann").unwrap();
        assert_eq!(me.outgoing, Some(vec![bo]));
        assert_eq!(view.deliveries.len(), 1);
    }

    #[tokio::test]
    async fn live_journal_lock_refuses_a_tombstone_until_the_writer_drains() {
        // Oracle: deletion cannot pass a live journal writer; after the
        // writer drains, the same durable fence can be recorded.
        let dir = TempDir::new().unwrap();
        let (svc, _) = open_world(
            dir.path(),
            "w",
            WorldLimits::default(),
            RuntimeLimits::default(),
            service(None),
        )
        .await
        .unwrap();
        assert!(record_world_tombstone(dir.path(), "w", None, 1_700_000_100).is_err());
        assert!(read_world_tombstone(dir.path()).unwrap().is_none());
        svc.world().shutdown().await.unwrap();
        assert!(record_world_tombstone(dir.path(), "w", None, 1_700_000_100).is_ok());
    }

    #[tokio::test]
    async fn durable_tombstone_is_idempotent_and_blocks_reopen() {
        let dir = TempDir::new().unwrap();
        let (svc, _) = open_world(
            dir.path(),
            "w",
            WorldLimits::default(),
            RuntimeLimits::default(),
            service(None),
        )
        .await
        .unwrap();
        svc.world().shutdown().await.unwrap();

        let first = record_world_tombstone(dir.path(), "w", None, 1_700_000_100).unwrap();
        let repeated = record_world_tombstone(dir.path(), "w", None, 1_700_000_100).unwrap();
        assert_eq!(first, repeated, "repeating the tombstone is idempotent");
        assert!(first.journal_entries > 0);
        assert!(!first.journal_digest.is_empty());

        let reopened = open_world(
            dir.path(),
            "w",
            WorldLimits::default(),
            RuntimeLimits::default(),
            service(None),
        )
        .await;
        let error = match reopened {
            Ok((service, _)) => {
                service.world().shutdown().await.unwrap();
                panic!("tombstoned world reopened")
            }
            Err(error) => format!("{error:#}"),
        };
        assert!(error.contains("tombstoned"), "{error}");
        assert_eq!(read_world_tombstone(dir.path()).unwrap(), Some(first));
    }
}

#[cfg(all(test, feature = "sandbox-exec"))]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod offline_update_tests {
    use ed25519_dalek::SigningKey;
    use tempfile::TempDir;

    use super::template::OfflineWorld;
    use super::*;
    use crate::program_bundle::{ProgramBundle, ProgramSpec, export};
    use crate::program_update::{BundleUpdate, BundleUpdateError};
    use crate::world::{InstallPolicy, WorldScopes};

    const COUNTER: &[u8] = include_bytes!("../../../examples/roc-counter/counter.wasm");

    fn release(author: &SigningKey, version: u64, wasm: Vec<u8>) -> ProgramBundle {
        export(
            wasm,
            ProgramSpec {
                name: "counter",
                version,
                licence: Some("MIT"),
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            author,
        )
        .unwrap()
    }

    fn counter_v2() -> Vec<u8> {
        let mut wasm = COUNTER.to_vec();
        // An empty custom section: a new module hash, the same program.
        wasm.extend_from_slice(b"\x00\x05\x04test");
        wasm
    }

    /// A durable world in a fresh directory running version 1 of the
    /// counter line, counted up twice.
    async fn counted_world_dir(author: &SigningKey) -> TempDir {
        let dir = TempDir::new().unwrap();
        drop(FileJournal::open(&dir.path().join("journal.jsonl"), "w").unwrap());
        let world = OfflineWorld::open(dir.path(), vec![author.verifying_key().to_bytes()])
            .await
            .unwrap();
        world
            .service
            .install_bundle(
                Some(&world.admin),
                &release(author, 1, COUNTER.to_vec()).to_bytes(),
                5,
            )
            .await
            .unwrap();
        let (_, guest) = world
            .service
            .world()
            .issue("ada".to_owned(), WorldScopes::GUEST)
            .await
            .unwrap();
        for _ in 0..2 {
            world
                .service
                .world()
                .input(guest.clone(), b"inc".to_vec())
                .await
                .unwrap();
        }
        world.close().await.unwrap();
        dir
    }

    async fn installed(dir: &Path) -> (Option<String>, Option<crate::world::BundleProvenance>) {
        let world = OfflineWorld::open(dir, Vec::new()).await.unwrap();
        let hash = world.service.active_module_hash().await;
        let record = world.service.active_bundle_provenance().await;
        world.close().await.unwrap();
        (hash, record)
    }

    /// #8546: the offline owner acts on a world directory. Discovery
    /// reports the later release and changes nothing; a pinned install
    /// waits for approval; after the owner switches the policy to
    /// tracking, the update applies and the reopened world runs the new
    /// release with the policy kept.
    #[tokio::test]
    async fn an_offline_world_discovers_switches_policy_and_updates() {
        let author = SigningKey::from_bytes(&[51; 32]);
        let trusted = vec![author.verifying_key().to_bytes()];
        let dir = counted_world_dir(&author).await;
        let v1 = release(&author, 1, COUNTER.to_vec());
        let v2 = release(&author, 2, counter_v2());
        let (v1_hash, before) = installed(dir.path()).await;

        let (record, discovery) = discover_world_updates(dir.path(), &[v2.record(), v1.record()])
            .await
            .unwrap();
        assert_eq!(record.program, v1.identity());
        assert_eq!(discovery.candidates, vec![v2.identity()]);
        assert_eq!(
            installed(dir.path()).await,
            (v1_hash.clone(), before.clone())
        );

        let waiting = update_world_program(dir.path(), &v2.to_bytes(), trusted.clone(), 5, false)
            .await
            .unwrap();
        assert!(matches!(waiting, BundleUpdate::ApprovalRequired(_)));
        assert_eq!(installed(dir.path()).await, (v1_hash, before));

        assert!(
            set_world_install_policy(dir.path(), InstallPolicy::Tracking)
                .await
                .unwrap()
        );
        let applied = update_world_program(dir.path(), &v2.to_bytes(), trusted, 5, false)
            .await
            .unwrap();
        let BundleUpdate::Applied { module_hash, .. } = applied else {
            panic!("a tracked in-envelope update applies");
        };
        let (hash, record) = installed(dir.path()).await;
        assert_eq!(hash, Some(module_hash));
        let record = record.unwrap();
        assert_eq!(record.program, v2.identity());
        assert_eq!(record.policy, InstallPolicy::Tracking);

        let history = world_bundle_install_history(dir.path()).unwrap();
        assert!(history.complete);
        let lines: Vec<_> = history
            .installs
            .iter()
            .map(|install| {
                (
                    install.provenance.program.clone(),
                    install.provenance.policy,
                )
            })
            .collect();
        assert_eq!(
            lines,
            vec![
                (v1.identity(), InstallPolicy::Pinned),
                (v2.identity(), InstallPolicy::Tracking),
            ]
        );
        let sequences: Vec<_> = history.installs.iter().map(|i| i.sequence).collect();
        assert!(
            sequences[0].unwrap() < sequences[1].unwrap(),
            "installs are listed oldest first"
        );
    }

    /// #8546: a world with no bundle install has no line, so the offline
    /// acts refuse it and change nothing.
    #[tokio::test]
    async fn an_offline_world_without_a_bundle_install_has_no_line() {
        let author = SigningKey::from_bytes(&[52; 32]);
        let dir = TempDir::new().unwrap();
        drop(FileJournal::open(&dir.path().join("journal.jsonl"), "w").unwrap());
        let v2 = release(&author, 2, counter_v2());

        let error = update_world_program(dir.path(), &v2.to_bytes(), Vec::new(), 5, true)
            .await
            .unwrap_err();
        assert_eq!(
            error.downcast_ref::<BundleUpdateError>(),
            Some(&BundleUpdateError::NotABundleInstall)
        );
        assert!(
            set_world_install_policy(dir.path(), InstallPolicy::Tracking)
                .await
                .is_err()
        );
        assert!(
            discover_world_updates(dir.path(), &[v2.record()])
                .await
                .is_err()
        );
        assert_eq!(
            world_bundle_install_history(dir.path()).unwrap(),
            BundleInstallHistory {
                installs: Vec::new(),
                complete: true,
            }
        );
    }
}

#[cfg(all(test, feature = "sandbox-exec"))]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod guest_admission_tests {
    use std::sync::Arc;

    use super::*;
    use crate::guest_burn::GuestBurnBudget;
    use crate::world_limits::RuntimeLimits;

    const COUNTER: &[u8] = include_bytes!("../../../examples/roc-counter/counter.wasm");

    /// The install and restore paths share one admission setup
    /// (#19350): the runtime's burn budget and the shared account
    /// registry, which a bare instance does not carry.
    #[test]
    fn a_guest_admitted_under_the_runtime_gets_its_budget_and_registry() {
        let runtime = RuntimeLimits::default();
        let mut guest = crate::sandbox::Sandbox::compile(COUNTER, runtime.sandbox)
            .unwrap()
            .instantiate(1)
            .unwrap();
        assert!(!guest.has_account_registry());
        admit_guest_under(&mut guest, &runtime);
        assert!(guest.has_account_registry());
        assert!(Arc::ptr_eq(
            guest.burn_budget(),
            &GuestBurnBudget::shared_for(runtime.guest_burn_concurrency)
        ));
    }
}
