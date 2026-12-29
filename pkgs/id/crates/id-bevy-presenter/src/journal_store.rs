//! A world's journal on disk, for the host posture (design §3, second
//! posture; #13706).
//!
//! The file is JSON lines: a header line, then one [`PositionBatch`] per
//! line. New journals use contiguous positions from one. After compaction,
//! format 2 keeps the original creation positions needed to replay current
//! entity mappings, then a full-state checkpoint at the old head; positions
//! in that prefix are strictly increasing but may have gaps. New appends
//! always continue at head + 1. An append writes the whole line, newline
//! included, and syncs it to disk before it returns, so a reported position
//! is durable.
//!
//! Opening a store checks every line. A last line without its newline is an
//! append that never finished: nobody was told about it, so it is dropped
//! and the file cut back to the last whole position. Anything else that is
//! wrong (a bad header, a line that does not parse, a gap in an ordinary
//! journal, a position out of order, or a delta stamped with another
//! position) refuses the open. A compacted journal's snapshot preserves
//! replay state, mapping positions, and stale-intent rejection while
//! bounding event history by the current world state.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use id_bevy_bridge::{JournalDelta, PositionBatch};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// The journal file format this store reads and writes.
pub const JOURNAL_FORMAT: u32 = 1;
const COMPACTED_JOURNAL_FORMAT: u32 = 2;
/// Default number of appended positions before the on-disk journal is compacted.
pub const DEFAULT_COMPACTION_THRESHOLD: usize = 1_024;

static NEXT_TEMP_FILE: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    id_bevy_journal: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    checkpoint_position: Option<u64>,
}

/// Why a journal could not be created, opened or appended to.
#[derive(Debug, Error)]
pub enum StoreError {
    /// The file system failed.
    #[error("journal {path}: {source}")]
    Io {
        /// The journal file.
        path: PathBuf,
        /// The failure.
        source: io::Error,
    },
    /// The file is not a journal this store can read.
    #[error("journal {path}, line {line}: {reason}")]
    Corrupt {
        /// The journal file.
        path: PathBuf,
        /// The 1-based line that is wrong.
        line: usize,
        /// What is wrong with it.
        reason: String,
    },
    /// An earlier append failed and could not be undone, so the file may
    /// end in a partial line. Reopen the store to recover it.
    #[error("journal {0}: an earlier append failed; reopen the journal")]
    Broken(PathBuf),
}

/// A world's journal on disk.
#[derive(Debug)]
pub struct JournalStore {
    path: PathBuf,
    file: File,
    /// Bytes of whole lines in the file.
    len: u64,
    batches: Vec<PositionBatch>,
    broken: bool,
    /// Bytes a torn last line held when the store was opened.
    recovered: u64,
    /// Bytes known to be on disk: written and synced.
    synced_len: u64,
    /// Positions known to be on disk, counted from the first.
    synced_count: usize,
    /// Last snapshot position, if this journal has been compacted.
    checkpoint_position: Option<u64>,
    /// Zero disables automatic compaction.
    compaction_threshold: usize,
    /// A best-effort compaction error does not reject an already durable append.
    compaction_error: Option<String>,
    /// File-layout generation used to invalidate stale sync marks after a
    /// roll-back or compaction.
    generation: u64,
    /// Logical write generation: only a rollback invalidates an accepted
    /// write ticket, even when a later write reuses its position.
    intent_generation: u64,
}

/// What a [`JournalStore`] had written when a group sync started. Pass
/// it back to [`JournalStore::mark_synced`] or
/// [`JournalStore::roll_back_unsynced`] once the sync ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WrittenMark {
    len: u64,
    count: usize,
    generation: u64,
}

#[derive(Debug)]
struct JournalEntitySnapshot {
    mapped_at: u64,
    last_mutated_at: u64,
    prior_retract_at: Option<u64>,
    values: BTreeMap<String, serde_json::Value>,
}

impl JournalStore {
    /// Create a new, empty journal at `path`. Fails if the file exists.
    ///
    /// # Errors
    ///
    /// The file exists or could not be written.
    pub fn create(path: &Path) -> Result<Self, StoreError> {
        Self::create_with_threshold(path, DEFAULT_COMPACTION_THRESHOLD)
    }

