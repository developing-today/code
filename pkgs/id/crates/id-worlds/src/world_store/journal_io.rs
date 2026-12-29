//! File-backed world journal, locking, sync, and partition operations.

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

#[cfg(feature = "sandbox-exec")]
use super::FunctionTickJournalPosition;
use super::MAX_JOURNAL_BYTES;
use super::read_journal_entries;
use crate::world::{
    JOURNAL_VERSION, JournalAckMode, JournalEntry, WorldJournal, journal_version_required_by,
};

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
        self.position = self.position.saturating_add(read as u64);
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
    _lock: JournalLock,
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

/// Owns the exclusive sibling-file lock for successful opens and every
/// early return after acquisition.
#[derive(Debug)]
struct JournalLock {
    _file: File,
}

#[cfg(unix)]
impl Drop for JournalLock {
    fn drop(&mut self) {
        // Closing this descriptor alone leaves the lock held if another
        // descriptor still refers to the same open file description (e.g.
        // during a concurrent subprocess spawn). The journal owner is done:
        // release ownership before closing our descriptor.
        if let Err(error) = self._file.unlock() {
            tracing::warn!(%error, "could not explicitly release world journal lock");
        }
    }
}

fn acquire_journal_lock(path: &Path) -> Result<JournalLock> {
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
        Ok(()) => Ok(JournalLock { _file: lock }),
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
pub(super) fn nearest_existing_ancestor(parent: &Path) -> Result<Option<PathBuf>> {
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
pub(super) fn sync_created_journal_dirs(
    parent: &Path,
    existing_ancestor: Option<&Path>,
) -> Result<()> {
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

    pub(super) fn open_impl(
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
    pub(super) fn scan_entries<R: BufRead>(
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
                good_len = good_len.saturating_add(read as u64);
                continue;
            }
            match serde_json::from_slice::<JournalEntry>(&line) {
                Ok(entry) if complete => {
                    entries.push(entry);
                    good_len = good_len.saturating_add(read as u64);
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
            total = total
                .checked_add(len)
                .and_then(|sum| sum.checked_add(1))
                .context("world journal encoded length overflow")?;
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
                self.unsynced_appends = self.unsynced_appends.saturating_add(appends);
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

    pub(super) fn compact_with_directory_sync(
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
        let synced = self.path.parent().map_or(Ok(()), sync_directory);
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
        let new_bytes = self
            .bytes
            .checked_add(line.len() as u64)
            .context("world journal byte count overflow")?;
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
        let new_bytes = self
            .bytes
            .checked_add(batch.len() as u64)
            .context("world journal byte count overflow")?;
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
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod journal_io_proptests {
    use super::*;
    use proptest::prelude::*;

    #[cfg(unix)]
    #[test]
    fn journal_lock_release_does_not_wait_for_a_duplicated_descriptor() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("journal.jsonl");
        let (journal, _) = FileJournal::open(&path, "w").unwrap();
        let duplicate = journal._lock._file.try_clone().unwrap();

        // The live owner still excludes any independently opened writer.
        assert!(FileJournal::open(&path, "w").is_err());
        drop(journal);
        // The duplicate represents a descriptor briefly retained at spawn.
        // It is still open when a fresh writer acquires the same path.
        let (reopened, _) = FileJournal::open(&path, "w").unwrap();
        drop(duplicate);
        assert!(FileJournal::open(&path, "w").is_err());
        drop(reopened);
        FileJournal::open(&path, "w").unwrap();
    }

    fn arb_revoked_entry() -> impl Strategy<Value = JournalEntry> {
        (any::<u64>(), proptest::option::of(any::<u64>())).prop_map(|(participant_id, by)| {
            JournalEntry::Revoked {
                participant_id,
                by,
                revoked_at: None,
            }
        })
    }

    proptest! {
        #[test]
        fn encoded_journal_len_matches_exact_jsonl_bytes_and_is_additive(
            left in proptest::collection::vec(arb_revoked_entry(), 0..16),
            right in proptest::collection::vec(arb_revoked_entry(), 0..16),
        ) {
            let mut combined = left.clone();
            combined.extend(right.iter().cloned());

            let left_len = FileJournal::encoded_journal_len(&left).unwrap();
            let right_len = FileJournal::encoded_journal_len(&right).unwrap();
            let combined_len = FileJournal::encoded_journal_len(&combined).unwrap();
            prop_assert_eq!(combined_len, left_len + right_len);

            let mut rendered = Vec::new();
            for entry in &combined {
                rendered.extend_from_slice(&serde_json::to_vec(entry).unwrap());
                rendered.push(b'\n');
            }
            prop_assert_eq!(combined_len, rendered.len() as u64);
        }

        #[test]
        fn append_and_append_batch_refuse_over_cap_without_mutating_file(
            entries in proptest::collection::vec(arb_revoked_entry(), 1..8),
            slack in 0u64..128,
        ) {
            let dir = tempfile::TempDir::new().unwrap();
            let path = dir.path().join("world.journal");

            // Open once to learn exact header length.
            let (journal, initial) = FileJournal::open(&path, "prop-world").unwrap();
            prop_assert_eq!(initial.len(), 1);
            let header_len = std::fs::metadata(&path).unwrap().len();
            drop(journal);

            let cap = header_len.saturating_add(slack);
            let (mut capped, _) =
                FileJournal::open_with_max_bytes(&path, "prop-world", cap).unwrap();

            let batch_len = FileJournal::encoded_journal_len(&entries).unwrap();
            let before_bytes = std::fs::read(&path).unwrap();
            let batch_res = capped.append_batch(&entries);
            let after_bytes = std::fs::read(&path).unwrap();

            if header_len.saturating_add(batch_len) > cap {
                prop_assert!(batch_res.is_err());
                prop_assert_eq!(after_bytes, before_bytes);
            } else {
                prop_assert!(batch_res.is_ok());
                prop_assert_eq!(after_bytes.len() as u64, header_len + batch_len);
            }
        }

        #[test]
        fn torn_tail_is_repaired_while_newline_terminated_corruption_is_rejected(
            entries in proptest::collection::vec(arb_revoked_entry(), 0..6),
            garbage in "[a-zA-Z0-9 _:\\{\\[,]{1,40}",
            terminate_with_newline in any::<bool>(),
        ) {
            let dir = tempfile::TempDir::new().unwrap();
            let path = dir.path().join("world.journal");
            {
                let (mut journal, _) = FileJournal::open(&path, "torn-world").unwrap();
                journal.append_batch(&entries).unwrap();
            }
            let valid_len = std::fs::metadata(&path).unwrap().len();

            // Append invalid JSON payload (non-empty and never valid JournalEntry).
            let mut f = OpenOptions::new().append(true).open(&path).unwrap();
            let mut tail = format!("{{\"corrupt\":{garbage}");
            if terminate_with_newline {
                tail.push('\n');
            }
            f.write_all(tail.as_bytes()).unwrap();
            f.sync_data().unwrap();
            drop(f);

            let reopened = FileJournal::open(&path, "torn-world");
            if terminate_with_newline {
                prop_assert!(reopened.is_err());
            } else {
                let (_journal, recovered) = reopened.unwrap();
                prop_assert_eq!(recovered.len(), entries.len() + 1);
                prop_assert_eq!(std::fs::metadata(&path).unwrap().len(), valid_len);
            }
        }

        #[test]
        fn async_ack_mode_tracks_exact_unsynced_appends_and_resets_on_sync(
            entries in proptest::collection::vec(arb_revoked_entry(), 1..10),
        ) {
            let dir = tempfile::TempDir::new().unwrap();
            let path = dir.path().join("world.journal");
            let (mut journal, _) =
                FileJournal::open_with_ack_mode(&path, "ack-world", JournalAckMode::Async).unwrap();
            prop_assert_eq!(journal.ack_mode(), JournalAckMode::Async);
            prop_assert_eq!(journal.unsynced_appends(), 1);

            journal.append_batch(&entries).unwrap();
            prop_assert_eq!(journal.unsynced_appends(), 1 + entries.len() as u64);

            journal.sync().unwrap();
            prop_assert_eq!(journal.unsynced_appends(), 0);
        }
    }
}