    /// Create a new journal that compacts after `compaction_threshold`
    /// appended positions. Zero disables automatic compaction.
    ///
    /// # Errors
    ///
    /// The file exists or could not be written.
    pub fn create_with_threshold(
        path: &Path,
        compaction_threshold: usize,
    ) -> Result<Self, StoreError> {
        let io_error = |source| StoreError::Io {
            path: path.to_owned(),
            source,
        };
        let mut file = OpenOptions::new()
            .read(true)
            .append(true)
            .create_new(true)
            .open(path)
            .map_err(io_error)?;
        let mut line = serde_json::to_string(&Header {
            id_bevy_journal: JOURNAL_FORMAT,
            checkpoint_position: None,
        })
        .map_err(|error| io_error(io::Error::other(error)))?;
        line.push('\n');
        file.write_all(line.as_bytes()).map_err(io_error)?;
        file.sync_all().map_err(io_error)?;
        sync_parent(path).map_err(io_error)?;
        let len = u64::try_from(line.len()).unwrap_or(u64::MAX);
        Ok(Self {
            path: path.to_owned(),
            file,
            len,
            batches: Vec::new(),
            broken: false,
            recovered: 0,
            synced_len: len,
            synced_count: 0,
            checkpoint_position: None,
            compaction_threshold,
            compaction_error: None,
            generation: 0,
            intent_generation: 0,
        })
    }

    /// Open the journal at `path` and check every position in it. A torn
    /// last line is cut off; see the module docs.
    ///
    /// # Errors
    ///
    /// The file could not be read, or it is not a whole, ordered journal.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        Self::open_with_threshold(path, DEFAULT_COMPACTION_THRESHOLD)
    }

    /// Open a journal with an automatic compaction threshold. A threshold
    /// of zero disables automatic compaction.
    ///
    /// # Errors
    ///
    /// The file could not be read, or it is not a whole, ordered journal.
    pub fn open_with_threshold(
        path: &Path,
        compaction_threshold: usize,
    ) -> Result<Self, StoreError> {
        let io_error = |source| StoreError::Io {
            path: path.to_owned(),
            source,
        };
        let corrupt = |line: usize, reason: String| StoreError::Corrupt {
            path: path.to_owned(),
            line,
            reason,
        };
        let mut file = OpenOptions::new()
            .read(true)
            .append(true)
            .open(path)
            .map_err(io_error)?;
        let total = file.metadata().map_err(io_error)?.len();
        let mut reader = BufReader::new(&mut file);
        let mut batches: Vec<PositionBatch> = Vec::new();
        let mut len: u64 = 0;
        let mut number = 0;
        let mut format = JOURNAL_FORMAT;
        let mut checkpoint_position = None;
        let mut text = String::new();
        loop {
            text.clear();
            let read = reader.read_line(&mut text).map_err(io_error)?;
            if read == 0 {
                break;
            }
            number += 1;
            if !text.ends_with('\n') {
                // An append that never finished. Nothing was told of it.
                break;
            }
            if number == 1 {
                let header: Header = serde_json::from_str(&text)
                    .map_err(|error| corrupt(1, format!("not a journal header: {error}")))?;
                format = header.id_bevy_journal;
                checkpoint_position = header.checkpoint_position;
                match format {
                    JOURNAL_FORMAT if checkpoint_position.is_none() => {}
                    COMPACTED_JOURNAL_FORMAT if checkpoint_position.is_some() => {}
                    _ => {
                        return Err(corrupt(
                            1,
                            format!("journal format {format} has an invalid checkpoint marker"),
                        ));
                    }
                }
            } else {
                let batch: PositionBatch = serde_json::from_str(&text)
                    .map_err(|error| corrupt(number, format!("not a position: {error}")))?;
                let previous = batches.last().map(|last| last.position);
                check_batch(&batch, previous, format, checkpoint_position)
                    .map_err(|reason| corrupt(number, reason))?;
                batches.push(batch);
            }
            len += u64::try_from(read).unwrap_or(u64::MAX);
        }
        drop(reader);
        if number == 0 {
            return Err(corrupt(1, "the file is empty".to_owned()));
        }
        if len == 0 {
            return Err(corrupt(1, "the header was never finished".to_owned()));
        }
        if let Some(checkpoint) = checkpoint_position {
            if !batches.iter().any(|batch| batch.position == checkpoint) {
                return Err(corrupt(
                    1,
                    format!("compaction checkpoint position {checkpoint} is missing"),
                ));
            }
            if batches
                .last()
                .is_none_or(|batch| batch.position < checkpoint)
            {
                return Err(corrupt(
                    1,
                    format!("compaction checkpoint position {checkpoint} is past the journal head"),
                ));
            }
        }
        if len > total {
            return Err(corrupt(
                number.max(1),
                format!("parsed byte length {len} exceeds file length {total}"),
            ));
        }
        let recovered = total - len;
        if recovered > 0 {
            file.set_len(len).map_err(io_error)?;
            file.sync_all().map_err(io_error)?;
        }
        let synced_count = batches.len();
        Ok(Self {
            path: path.to_owned(),
            file,
            len,
            batches,
            broken: false,
            recovered,
            synced_len: len,
            synced_count,
            checkpoint_position,
            compaction_threshold,
            compaction_error: None,
            generation: 0,
            intent_generation: 0,
        })
    }

    /// Open the journal at `path`, or create it if there is none.
    ///
    /// # Errors
    ///
    /// As [`Self::open`] and [`Self::create`].
    pub fn open_or_create(path: &Path) -> Result<Self, StoreError> {
        Self::open_or_create_with_threshold(path, DEFAULT_COMPACTION_THRESHOLD)
    }

    /// Open or create a journal with a configurable compaction threshold.
    /// Zero disables automatic compaction.
    ///
    /// # Errors
    ///
    /// As [`Self::open`] and [`Self::create`].
    pub fn open_or_create_with_threshold(
        path: &Path,
        compaction_threshold: usize,
    ) -> Result<Self, StoreError> {
        if path.exists() {
            Self::open_with_threshold(path, compaction_threshold)
        } else {
            Self::create_with_threshold(path, compaction_threshold)
        }
    }

    /// The journal file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Every position, in order.
    #[must_use]
    pub fn batches(&self) -> &[PositionBatch] {
        &self.batches
    }

    /// The last position, if any.
    #[must_use]
    pub fn head(&self) -> Option<u64> {
        self.batches.last().map(|batch| batch.position)
    }

    /// Compact a durable journal once its uncheckpointed tail reaches the
    /// configured entry threshold. Returns `true` when a checkpoint was
    /// written. Unsynced entries are left untouched; a later successful
    /// sync will retry.
    ///
    /// # Errors
    ///
    /// The replacement could not be written, synced, or installed.
    pub fn compact_if_needed(&mut self) -> Result<bool, StoreError> {
        if self.broken {
            return Err(StoreError::Broken(self.path.clone()));
        }
        if self.compaction_threshold == 0
            || self.batches.is_empty()
            || self.synced_count != self.batches.len()
            || self.synced_len != self.len
        {
            return Ok(false);
        }
        let pending = self
            .batches
            .iter()
            .filter(|batch| {
                self.checkpoint_position
                    .is_none_or(|checkpoint| batch.position > checkpoint)
            })
            .count();
        if pending < self.compaction_threshold {
            return Ok(false);
        }
        self.compact()?;
        self.compaction_error = None;
        Ok(true)
    }

    /// Take the most recent automatic compaction failure, if any.
    #[must_use]
    pub fn take_compaction_error(&mut self) -> Option<String> {
        self.compaction_error.take()
    }

    /// Bytes of a torn last line that [`Self::open`] cut off; zero if
    /// the file ended on a whole position.
    #[must_use]
    pub const fn recovered_bytes(&self) -> u64 {
        self.recovered
    }

    /// Journal `deltas` as the next position and return it. Each delta is
    /// stamped with that position. The position is on disk before this
    /// returns.
    ///
    /// # Errors
    ///
    /// The write or sync failed. The file is cut back to the last whole
    /// position; if even that fails, the store refuses further appends.
    pub fn append(&mut self, deltas: Vec<JournalDelta>) -> Result<u64, StoreError> {
        let position = self.write(deltas)?;
        let mark = self.written_mark();
        match self.file.sync_data() {
            Ok(()) => {
                self.mark_synced(mark);
                if let Err(error) = self.compact_if_needed() {
                    self.compaction_error = Some(error.to_string());
                }
                Ok(position)
            }
            Err(source) => {
                self.roll_back_unsynced(mark);
                Err(StoreError::Io {
                    path: self.path.clone(),
                    source,
                })
            }
        }
    }

    /// Journal `deltas` as the next position without syncing it: the
    /// first half of a group commit (#21542). The position is readable
    /// through [`Self::batches`] at once, but is not durable, and not in
    /// [`Self::durable_batches`], until a sync covers it.
    ///
    /// # Errors
    ///
    /// As [`Self::append`], for the write alone.
    pub fn write(&mut self, deltas: Vec<JournalDelta>) -> Result<u64, StoreError> {
        if self.broken {
            return Err(StoreError::Broken(self.path.clone()));
        }
        let position = self.head().map_or(1, |head| head + 1);
        let batch = PositionBatch {
            position,
            deltas: deltas
                .into_iter()
                .map(|delta| restamp(delta, position))
                .collect(),
        };
        let io_error = |source| StoreError::Io {
            path: self.path.clone(),
            source,
        };
        let mut line =
            serde_json::to_string(&batch).map_err(|error| io_error(io::Error::other(error)))?;
        line.push('\n');
        if let Err(source) = self.file.write_all(line.as_bytes()) {
            let undone = self
                .file
                .set_len(self.len)
                .and_then(|()| self.file.seek(SeekFrom::End(0)).map(drop))
                .and_then(|()| self.file.sync_all());
            if undone.is_err() {
                self.broken = true;
            }
            return Err(io_error(source));
        }
        self.len += u64::try_from(line.len()).unwrap_or(u64::MAX);
        self.batches.push(batch);
        Ok(position)
    }

    /// Everything written so far, to hand to a sync.
    #[must_use]
    pub const fn written_mark(&self) -> WrittenMark {
        WrittenMark {
            len: self.len,
            count: self.batches.len(),
            generation: self.generation,
        }
    }

    /// Logical generation captured by an append ticket. A rollback bumps it;
    /// compaction does not invalidate a write that is already durable.
    #[must_use]
    pub const fn generation(&self) -> u64 {
        self.intent_generation
    }

    /// The last position known to be on disk.
    #[must_use]
    pub fn durable_head(&self) -> Option<u64> {
        self.durable_batches().last().map(|batch| batch.position)
    }

    /// Every position known to be on disk, in order.
    #[must_use]
    pub fn durable_batches(&self) -> &[PositionBatch] {
        self.batches
            .get(..self.synced_count)
            .unwrap_or(self.batches.as_slice())
    }

    /// A second handle on the journal file, so a group sync can run
    /// without holding whatever guards the store.
    ///
    /// # Errors
    ///
    /// The handle could not be duplicated.
    pub fn sync_handle(&self) -> Result<File, StoreError> {
        self.file.try_clone().map_err(|source| StoreError::Io {
            path: self.path.clone(),
            source,
        })
    }

    /// Record that a sync started at `mark` succeeded. A mark from before
    /// a roll-back, from a broken store, or outside the current store bounds
    /// changes nothing.
    pub fn mark_synced(&mut self, mark: WrittenMark) {
        if !self.broken
            && mark.generation == self.generation
            && mark.len <= self.len
            && mark.count <= self.batches.len()
        {
            self.synced_len = self.synced_len.max(mark.len);
            self.synced_count = self.synced_count.max(mark.count);
        }
    }

    /// A sync started at `mark` failed: cut the journal back to the last
    /// position known to be on disk and forget every position after it.
    /// If the file cannot be cut back, the store refuses further writes.
    /// A mark from before an earlier roll-back changes nothing.
    pub fn roll_back_unsynced(&mut self, mark: WrittenMark) {
        if mark.generation != self.generation {
            return;
        }
        self.generation = self.generation.wrapping_add(1);
        self.intent_generation = self.intent_generation.wrapping_add(1);
        let undone = self
            .file
            .set_len(self.synced_len)
            .and_then(|()| self.file.seek(SeekFrom::End(0)).map(drop))
            .and_then(|()| self.file.sync_all());
        if undone.is_err() {
            self.broken = true;
        }
        self.len = self.synced_len;
        self.batches.truncate(self.synced_count);
    }

    fn compact(&mut self) -> Result<(), StoreError> {
        let Some(head) = self.head() else {
            return Ok(());
        };
        let compacted = self.compacted_batches(head);
        let header = Header {
            id_bevy_journal: COMPACTED_JOURNAL_FORMAT,
            checkpoint_position: Some(head),
        };
        let temp_path = self.compaction_temp_path();
        let path = self.path.clone();
        let io_error = |source| StoreError::Io {
            path: path.clone(),
            source,
        };
        let permissions = self.file.metadata().map_err(io_error)?.permissions();
        let mut temp_created = false;
        let replacement = (|| {
            let mut file = OpenOptions::new()
                .read(true)
                .append(true)
                .create_new(true)
                .open(&temp_path)
                .map_err(io_error)?;
            temp_created = true;
            file.set_permissions(permissions).map_err(io_error)?;
            let mut len = 0;
            write_json_line(&mut file, &header, &path, &mut len)?;
            for batch in &compacted {
                write_json_line(&mut file, batch, &path, &mut len)?;
            }
            file.sync_all().map_err(io_error)?;
            Ok::<_, StoreError>((file, len))
        })();
        let (file, len) = match replacement {
            Ok(replacement) => replacement,
            Err(error) => {
                if temp_created {
                    let _ = fs::remove_file(&temp_path);
                }
                return Err(error);
            }
        };
        if let Err(source) = fs::rename(&temp_path, &path) {
            let _ = fs::remove_file(&temp_path);
            return Err(io_error(source));
        }

        self.file = file;
        self.len = len;
        self.batches = compacted;
        self.checkpoint_position = Some(head);
        self.synced_len = len;
        self.synced_count = self.batches.len();
        self.recovered = 0;
        self.generation = self.generation.wrapping_add(1);
        if let Err(source) = sync_parent(&path) {
            // The replacement file is synced but its directory entry is not
            // known durable; do not append again until the journal is reopened.
            self.broken = true;
            return Err(io_error(source));
        }
        Ok(())
    }

    fn compacted_batches(&self, head: u64) -> Vec<PositionBatch> {
        let mut live = BTreeMap::<String, JournalEntitySnapshot>::new();
        let mut retired = BTreeMap::<String, u64>::new();
        for batch in &self.batches {
            for delta in &batch.deltas {
                match delta {
                    JournalDelta::Upsert { id, values, .. } => {
                        let prior_retract_at = retired.remove(id);
                        let entity =
                            live.entry(id.clone())
                                .or_insert_with(|| JournalEntitySnapshot {
                                    mapped_at: batch.position,
                                    last_mutated_at: batch.position,
                                    prior_retract_at,
                                    values: BTreeMap::new(),
                                });
                        entity.last_mutated_at = batch.position;
                        for (predicate, value) in values {
                            entity.values.insert(predicate.clone(), value.clone());
                        }
                    }
                    JournalDelta::Retract { id, .. } => {
                        live.remove(id);
                        retired.insert(id.clone(), batch.position);
                    }
                }
            }
        }

        // Keep actual mutation positions. Re-emitting unchanged entities at
        // the checkpoint would make judge_intent treat them as newly touched
        // and reject otherwise-fresh intents. A seed preserves map creation
        // metadata; the latest upsert/tombstone remains at its real position.
        let mut positions = BTreeMap::<u64, Vec<JournalDelta>>::new();
        for (id, entity) in &live {
            if let Some(retracted_at) = entity.prior_retract_at {
                positions
                    .entry(retracted_at)
                    .or_default()
                    .push(JournalDelta::Retract {
                        position: retracted_at,
                        id: id.clone(),
                    });
            }
            if entity.mapped_at < entity.last_mutated_at {
                positions
                    .entry(entity.mapped_at)
                    .or_default()
                    .push(JournalDelta::Upsert {
                        position: entity.mapped_at,
                        id: id.clone(),
                        values: Vec::new(),
                    });
            }
            positions
                .entry(entity.last_mutated_at)
                .or_default()
                .push(JournalDelta::Upsert {
                    position: entity.last_mutated_at,
                    id: id.clone(),
                    values: entity
                        .values
                        .iter()
                        .map(|(predicate, value)| (predicate.clone(), value.clone()))
                        .collect(),
                });
        }
        for (id, position) in retired {
            positions
                .entry(position)
                .or_default()
                .push(JournalDelta::Retract { position, id });
        }
        // Preserve the global head even when the last journal position did
        // not change any entity. It is a no-op for state and conflict checks.
        positions.entry(head).or_default();
        positions
            .into_iter()
            .map(|(position, deltas)| PositionBatch { position, deltas })
            .collect()
    }

    fn compaction_temp_path(&self) -> PathBuf {
        let file_name = self
            .path
            .file_name()
            .unwrap_or_else(|| OsStr::new("journal"));
        let mut temp_name = file_name.to_os_string();
        let sequence = NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed);
        temp_name.push(format!(".compact-{}-{sequence}.tmp", std::process::id()));
        self.path.with_file_name(temp_name)
    }

    /// Sync and close the journal.
    ///
    /// # Errors
    ///
    /// The final sync failed.
    pub fn close(self) -> Result<(), StoreError> {
        self.file.sync_all().map_err(|source| StoreError::Io {
            path: self.path.clone(),
            source,
        })
    }
}

const fn restamp(mut delta: JournalDelta, position: u64) -> JournalDelta {
    // Rewrite the position in place: destructuring by value would drop the
    // ignored fields, which a `const fn` cannot do.
    match &mut delta {
        JournalDelta::Upsert { position: at, .. } | JournalDelta::Retract { position: at, .. } => {
            *at = position;
        }
    }
    delta
}

fn check_batch(
    batch: &PositionBatch,
    previous: Option<u64>,
    format: u32,
    checkpoint_position: Option<u64>,
) -> Result<(), String> {
    if batch.position == 0 {
        return Err("journal positions start at one".to_owned());
    }
    if let Some(previous) = previous {
        if batch.position <= previous {
            return Err(format!(
                "position {} is not above the previous position {previous}",
                batch.position
            ));
        }
        let checkpoint_prefix = format == COMPACTED_JOURNAL_FORMAT
            && checkpoint_position.is_some_and(|checkpoint| batch.position <= checkpoint);
        if !checkpoint_prefix {
            let Some(expected) = previous.checked_add(1) else {
                return Err(format!(
                    "position {} cannot follow maximum position {previous}",
                    batch.position
                ));
            };
            if batch.position != expected {
                return Err(format!(
                    "position {} where {expected} should be",
                    batch.position
                ));
            }
        }
    } else if format == JOURNAL_FORMAT && batch.position != 1 {
        return Err(format!("position {} where 1 should be", batch.position));
    } else if format == COMPACTED_JOURNAL_FORMAT
        && checkpoint_position.is_none_or(|checkpoint| batch.position > checkpoint)
    {
        return Err("compacted journal starts after its checkpoint".to_owned());
    }
    if let Some(stray) = batch
        .deltas
        .iter()
        .find(|delta| delta.position() != batch.position)
    {
        return Err(format!(
            "a delta stamped {} inside position {}",
            stray.position(),
            batch.position
        ));
    }
    Ok(())
}

fn write_json_line<T: Serialize>(
    file: &mut File,
    value: &T,
    path: &Path,
    length: &mut u64,
) -> Result<(), StoreError> {
    let io_error = |source| StoreError::Io {
        path: path.to_owned(),
        source,
    };
    let mut line = serde_json::to_vec(value).map_err(|error| io_error(io::Error::other(error)))?;
    line.push(b'\n');
    file.write_all(&line).map_err(io_error)?;
    *length = length.saturating_add(u64::try_from(line.len()).unwrap_or(u64::MAX));
    Ok(())
}

/// Sync the directory holding `path`, so a new file's name is durable.
fn sync_parent(path: &Path) -> io::Result<()> {
    let parent = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    #[cfg(unix)]
    {
        File::open(parent)?.sync_all()
    }
    #[cfg(not(unix))]
    {
        let _ = parent;
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("id-bevy-journal-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("world.journal")
    }

    fn upsert(id: &str, x: f64) -> JournalDelta {
        JournalDelta::Upsert {
            position: 0,
            id: id.to_owned(),
            values: vec![("position".to_owned(), serde_json::json!([x, 0.0]))],
        }
    }

    #[test]
    fn written_positions_become_durable_only_when_marked_synced() {
        let path = temp_path("group");
        let mut store = JournalStore::create(&path).unwrap();
        store.append(vec![upsert("a", 0.0)]).unwrap();
        assert_eq!(store.write(vec![upsert("a", 1.0)]).unwrap(), 2);
        assert_eq!(store.head(), Some(2));
        assert_eq!(store.durable_head(), Some(1));
        let mark = store.written_mark();
        store.sync_handle().unwrap().sync_data().unwrap();
        store.mark_synced(mark);
        assert_eq!(store.durable_head(), Some(2));
        store.close().unwrap();
        assert_eq!(JournalStore::open(&path).unwrap().head(), Some(2));
    }

    #[test]
    fn a_failed_group_sync_rolls_back_to_the_last_durable_position() {
        let path = temp_path("rollback");
        let mut store = JournalStore::create(&path).unwrap();
        store.append(vec![upsert("a", 0.0)]).unwrap();
        store.write(vec![upsert("a", 1.0)]).unwrap();
        store.write(vec![upsert("a", 2.0)]).unwrap();
        let mark = store.written_mark();
        store.roll_back_unsynced(mark);
        assert_eq!(store.head(), Some(1));
        assert_eq!(store.generation(), 1);
        // A stale mark from before the roll-back changes nothing.
        store.mark_synced(mark);
        assert_eq!(store.durable_head(), Some(1));
        store.roll_back_unsynced(mark);
        assert_eq!(store.generation(), 1);
        // The next position takes the undone number.
        assert_eq!(store.append(vec![upsert("a", 3.0)]).unwrap(), 2);
        store.close().unwrap();
        let reopened = JournalStore::open(&path).unwrap();
        assert_eq!(reopened.head(), Some(2));
        assert_eq!(reopened.recovered_bytes(), 0);
    }

    #[test]
    fn create_refuses_an_existing_file() {
        let path = temp_path("exists");
        JournalStore::create(&path).unwrap().close().unwrap();
        assert!(matches!(
            JournalStore::create(&path),
            Err(StoreError::Io { .. })
        ));
    }

    #[test]
    fn reopening_resumes_from_the_last_position_without_loss_or_reordering() {
        let path = temp_path("resume");
        let mut store = JournalStore::create(&path).unwrap();
        for x in 0..5 {
            store.append(vec![upsert("a", f64::from(x))]).unwrap();
        }
        let before = store.batches().to_vec();
        store.close().unwrap();

        let mut store = JournalStore::open(&path).unwrap();
        assert_eq!(store.batches(), before.as_slice());
        assert_eq!(store.head(), Some(5));
        assert_eq!(store.recovered_bytes(), 0);
        assert_eq!(store.append(vec![upsert("a", 9.0)]).unwrap(), 6);
        store.close().unwrap();

        let store = JournalStore::open(&path).unwrap();
        let positions: Vec<u64> = store.batches().iter().map(|b| b.position).collect();
        assert_eq!(positions, vec![1, 2, 3, 4, 5, 6]);
        assert_eq!(&store.batches()[..5], before.as_slice());
    }

    #[test]
    fn compaction_bounds_the_journal_and_preserves_replay() {
        const ENTRY_COUNT: usize = 1_100;
        let path = temp_path("compaction");
        let mut store = JournalStore::create(&path).unwrap();
        let mut uncompacted = Vec::with_capacity(ENTRY_COUNT);
        let mut full_bytes = serde_json::to_vec(&Header {
            id_bevy_journal: JOURNAL_FORMAT,
            checkpoint_position: None,
        })
        .unwrap()
        .len()
            + 1;

        for index in 0..ENTRY_COUNT {
            let position = u64::try_from(index + 1).unwrap();
            let delta = match index {
                0 => upsert("avatar", 0.0),
                1 => upsert("retired", 1.0),
                2 => JournalDelta::Retract {
                    position: 0,
                    id: "retired".to_owned(),
                },
                _ => upsert("avatar", index as f64),
            };
            let batch = PositionBatch {
                position,
                deltas: vec![restamp(delta.clone(), position)],
            };
            full_bytes += serde_json::to_vec(&batch).unwrap().len() + 1;
            store.append(vec![delta]).unwrap();
            uncompacted.push(batch);
        }

        let compacted = store.batches().to_vec();
        assert!(
            compacted.len() < ENTRY_COUNT / 4,
            "journal still has {} batches after {ENTRY_COUNT} appends",
            compacted.len()
        );
        let schema = crate::presenter_schema();
        let head = uncompacted.last().map(|batch| batch.position).unwrap();
        let expected = id_bevy_bridge::replay(&schema, &uncompacted, Some(head)).unwrap();
        let actual = id_bevy_bridge::replay(&schema, &compacted, Some(head)).unwrap();
        assert_eq!(actual, expected);
        let compacted_bytes = std::fs::metadata(&path).unwrap().len();
        assert!(
            compacted_bytes < u64::try_from(full_bytes / 4).unwrap(),
            "compacted file retained {compacted_bytes} bytes from {full_bytes}"
        );

        store.close().unwrap();
        let reopened = JournalStore::open(&path).unwrap();
        let after_restart =
            id_bevy_bridge::replay(&schema, reopened.batches(), Some(head)).unwrap();
        assert_eq!(after_restart, expected);
    }

    #[test]
    fn a_torn_last_line_is_cut_off_and_the_next_append_takes_its_place() {
        let path = temp_path("torn");
        let mut store = JournalStore::create(&path).unwrap();
        store.append(vec![upsert("a", 1.0)]).unwrap();
        store.append(vec![upsert("a", 2.0)]).unwrap();
        store.close().unwrap();
        let whole = std::fs::metadata(&path).unwrap().len();
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(br#"{"position":3,"deltas":[{"op":"ups"#)
            .unwrap();
        drop(file);

        let mut store = JournalStore::open(&path).unwrap();
        assert_eq!(store.head(), Some(2));
        assert!(store.recovered_bytes() > 0);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), whole);
        assert_eq!(store.append(vec![upsert("a", 3.0)]).unwrap(), 3);
        store.close().unwrap();
        assert_eq!(JournalStore::open(&path).unwrap().head(), Some(3));
    }

    fn write_lines(path: &Path, lines: &[&str]) {
        let mut text = String::new();
        for line in lines {
            text.push_str(line);
            text.push('\n');
        }
        std::fs::write(path, text).unwrap();
    }

    const HEADER: &str = r#"{"id_bevy_journal":1}"#;

    #[test]
    fn a_gap_or_a_position_out_of_order_refuses_the_open() {
        let path = temp_path("gap");
        write_lines(
            &path,
            &[
                HEADER,
                r#"{"position":1,"deltas":[]}"#,
                r#"{"position":3,"deltas":[]}"#,
            ],
        );
        let Err(StoreError::Corrupt { line, .. }) = JournalStore::open(&path) else {
            panic!("a gap was accepted");
        };
        assert_eq!(line, 3);

        write_lines(
            &path,
            &[
                HEADER,
                r#"{"position":2,"deltas":[]}"#,
                r#"{"position":1,"deltas":[]}"#,
            ],
        );
        assert!(matches!(
            JournalStore::open(&path),
            Err(StoreError::Corrupt { line: 2, .. })
        ));
    }

    #[test]
    fn a_misstamped_delta_or_a_bad_line_refuses_the_open() {
        let path = temp_path("bad");
        write_lines(
            &path,
            &[
                HEADER,
                r#"{"position":1,"deltas":[{"op":"retract","position":2,"id":"a"}]}"#,
            ],
        );
        assert!(matches!(
            JournalStore::open(&path),
            Err(StoreError::Corrupt { line: 2, .. })
        ));

        write_lines(&path, &[HEADER, "not json"]);
        assert!(matches!(
            JournalStore::open(&path),
            Err(StoreError::Corrupt { line: 2, .. })
        ));

        write_lines(&path, &[r#"{"id_bevy_journal":2}"#]);
        assert!(matches!(
            JournalStore::open(&path),
            Err(StoreError::Corrupt { line: 1, .. })
        ));

        std::fs::write(&path, "").unwrap();
        assert!(matches!(
            JournalStore::open(&path),
            Err(StoreError::Corrupt { line: 1, .. })
        ));
    }

    #[test]
    fn open_rejects_unknown_header_fields_and_max_position_overflow() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "id-bevy-journal-hardening-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("journal.jsonl");

        write_lines(&path, &[r#"{"id_bevy_journal":1,"unexpected_field":true}"#]);
        assert!(matches!(
            JournalStore::open(&path),
            Err(StoreError::Corrupt { line: 1, .. })
        ));

        let max_pos = u64::MAX;
        let header = format!(r#"{{"id_bevy_journal":2,"checkpoint_position":{max_pos}}}"#);
        let at_max = format!(r#"{{"position":{max_pos},"deltas":[]}}"#);
        let after_max = r#"{"position":1,"deltas":[]}"#;
        write_lines(&path, &[&header, &at_max, after_max]);
        assert!(matches!(
            JournalStore::open(&path),
            Err(StoreError::Corrupt { line: 3, .. })
        ));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mark_synced_ignores_out_of_bounds_foreign_mark() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "id-bevy-journal-mark-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let a_path = dir.join("a.jsonl");
        let b_path = dir.join("b.jsonl");

        let mut store_a = JournalStore::create(&a_path).unwrap();
        let mut store_b = JournalStore::create(&b_path).unwrap();
        store_b.append(vec![]).unwrap();
        let foreign_mark = store_b.written_mark();

        store_a.mark_synced(foreign_mark);
        assert_eq!(store_a.durable_head(), None);
        assert_eq!(store_a.durable_batches().len(), 0);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
