//! The event store: every verified event, the applied state of each author's
//! chain, and the fork proofs, in one redb file.
//!
//! The store keeps only what [`chain::decode`] has verified. Its tables:
//!
//! - `events`: an author's `(author, seq)` position to the event's bytes. Every
//!   accepted event is here, including events past a fork point, which are kept
//!   but not applied — until compaction reclaims the bytes of an applied
//!   live-class event (see `compacted`).
//! - `hashes`: an event's ID to its position.
//! - `bodies`: an event's ID to its body bytes, for the events whose headers commit to a
//!   body (see [`EventStore::event_body`]). A header-only event has no row.
//! - `talk_body_material`: opaque salt/body material keyed by content commitment,
//!   independent of event payload bodies. Added on open without a format change.
//! - `chains`: an author to the applied prefix of their chain: the next sequence
//!   number, the hash of the last applied event, and the frozen flag.
//! - `forks`: a fork proof, keyed by its fork point's position: the two headers that conflict at
//!   that sequence number. An author has a proof at each point it has forked at, and the lowest one
//!   freezes the chain. A later fork below a point adds its proof and keeps the one above.
//! - `groups`: a group hash to the positions of the events in that group.
//! - `proof_ids`: the ID of each fork proof header to its author. A proof header is present
//!   although it is never applied, so an `after` hash that names it is satisfied.
//! - `proof_headers`: the ID of each fork proof header to its bytes. A header stays here once a
//!   proof names it, so a later proof that replaces it does not drop it from the resolution.
//! - `waiting` and `waiting_by_dep`: the events held waiting or parked, and an index from each
//!   dependency to the rows that wait for it. The `waiting_rows` module describes them, and
//!   the waiting pool in memory mirrors them.
//! - `meta`: the store's format.
//! - `compacted`: the residue of each event compaction reclaimed (#3797), keyed
//!   by position: its ID and its causal edges. The event's `hashes` and `applied`
//!   rows stay, so a compacted event is still present and still applies; only its
//!   bytes are gone. A store created before the table existed gains it on the
//!   first compaction, so it needs no format change.
//! - `blocks`: the operator block list (see `Block`): one row per blocked peer
//!   key, IP, or topic tag. A block changes serving and subscribing only; it
//!   never rejects already-signed objects at ingest.
//!
//! A position key is the author's 32 bytes followed by the sequence number in
//! big-endian, so one author's events sort in sequence order.
//!
//! # Creating the file
//!
//! A new store is built under [`TEMP_NAME`]: its tables are committed, the file
//! is synced, and only then is it renamed to [`FILE_NAME`], with the directory
//! synced before and after the rename. A crash leaves either no store file or a
//! complete one. Creating the file in place would let a crash during the first
//! commit leave a file that redb refuses to open, so the store could never start.
//! The crash model in `tests/crash/store.rs` checks every step of this sequence.
//!
//! # Restarts
//!
//! The held events are rows, so a restart keeps them. [`EventStore::open`] rebuilds the waiting
//! pool from the rows. It drops the events due at the clock it is given, and any past an author's
//! cap, counting in arrival order.
//!
//! # Where the files are
//!
//! [`EventStore::open`] takes a directory. [`Storage`] is the seam between the
//! store and its files: [`FileStorage`] is the disk, and the crash model in tests
//! implements the same trait over a simulated directory.
//!
//! # Memo caches under concurrent readers
//!
//! Runtime callers share the store through `SharedEventStore`, an
//! `RwLock`: reads run together under the read lock, and every `&mut self`
//! method runs alone under the write lock. Two memos, `roster_cache` and
//! `stored_event_cache`, are filled through `&self`, so concurrent readers
//! write them. They stay linearizable, so a read answers as an uncached read
//! at the same instant would, for these reasons (#26883):
//!
//! - `generation` changes only through `&mut self`, so it is fixed for the
//!   whole of any `&self` call. A reader that resolves and inserts an entry
//!   tags it with the generation the store had for the whole read, and no
//!   writer can commit between its read and its insert.
//! - Every committed change to a table either memo reads moves the
//!   generation. The roster reads `events`, `forks`, `proof_headers`,
//!   `actions`, `device_ops` and `compacted`. Outside the test-only `write`
//!   seam, those tables are written only by ingest (`transact_shared`, `attempt`) and `prune_behind_cut`, which bump
//!   the generation when they commit a change, and by
//!   [`EventStore::compact`]. Compaction leaves the generation alone, because it
//!   keeps membership actions, device operations and every applied event's
//!   residue, so no roster changes (see the `compaction` module). The
//!   test `test_roster_memo_survives_compaction` checks this.
//! - The writes that do go through `&self` (the block list,
//!   `talk_body_material`, `claims`, `writer_set_bodies`) touch none of
//!   those tables.
//! - The stored-event memo is keyed by the digest of the bytes actually read,
//!   so a hit is the verified decode of exactly those bytes whatever the
//!   generation. The generation only bounds how long entries are kept.
//! - Two readers that miss together both resolve and the second insert is a
//!   no-op, so a race costs a duplicate fold, never a wrong answer.
//! - A poisoned memo lock is recovered, because its entries are the store's
//!   own answers and the next generation drops them.
//!
//! The test `test_concurrent_roster_readers_see_a_later_write` exercises this
//! with readers on several threads around a membership write.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use p2panda_core::{Hash, SeqNum};
use redb::{
    Database, DatabaseError, MultimapTableDefinition, ReadableDatabase, ReadableMultimapTable,
    ReadableTable, StorageError, TableDefinition, WriteTransaction,
};

use id_store::chain::{self, Event};
use id_store::event_rows::{RowRead, RowWrite, with_write_transaction};
use id_store::turso::PipelineTransport;

mod anchors;
mod author_events;
mod backend;
mod body_material;
mod chat;
mod claims;
mod compaction;
mod documents;
mod first_receipts;
mod ingest;
pub mod range;
mod resolve;
pub mod sync;
mod threads;
mod validity;
mod waiting_rows;
mod writer_set;

#[cfg(test)]
mod persistence_tests;

#[cfg(test)]
mod ingest_model;

pub use author_events::{AuthorEvent, CandidateQuery, Candidates};
pub use backend::{EventStoreStorage, TenantBackend};
pub use compaction::CompactionPolicy;
pub use first_receipts::FirstReceipts;
use id_core::waiting::{AuthorKey, WaitRefusal, WaitingLimits, WaitingPool};

/// Maximum number of group rosters retained by the per-generation memo.
pub const MAX_ROSTER_CACHE_ENTRIES: usize = 128;
/// Roster results larger than this are returned but are not memoized.
pub const MAX_CACHED_ROSTER_AUTHORS: usize = 128;
/// Maximum key and author payload bytes retained by the roster memo.
pub const MAX_ROSTER_CACHE_PAYLOAD_BYTES: usize = MAX_ROSTER_CACHE_ENTRIES
    * (std::mem::size_of::<Hash>() + MAX_CACHED_ROSTER_AUTHORS * std::mem::size_of::<AuthorKey>());
/// Maximum stored-event decodes retained by the per-generation memo.
const MAX_STORED_EVENT_CACHE_ENTRIES: usize = 256;
/// Maximum encoded event bytes retained by the stored-event memo.
const MAX_STORED_EVENT_CACHE_BYTES: usize = 4 * 1024 * 1024;
/// Larger events are verified on every read and are never memoized.
const MAX_CACHED_STORED_EVENT_BYTES: usize = 64 * 1024;
pub use id_store::event_types::{
    Block, BlockKind, BlockList, BlockLookup, BlockLookupFailure, Chain, FILE_NAME, StoreError,
};
pub use id_store::event_types::{Ingest, Refusal};
use ingest::{is_present, is_proof_header, present_in};
pub use validity::Validity;
use waiting_rows::{Mirror, Row};
pub use writer_set::{DiscoveredWriterSet, WriterSetStoreError};

impl<B: EventStoreStorage> EventStore<B> {
    /// Decode a store row through a bounded, generation-aware memo. The
    /// digest is always recomputed from the bytes read, so a rewritten row
    /// misses the memo and still takes the full verified decode path.
    fn decode_stored_event(&self, bytes: &[u8]) -> Result<Event, StoreError> {
        let digest = Hash::digest(bytes);
        {
            let mut cache = self.lock_stored_event_cache();
            if cache.generation != self.generation {
                cache.entries.clear();
                cache.order.clear();
                cache.encoded_bytes = 0;
                cache.generation = self.generation;
            }
            if let Some(event) = cache.entries.get(&digest).map(|(event, _)| event.clone()) {
                cache.cache_hits = cache.cache_hits.saturating_add(1);
                return Ok(event);
            }
        }

        let event = decode_stored(bytes)?;
        let encoded_len = bytes.len();
        let mut cache = self.lock_stored_event_cache();
        if cache.generation != self.generation {
            cache.entries.clear();
            cache.order.clear();
            cache.encoded_bytes = 0;
            cache.generation = self.generation;
        }
        cache.verified_decodes = cache.verified_decodes.saturating_add(1);
        if let Some(cached) = cache.entries.get(&digest).map(|(event, _)| event.clone()) {
            // A concurrent reader verified and inserted the same bytes while
            // this reader was decoding. Prefer the cache for all future reads.
            cache.cache_hits = cache.cache_hits.saturating_add(1);
            return Ok(cached);
        }
        if encoded_len <= MAX_CACHED_STORED_EVENT_BYTES {
            while cache.entries.len() >= MAX_STORED_EVENT_CACHE_ENTRIES
                || cache.encoded_bytes.saturating_add(encoded_len) > MAX_STORED_EVENT_CACHE_BYTES
            {
                let Some(oldest) = cache.order.pop_front() else {
                    break;
                };
                if let Some((_, old_len)) = cache.entries.remove(&oldest) {
                    cache.encoded_bytes = cache.encoded_bytes.saturating_sub(old_len);
                }
            }
            cache.order.push_back(digest);
            cache.entries.insert(digest, (event.clone(), encoded_len));
            cache.encoded_bytes = cache.encoded_bytes.saturating_add(encoded_len);
        }
        Ok(event)
    }

    fn lock_stored_event_cache(&self) -> std::sync::MutexGuard<'_, StoredEventCache> {
        self.stored_event_cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
    /// Adds `block` to the operator block list, replacing any row that names
    /// the same kind and value.
    ///
    /// # Errors
    ///
    /// Returns a redb error if the write fails.
    pub fn add_block(&self, block: &Block) -> Result<(), StoreError> {
        let key = block.key();
        let value = block.encode();
        self.db.with_write(|rows| {
            rows.put("blocks", &key, &value)?;
            Ok(((), true))
        })
    }

    /// Removes the block naming (`kind`, `value`), returning whether a row
    /// was removed. Removing a block that does not exist is not an error.
    ///
    /// # Errors
    ///
    /// Returns a redb error if the write fails.
    pub fn remove_block(&self, kind: BlockKind, value: &[u8]) -> Result<bool, StoreError> {
        let mut key = Vec::with_capacity(1 + value.len());
        key.push(kind.tag());
        key.extend_from_slice(value);
        self.db.with_write(|rows| {
            let removed = rows.get("blocks", &key)?.is_some();
            if removed {
                rows.remove("blocks", &key)?;
            }
            Ok((removed, removed))
        })
    }

    /// Every block on the list, expired ones included, in (kind, value)
    /// order.
    ///
    /// # Errors
    ///
    /// Returns a redb error if the read fails, or `StoreError::Corrupt`.
    pub fn blocks(&self) -> Result<Vec<Block>, StoreError> {
        self.db.with_read(|rows| {
            rows.scan_all("blocks")?
                .into_iter()
                .map(|(key, value)| Block::decode(&key, &value))
                .collect()
        })
    }

    /// The block naming (`kind`, `value`) if one is on the list and still
    /// enforced at `now_ms`. An expired block is not returned.
    ///
    /// # Errors
    ///
    /// Returns a redb error if the read fails, or `StoreError::Corrupt`.
    pub fn active_block(
        &self,
        kind: BlockKind,
        value: &[u8],
        now_ms: u64,
    ) -> Result<Option<Block>, StoreError> {
        let mut key = Vec::with_capacity(1 + value.len());
        key.push(kind.tag());
        key.extend_from_slice(value);
        self.db.with_read(|rows| {
            let Some(row) = rows.get("blocks", &key)? else {
                return Ok(None);
            };
            let block = Block::decode(&key, &row)?;
            Ok(block.is_active(now_ms).then_some(block))
        })
    }

    /// Whether (`kind`, `value`) is blocked at `now_ms`.
    ///
    /// # Errors
    ///
    /// Returns a redb error if the read fails, or `StoreError::Corrupt`.
    pub fn is_blocked(
        &self,
        kind: BlockKind,
        value: &[u8],
        now_ms: u64,
    ) -> Result<bool, StoreError> {
        Ok(self.active_block(kind, value, now_ms)?.is_some())
    }
}
use id_store::event_types::{be_u64, corrupt, hash_of, seq_num};

/// Where a store is built before it is renamed to [`FILE_NAME`]. A file under
/// this name is never trusted: it is removed and built again.
pub const TEMP_NAME: &str = "events.redb.tmp";

/// The format row in `meta`. A store with another format is refused.
const FORMAT: &[u8] = b"id.events.store.v9";
const FORMAT_KEY: &[u8] = b"format";
/// The row store's `format` key belongs to `TenantStore`; keep the shared
/// event-store version in a separate metadata slot on that backend.
const TENANT_EVENT_FORMAT_KEY: &[u8] = b"event_format";
/// The format before the `bodies` table (#4837). A v8 store is a v9 store
/// with no `bodies` table and nothing else different, and v9 allows an event
/// with no body row. So a v8 store is upgraded in place when it is opened:
/// the empty table is added and the format row rewritten, in one
/// transaction. Every other format is still refused.
const FORMAT_V8: &[u8] = b"id.events.store.v8";
/// A one-time pass over retained event and waiting bodies rebuilds legacy device-op rows.
const DEVICE_OPS_RECOVERED_KEY: &[u8] = b"device_ops_recovered";

const EVENTS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("events");
const HASHES: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("hashes");
const CHAINS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("chains");
const FORKS: TableDefinition<'static, &'static [u8], &'static [u8]> = TableDefinition::new("forks");
const GROUPS: MultimapTableDefinition<'static, &'static [u8], &'static [u8]> =
    MultimapTableDefinition::new("groups");
const PROOF_IDS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("proof_ids");
/// The bytes of each fork proof header, by ID. Kept once a proof names the header, so a header
/// that a later proof at the same point drops still resolves, and still counts as present.
const PROOF_HEADERS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("proof_headers");
const WAITING: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("waiting");
const WAITING_BY_DEP: MultimapTableDefinition<'static, &'static [u8], &'static [u8]> =
    MultimapTableDefinition::new("waiting_by_dep");
const META: TableDefinition<'static, &'static [u8], &'static [u8]> = TableDefinition::new("meta");
const BLOCKS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("blocks");
/// Each writer-set or rescind event's retained body, by event ID (writer-set
/// spec §§4–5; issue #6690). Headers commit to bodies by hash but are stored
/// without them; this table is the one place a body is kept, so a stored
/// writer-set object can be read back and checked against its header. Written
/// only from the ingest path, after the body has been verified against the
/// header's payload commitment.
const WRITER_SET_BODIES: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("writer_set_bodies");
/// Each group operation's encoded action, by event ID. Written when the event arrives, held or
/// stored, so a release reads it back without the caller. The resolution reads it again.
const ACTIONS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("actions");
/// Each device operation's encoded op and the group its body names, by event ID (P8.3,
/// issue #5656). A device operation travels as a `group.event` body, which the membership
/// body codec does not carry, so it has no [`ACTIONS`] row; this table is its storage
/// channel to the resolution, whose bridge folds it as a group device event. Written only
/// from the ingest path, after the body has been verified against the header's payload
/// commitment and the body's author checked against the event's signer.
const DEVICE_OPS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("device_ops");
/// The IDs of the applied events, with an empty value. Written by the resolution.
const APPLIED: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("applied");
/// The body of each event whose header commits to one, by event ID. Written at ingest,
/// when the body is present and verified against the header; read back by
/// [`EventStore::event_body`] and carried by range sync. A header-only event, and an
/// event whose body never arrived, has no row.
const BODIES: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("bodies");

/// The persisted tag fold (#183): one row holding the folded claims of
/// [`EventStore::tag_claims`] and the fingerprint of the fold's inputs they were
/// folded from. Written by the claims path itself when it rebuilds the fold;
/// a store created before the table existed gains it on the first rebuild, so
/// no format change is needed.
const TAG_FOLD: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("tag_fold");

/// The residue of each compacted event (#3797), keyed by position: the event's
/// ID and its causal edges, as the `compaction` module encodes them. Written by
/// compaction itself; a store created before the table existed gains it on the
/// first compaction, so no format change is needed.
const COMPACTED: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("compacted");

/// The first durable receipt time of each event, by event ID (#7612
/// slice 2): the `now_ms` of the ingest that first stored, held, or
/// forked on the event, as eight big-endian bytes. Written only from the
/// ingest path, in the deciding transaction, and only when no row exists
/// yet, so duplicates and replays never move it. A store created before
/// the table existed gains rows only for events ingested afterwards; its
/// older events are the legacy cohort and have no row, so no format
/// change is needed.
const FIRST_RECEIPTS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("first_receipts");

/// Bytes in a position key: the author, then the sequence number.
const POSITION_LEN: usize = 40;

/// Where a store's files live. [`FileStorage`] is a directory on disk. The crash
/// model implements this trait over a simulated directory, so every step of
/// creation and ingest can be interrupted.
pub trait Storage {
    /// Creates the named database file, or opens it if it exists.
    ///
    /// # Errors
    ///
    /// Returns redb's error if the file cannot be created or opened.
    fn create_database(&self, name: &str) -> Result<Database, DatabaseError>;

    /// Opens the named database file, which must exist.
    ///
    /// # Errors
    ///
    /// Returns redb's error if the file is missing or is not a database.
    fn open_database(&self, name: &str) -> Result<Database, DatabaseError>;

    /// Whether the named file exists.
    ///
    /// # Errors
    ///
    /// Returns the I/O error if the directory cannot be read.
    fn exists(&self, name: &str) -> io::Result<bool>;

    /// Removes the named file. A file that does not exist is not an error.
    ///
    /// # Errors
    ///
    /// Returns the I/O error if the file exists and cannot be removed.
    fn remove(&self, name: &str) -> io::Result<()>;

    /// Renames `from` to `to`, replacing `to` if it exists.
    ///
    /// # Errors
    ///
    /// Returns the I/O error if the rename fails.
    fn rename(&self, from: &str, to: &str) -> io::Result<()>;

    /// Makes the named file's contents durable.
    ///
    /// # Errors
    ///
    /// Returns the I/O error if the sync fails.
    fn sync_file(&self, name: &str) -> io::Result<()>;

    /// Makes the directory's entries (created, renamed, or removed files) durable.
    ///
    /// # Errors
    ///
    /// Returns the I/O error if the sync fails.
    fn sync_dir(&self) -> io::Result<()>;
}

/// A store directory on disk.
#[derive(Clone, Debug)]
pub struct FileStorage {
    dir: PathBuf,
}

impl FileStorage {
    /// The store in `dir`. The directory must exist.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
}

impl Storage for FileStorage {
    fn create_database(&self, name: &str) -> Result<Database, DatabaseError> {
        Database::builder().create(self.path(name))
    }

    fn open_database(&self, name: &str) -> Result<Database, DatabaseError> {
        Database::builder().open(self.path(name))
    }

    fn exists(&self, name: &str) -> io::Result<bool> {
        match fs::metadata(self.path(name)) {
            Ok(_) => Ok(true),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(err) => Err(err),
        }
    }

    fn remove(&self, name: &str) -> io::Result<()> {
        match fs::remove_file(self.path(name)) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err),
        }
    }

    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        fs::rename(self.path(from), self.path(to))
    }

    fn sync_file(&self, name: &str) -> io::Result<()> {
        fs::File::open(self.path(name))?.sync_all()
    }

    fn sync_dir(&self) -> io::Result<()> {
        fs::File::open(&self.dir)?.sync_all()
    }
}

/// Two conflicting headers from one author at one sequence number. Both are
/// signed by the author, so together they prove the author forked there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForkProof {
    /// The sequence number both events name.
    pub seq: SeqNum,
    /// The event with the lower ID. The order does not depend on arrival.
    pub first: Event,
    /// The event with the higher ID.
    pub second: Event,
}

/// The event store. One redb file, opened by one process at a time.
#[derive(Debug)]
pub struct EventStore<B = Database> {
    db: B,
    /// The caps the pool enforces. Kept, so the pool can be rebuilt from its rows.
    limits: WaitingLimits,
    /// The events held waiting or parked. The `waiting` rows mirror them.
    waiting: WaitingPool<Hash, Event>,
    /// The arrival number the next held event takes.
    next_arrival: u64,
    /// Set when a write failed and the pool could not be rebuilt. Calls fail until reopen.
    unusable: bool,
    /// The stored-state generation: bumped on every committed change to
    /// the stored event set (an ingest that stored or applied an event,
    /// or a prune). Memoized reads key their entries on it, so any
    /// committed change invalidates them (#13043).
    generation: u64,
    /// Group rosters memoized at a store generation (#13043). Filled by
    /// concurrent readers; see "Memo caches under concurrent readers" in the
    /// module docs for why that is safe (#26883).
    roster_cache: Mutex<RosterCache>,
    /// Full verified stored-event decodes memoized by byte digest and generation (#15328).
    /// Filled by concurrent readers; see the same module-docs section (#26883).
    stored_event_cache: Mutex<StoredEventCache>,
}

/// Event-store semantics over a tenant-backed row transaction driver.
pub type TenantEventStore<T> = EventStore<TenantBackend<T>>;

impl<T: PipelineTransport> EventStore<TenantBackend<T>> {
    /// Opens a TenantStore-backed event store. The tenant row schema is owned
    /// by `TenantStore`; the event format marker and the event semantics stay
    /// in the shared id-events layer.
    pub fn open_tenant(
        transport: T,
        limits: WaitingLimits,
        now_ms: u64,
    ) -> Result<Self, StoreError> {
        let backend = TenantBackend::open(transport)?;
        backend.with_write(|rows| {
            let mut txn = &mut *rows;
            match txn.get("meta", TENANT_EVENT_FORMAT_KEY)? {
                None => {
                    if !txn.scan_page("events", None, 1)?.is_empty() {
                        return Err(StoreError::NotAStore(
                            "event rows exist without a format marker".to_owned(),
                        ));
                    }
                    txn.put("meta", TENANT_EVENT_FORMAT_KEY, FORMAT)?;
                    Ok(((), true))
                }
                Some(found) if found == FORMAT => Ok(((), false)),
                Some(found) if found == FORMAT_V8 => {
                    txn.put("meta", TENANT_EVENT_FORMAT_KEY, FORMAT)?;
                    Ok(((), true))
                }
                Some(found) => Err(StoreError::NotAStore(format!(
                    "unexpected event-store format {}",
                    String::from_utf8_lossy(&found)
                ))),
            }
        })?;
        Self::from_backend(backend, limits, now_ms)
    }
}

impl<B: EventStoreStorage> EventStore<B> {
    /// Builds the shared event-store logic over a backend whose event tables
    /// are already initialized. Both native and tenant stores use this path
    /// for device-operation recovery and waiting-pool reconstruction.
    pub fn from_backend(db: B, limits: WaitingLimits, now_ms: u64) -> Result<Self, StoreError> {
        // A write-side get opens additive native tables; commit that schema
        // change even when no material exists. Tenant tables are logical names
        // in the shared row table, so this needs no tenant DDL or sentinel row.
        db.with_write(|rows| {
            rows.get(body_material::TABLE, &[])?;
            Ok(((), true))
        })?;
        let (recovered, recovery_incomplete) = db.with_write(|rows| {
            let mut txn = &mut *rows;
            let needs_recovery = txn.get("meta", DEVICE_OPS_RECOVERED_KEY)?.is_none();
            let recovery = ingest::recover_device_ops_rows(&mut txn)?;
            Ok((recovery, needs_recovery))
        })?;
        if recovery_incomplete {
            tracing::warn!(
                recovered,
                "device-operation recovery may be incomplete: some stored or held group-event bodies were unavailable"
            );
        }
        let mut store = Self {
            db,
            limits,
            waiting: WaitingPool::new(limits),
            next_arrival: 0,
            unusable: false,
            generation: 0,
            roster_cache: Mutex::new(RosterCache::default()),
            stored_event_cache: Mutex::new(StoredEventCache::default()),
        };
        store.reload(now_ms)?;
        Ok(store)
    }

    /// Rebuilds the waiting pool from the rows, in arrival order, using one
    /// backend-owned write transaction. Expired or already-decided rows are
    /// dropped in the same transaction as the rebuilt pool state.
    fn reload(&mut self, now_ms: u64) -> Result<(), StoreError> {
        let limits = self.limits;
        let mut pool = WaitingPool::new(limits);
        let mut next_arrival = 0;

        self.db.with_write(|rows| {
            let mut txn = &mut *rows;
            let mut dropped = false;
            for row in waiting_rows::all(&mut txn)? {
                next_arrival = next_arrival.max(row.arrival.saturating_add(1));
                if limits.is_due(row.arrived_at, now_ms) {
                    waiting_rows::drop_held(&mut txn, &row.id)?;
                    dropped = true;
                    continue;
                }
                let event = row_event(&row)?;
                if ingest::is_proof_header_rows(&mut txn, &row.author, &row.id)? {
                    match pool.restore_held_for_good(row.author, row.id, event, row.arrived_at) {
                        Ok(()) => {
                            if !row.deps.is_empty() {
                                let parked = Row {
                                    deps: Vec::new(),
                                    ..row
                                };
                                waiting_rows::put(&mut txn, &parked)?;
                                dropped = true;
                            }
                        }
                        Err(WaitRefusal::AuthorFull | WaitRefusal::PoolFull) => {
                            waiting_rows::drop_held(&mut txn, &row.id)?;
                            dropped = true;
                        }
                    }
                    continue;
                }
                if ingest::is_present_rows(&mut txn, &row.id)? {
                    waiting_rows::delete(&mut txn, &row.id)?;
                    dropped = true;
                    continue;
                }
                for dep in &row.deps {
                    if ingest::is_present_rows(&mut txn, dep)? {
                        return Err(corrupt(
                            "a waiting event waits for a dependency that is present",
                        ));
                    }
                }
                match pool.restore(row.author, row.id, row.deps, event, row.arrived_at) {
                    Ok(()) if pool.contains(&row.id) => {}
                    Ok(()) | Err(WaitRefusal::AuthorFull | WaitRefusal::PoolFull) => {
                        waiting_rows::drop_held(&mut txn, &row.id)?;
                        dropped = true;
                    }
                }
            }
            Ok(((), dropped))
        })?;

        self.waiting = pool;
        self.next_arrival = next_arrival;
        Ok(())
    }
}

/// Group rosters memoized by [`EventStore::roster`]: resolving a roster
/// folds the whole store, so a read-heavy caller (the relay gate asks
/// once per message) is served from here until the store's generation
/// moves (#13043).
#[derive(Debug, Default)]
struct RosterCache {
    /// The store generation `entries` were resolved at. Entries from
    /// any other generation are dropped on sight.
    generation: u64,
    /// The resolved roster of each group read at `generation`.
    entries: HashMap<Hash, Vec<AuthorKey>>,
    /// FIFO insertion order, kept in sync with `entries` for bounded eviction.
    order: VecDeque<Hash>,
    /// How many full load-and-resolve runs roster reads have performed.
    /// A diagnostic: it grows only when a roster is read at a generation
    /// no entry covers, never per cached read.
    resolutions: u64,
}

/// Full verified event decodes memoized by the digest of the bytes actually read.
#[derive(Debug, Default)]
struct StoredEventCache {
    generation: u64,
    entries: HashMap<Hash, (Event, usize)>,
    order: VecDeque<Hash>,
    encoded_bytes: usize,
    verified_decodes: u64,
    cache_hits: u64,
}

impl BlockList for EventStore {
    fn is_blocked(&self, kind: BlockKind, value: &[u8]) -> bool {
        // The bool seam fails open (see the trait docs): a read error
        // invents no block. `lookup` preserves the failure for the
        // seams that distinguish it (#8750).
        self.lookup(kind, value).is_blocked()
    }

    fn lookup(&self, kind: BlockKind, value: &[u8]) -> BlockLookup {
        match EventStore::is_blocked(self, kind, value, id_core::time::unix_ms()) {
            Ok(true) => BlockLookup::Blocked,
            Ok(false) => BlockLookup::Unblocked,
            Err(err) => {
                let failure = if matches!(err, StoreError::Corrupt(_)) {
                    BlockLookupFailure::Corrupt
                } else {
                    BlockLookupFailure::Storage
                };
                // The operator-visible diagnostic (#8750): the failure
                // category and the store error stay on this side of the
                // seam; a remote peer only ever sees the fail-open
                // verdict the caller's policy chooses.
                tracing::warn!("block-list lookup failed ({}): {err}", failure.as_str());
                BlockLookup::Indeterminate(failure)
            }
        }
    }
}

impl EventStore<Database> {
    /// Opens the store in `dir`, creating it if the directory has none. `limits` are the caps
    /// on waiting events, and `now_ms` is the clock: the waiting events due at it are dropped.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::InUse`] if another process has it open, and
    /// [`StoreError::NotAStore`] if the file is not an event store. Neither
    /// deletes or changes the file.
    pub fn open(dir: &Path, limits: WaitingLimits, now_ms: u64) -> Result<Self, StoreError> {
        Self::open_with(&FileStorage::new(dir), limits, now_ms)
    }

    /// Opens the store on `storage`, creating it if the storage has none. The crash model
    /// passes a simulated directory here.
    ///
    /// # Errors
    ///
    /// The same errors as [`EventStore::open`].
    pub fn open_with<S: Storage>(
        storage: &S,
        limits: WaitingLimits,
        now_ms: u64,
    ) -> Result<Self, StoreError> {
        let db = if storage.exists(FILE_NAME)? {
            storage.open_database(FILE_NAME).map_err(open_error)?
        } else {
            create_fresh(storage)?
        };
        upgrade_from_v8(&db)?;
        verify_schema(&db)?;
        // The additive tables are opened without a format change. Recover device operations
        // from bodies retained by older sync/import paths where possible.
        let (recovered, recovery_incomplete) = {
            let txn = db.begin_write()?;
            txn.open_table(BLOCKS)?;
            txn.open_table(WRITER_SET_BODIES)?;
            txn.open_table(TableDefinition::<&[u8], &[u8]>::new(body_material::TABLE))?;
            txn.open_table(DEVICE_OPS)?;
            txn.open_table(FIRST_RECEIPTS)?;
            let recovery = Self::recover_device_ops(&txn)?;
            txn.commit()?;
            recovery
        };
        if recovery_incomplete {
            tracing::warn!(
                recovered,
                "device-operation recovery may be incomplete: some stored or held group-event bodies were unavailable"
            );
        }
        let mut store = Self {
            db,
            limits,
            waiting: WaitingPool::new(limits),
            next_arrival: 0,
            unusable: false,
            generation: 0,
            roster_cache: Mutex::new(RosterCache::default()),
            stored_event_cache: Mutex::new(StoredEventCache::default()),
        };
        store.reload(now_ms)?;
        Ok(store)
    }

    /// Runs `op` in one write transaction. The transaction commits if `op`
    /// succeeds, and is aborted if it fails.
    ///
    /// # Errors
    ///
    /// Returns `op`'s error, or a redb error from the commit.
    #[cfg(test)]
    pub(crate) fn write<T>(
        &self,
        op: impl FnOnce(&WriteTransaction) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        let txn = self.db.begin_write()?;
        let value = op(&txn)?;
        txn.commit()?;
        Ok(value)
    }
}

impl<B: EventStoreStorage> EventStore<B> {
    /// The applied state of `author`'s chain, or `None` if the author has no events.
    ///
    /// # Errors
    ///
    /// Returns a redb error if the read fails, or [`StoreError::Corrupt`].
    pub fn chain(&self, author: &AuthorKey) -> Result<Option<Chain>, StoreError> {
        self.db.with_read(|rows| {
            rows.get("chains", author.as_slice())?
                .map(|row| Chain::decode(&row))
                .transpose()
        })
    }

    /// The applied state of every author's chain, in author order. An author with no applied event
    /// has no row, so it is not listed.
    ///
    /// # Errors
    ///
    /// Returns a redb error if the read fails, or [`StoreError::Corrupt`].
    pub fn chains(&self) -> Result<Vec<(AuthorKey, Chain)>, StoreError> {
        self.db.with_read(|rows| {
            rows.scan_all("chains")?
                .into_iter()
                .map(|(author, state)| {
                    let author: AuthorKey = author
                        .try_into()
                        .map_err(|_err| corrupt("a chain row has the wrong author length"))?;
                    Ok((author, Chain::decode(&state)?))
                })
                .collect()
        })
    }

    /// Whether the event with this ID applies, in the resolved state.
    ///
    /// # Errors
    ///
    /// Returns a redb error if the read fails.
    pub fn event_applied(&self, id: &Hash) -> Result<bool, StoreError> {
        self.db
            .with_read(|rows| Ok(rows.get("applied", id.as_bytes())?.is_some()))
    }

    /// The keys that are members of `group` in the resolved state, sorted. A member with access
    /// at the end of the causal history is listed, and a removed member is not.
    ///
    /// Resolving a roster folds the whole store, so the answer is
    /// memoized per group at the store's current generation (#13043):
    /// repeated reads — the relay gate asks once per message — are
    /// served from the memo until the next committed ingest or prune
    /// moves the generation, and only the first read at a new
    /// generation pays the fold. A membership change therefore takes
    /// effect on the first read after it is ingested, exactly as it
    /// did when every read resolved the store. The memo retains at
    /// most [`MAX_ROSTER_CACHE_ENTRIES`] results and skips rosters
    /// larger than [`MAX_CACHED_ROSTER_AUTHORS`], bounding attacker-
    /// selected negative entries and cached roster payload.
    ///
    /// # Errors
    ///
    /// Returns a redb error if the read fails, or [`StoreError::Corrupt`].
    pub fn roster(&self, group: &Hash) -> Result<Vec<AuthorKey>, StoreError> {
        if let Some(roster) = self.cached_roster(group) {
            return Ok(roster);
        }
        let resolved = self.db.with_read(|rows| {
            let mut txn = &mut *rows;
            let (stored, forks, headers) = resolve::load(&mut txn)?;
            let residue = compaction::load_residue_rows(&mut txn)?;
            resolve::resolve(&stored, &forks, &headers, &residue)
        })?;
        let roster = resolve::roster_of(&resolved, group);
        let mut cache = self.lock_roster_cache();
        if cache.generation != self.generation {
            cache.entries.clear();
            cache.order.clear();
            cache.generation = self.generation;
        }
        if roster.len() <= MAX_CACHED_ROSTER_AUTHORS && !cache.entries.contains_key(group) {
            while cache.entries.len() >= MAX_ROSTER_CACHE_ENTRIES {
                if let Some(oldest) = cache.order.pop_front() {
                    cache.entries.remove(&oldest);
                }
            }
            cache.order.push_back(*group);
            cache.entries.insert(*group, roster.clone());
        }
        cache.resolutions = cache.resolutions.saturating_add(1);
        Ok(roster)
    }

    /// The roster of `group` memoized at the store's current
    /// generation, if a read already resolved it there (#13043).
    fn cached_roster(&self, group: &Hash) -> Option<Vec<AuthorKey>> {
        let cache = self.lock_roster_cache();
        if cache.generation != self.generation {
            return None;
        }
        cache.entries.get(group).cloned()
    }

    /// The roster cache, recovering a poisoned lock: the cache is a
    /// memo over the store's own reads, so entries written before a
    /// panic are still answers the store itself produced, and the
    /// generation keying drops them at the next committed change.
    fn lock_roster_cache(&self) -> std::sync::MutexGuard<'_, RosterCache> {
        self.roster_cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// How many full load-and-resolve runs roster reads have performed
    /// (#13043). Before the roster memo this grew with every read; it
    /// now grows only on the first roster read at a new store
    /// generation, so a caller can check that its read rate is not
    /// turning into whole-store folds.
    pub fn roster_resolutions(&self) -> u64 {
        self.lock_roster_cache().resolutions
    }

    /// Number of roster results retained by the memo at the current generation.
    pub fn roster_cache_entries(&self) -> usize {
        self.lock_roster_cache().entries.len()
    }

    /// Key and author payload bytes retained by the memo. Allocator bookkeeping is excluded;
    /// both the number of entries and authors per entry have fixed limits.
    pub fn roster_cache_payload_bytes(&self) -> usize {
        let cache = self.lock_roster_cache();
        cache.entries.len() * std::mem::size_of::<Hash>()
            + cache
                .entries
                .values()
                .map(|roster| roster.len() * std::mem::size_of::<AuthorKey>())
                .sum::<usize>()
    }

    /// The stored event at `(author, seq)`, applied or not.
    ///
    /// # Errors
    ///
    /// Returns a redb error if the read fails, or [`StoreError::Corrupt`].
    pub fn event(&self, author: &AuthorKey, seq: SeqNum) -> Result<Option<Event>, StoreError> {
        let key = position_key(author, seq);
        self.db.with_read(|rows| {
            rows.get("events", &key)?
                .map(|bytes| self.decode_stored_event(&bytes))
                .transpose()
        })
    }

    /// The stored event with this ID, applied or not.
    ///
    /// # Errors
    ///
    /// Returns a redb error if the read fails, or [`StoreError::Corrupt`].
    pub fn event_by_id(&self, id: &Hash) -> Result<Option<Event>, StoreError> {
        self.db.with_read(|rows| {
            let Some(position) = rows.get("hashes", id.as_bytes())? else {
                return Ok(None);
            };
            rows.get("events", &position)?
                .map(|bytes| self.decode_stored_event(&bytes))
                .transpose()
        })
    }

    /// The stored body of the event with this ID, byte-identical to the body the author's
    /// header commits to. Bodies are stored at ingest when present (see
    /// [`EventStore::ingest_with_body`]) and carried by range sync.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::MissingBody`] when the event is header-only, its body never
    /// arrived, or no event with this ID is stored; a redb error if the read fails.
    pub fn event_body(&self, id: &Hash) -> Result<Vec<u8>, StoreError> {
        self.db
            .with_read(|rows| match rows.get("bodies", id.as_bytes())? {
                Some(body) => Ok(body),
                None => Err(StoreError::MissingBody { id: *id }),
            })
    }

    /// The stored body of the event with this ID, or `None` when there is none. The range
    /// sync sender's view of [`EventStore::event_body`]: a missing body is not an error
    /// there, the event simply travels without one, as it did before bodies were carried.
    pub(crate) fn stored_body(&self, id: &Hash) -> Result<Option<Vec<u8>>, StoreError> {
        self.db.with_read(|rows| rows.get("bodies", id.as_bytes()))
    }

    /// The fork proof that freezes `author`'s chain: the one at the author's lowest fork point, if
    /// the author has forked. Proofs at higher points are kept as well, and this does not return
    /// them.
    ///
    /// # Errors
    ///
    /// Returns a redb error if the read fails, or [`StoreError::Corrupt`].
    pub fn fork_proof(&self, author: &AuthorKey) -> Result<Option<ForkProof>, StoreError> {
        self.db.with_read(|rows| {
            let mut txn = &mut *rows;
            lowest_proof_rows(&mut txn, author)
        })
    }

    /// The positions, as `(author, seq)`, of the stored events in `group`.
    ///
    /// # Errors
    ///
    /// Returns a redb error if the read fails, or [`StoreError::Corrupt`].
    pub fn group_members(&self, group: &Hash) -> Result<Vec<(AuthorKey, SeqNum)>, StoreError> {
        self.db.with_read(|rows| {
            let mut members = rows
                .multi_values("groups", group.as_bytes())?
                .iter()
                .map(|position| split_position(position))
                .collect::<Result<Vec<_>, _>>()?;
            members.sort_unstable();
            Ok(members)
        })
    }

    /// Checks the persisted indexes and waiting rows through the selected
    /// backend. Used by the generic store-traits surface for both native and
    /// tenant stores.
    pub(crate) fn check_invariants_backend(&self) -> Result<(), StoreError> {
        self.db
            .with_read(|rows| check_invariants_rows(rows, &self.waiting, self.limits))
    }

    /// Runs one ingest operation inside the backend's owned write transaction.
    /// On an error the in-memory waiting pool may have moved ahead of storage,
    /// so rebuild it from the committed rows before allowing another call.
    fn transact_shared<T>(
        &mut self,
        now_ms: u64,
        op: impl FnOnce(&mut Mirror<'_>) -> Result<(T, bool), StoreError>,
    ) -> Result<T, StoreError> {
        if self.unusable {
            return Err(StoreError::Unusable);
        }
        let mut changed = false;
        let result = self.db.with_write(|txn| {
            let mut mirror = Mirror {
                txn: &mut *txn,
                pool: &mut self.waiting,
                arrivals: &mut self.next_arrival,
            };
            let (value, did_change) = op(&mut mirror)?;
            changed = did_change;
            Ok((value, did_change))
        });
        if result.is_err() && self.reload(now_ms).is_err() {
            self.unusable = true;
        }
        if changed {
            self.generation = self.generation.wrapping_add(1);
        }
        result
    }
}

fn check_invariants_rows<T: RowRead + ?Sized>(
    rows: &mut T,
    waiting: &WaitingPool<Hash, Event>,
    limits: WaitingLimits,
) -> Result<(), StoreError> {
    let events: HashMap<Vec<u8>, Vec<u8>> = rows.scan_all("events")?.into_iter().collect();
    let hashes: HashMap<Vec<u8>, Vec<u8>> = rows.scan_all("hashes")?.into_iter().collect();
    let chains: HashMap<Vec<u8>, Vec<u8>> = rows.scan_all("chains")?.into_iter().collect();
    let proof_ids: HashMap<Vec<u8>, Vec<u8>> = rows.scan_all("proof_ids")?.into_iter().collect();
    let proof_headers: HashMap<Vec<u8>, Vec<u8>> =
        rows.scan_all("proof_headers")?.into_iter().collect();
    let compacted_rows = compaction::load_residue_rows(rows)?;
    let compacted: HashMap<Vec<u8>, compaction::Residue> = compacted_rows
        .into_iter()
        .map(|item| (position_key(&item.author, item.seq).to_vec(), item))
        .collect();
    let mut fork_points = HashMap::<AuthorKey, SeqNum>::new();
    let mut forks = Vec::new();
    for (position, bytes) in rows.scan_all("forks")? {
        let (author, seq) = split_position(&position)?;
        let proof = decode_proof(&bytes)?;
        if proof.seq != seq {
            return Err(corrupt("a fork proof is stored at another fork point"));
        }
        fork_points
            .entry(author)
            .and_modify(|point| *point = (*point).min(seq))
            .or_insert(seq);
        forks.push((author, proof));
    }

    for (position, bytes) in &events {
        let (author, seq) = split_position(position)?;
        let event = decode_stored(bytes)?;
        if *event.header.verifying_key.as_bytes() != author || event.header.seq_num != seq {
            return Err(corrupt("an event is stored under another position"));
        }
        if hashes.get(event.id.as_bytes().as_slice()) != Some(position) {
            return Err(corrupt("an event is not indexed under its ID"));
        }
        if let Some(group) = event.header.extensions.group
            && !rows
                .multi_values("groups", group.as_bytes())?
                .iter()
                .any(|member| member == position)
        {
            return Err(corrupt("an event is missing from its group index"));
        }
    }

    for (id, position) in &hashes {
        let id_hash = hash_of(id)?;
        if let Some(bytes) = events.get(position) {
            if Hash::digest(bytes) != id_hash {
                return Err(corrupt("an ID does not match the event it points at"));
            }
        } else if !compacted
            .get(position)
            .is_some_and(|residue| residue.id == id_hash)
        {
            return Err(corrupt("an ID points at no stored event"));
        }
    }

    for (author_bytes, chain_bytes) in &chains {
        let author: AuthorKey = author_bytes
            .as_slice()
            .try_into()
            .map_err(|_err| corrupt("a chain row has a short author key"))?;
        let chain = Chain::decode(chain_bytes)?;
        if chain.next_seq == 0 && !chain.frozen {
            return Err(corrupt(
                "a chain with no applied event and no fork has a row",
            ));
        }
        for seq in 0..chain.next_seq {
            let position = position_key(&author, seq).to_vec();
            if !events.contains_key(&position) && !compacted.contains_key(&position) {
                return Err(corrupt(format!("applied sequence {seq} is not stored")));
            }
        }
        if let Some(head) = chain.head {
            let position = position_key(&author, chain.next_seq.saturating_sub(1)).to_vec();
            let matches = events
                .get(&position)
                .is_some_and(|bytes| Hash::digest(bytes) == head)
                || compacted
                    .get(&position)
                    .is_some_and(|residue| residue.id == head);
            if !matches {
                return Err(corrupt("the head of a chain does not match its event"));
            }
        }
        match (chain.frozen, fork_points.get(&author)) {
            (false, None) => {}
            (true, Some(point)) if *point >= chain.next_seq => {}
            _ => return Err(corrupt("a frozen chain and its fork proof disagree")),
        }
    }

    for (author, proof) in &forks {
        let chain = chains
            .get(author.as_slice())
            .map(|bytes| Chain::decode(bytes))
            .transpose()?;
        if !chain.is_some_and(|chain| chain.frozen) {
            return Err(corrupt(
                "a fork proof belongs to a chain that is not frozen",
            ));
        }
        for header in [&proof.first, &proof.second] {
            if proof_ids
                .get(header.id.as_bytes().as_slice())
                .map(Vec::as_slice)
                != Some(author.as_slice())
                || proof_headers
                    .get(header.id.as_bytes().as_slice())
                    .map(Vec::as_slice)
                    != Some(header.bytes.as_slice())
            {
                return Err(corrupt("a fork proof header is not indexed with its bytes"));
            }
        }
    }

    for (position, residue) in &compacted {
        if events.contains_key(position)
            || hashes.get(residue.id.as_bytes().as_slice()) != Some(position)
        {
            return Err(corrupt("a compacted position and its ID index disagree"));
        }
    }

    let mut total = 0;
    let mut per_author = BTreeMap::<AuthorKey, usize>::new();
    for (id_bytes, value) in rows.scan_all("waiting")? {
        let id = hash_of(&id_bytes)?;
        let row = Row::decode(id, &value)?;
        row_event(&row)?;
        if hashes.contains_key(id.as_bytes().as_slice()) || !waiting.contains(&id) {
            return Err(corrupt("a waiting row and the in-memory pool disagree"));
        }
        for dep in &row.deps {
            if hashes.contains_key(dep.as_bytes().as_slice())
                || proof_ids.contains_key(dep.as_bytes().as_slice())
            {
                return Err(corrupt(
                    "a waiting event waits for a dependency that is present",
                ));
            }
            if !rows
                .multi_values("waiting_by_dep", dep.as_bytes())?
                .iter()
                .any(|waiter| waiter.as_slice() == id.as_bytes())
            {
                return Err(corrupt(
                    "a waiting event is missing from its dependency index",
                ));
            }
        }
        *per_author.entry(row.author).or_default() += 1;
        total += 1;
    }
    if total != waiting.len()
        || per_author.iter().any(|(author, count)| {
            *count > limits.per_author() || waiting.waiting_count(*author) != *count
        })
    {
        return Err(corrupt("the waiting pool and persisted rows disagree"));
    }
    Ok(())
}

impl EventStore<Database> {
    /// Prunes events behind a causal cut that are not in the protected causal past.
    ///
    /// What must survive:
    /// - every event back to the causal past of each open removal (needed by membership voidness check)
    ///   and open frontier.
    /// - events that are dependencies or active backlinks of surviving events.
    ///
    /// Pruned events are removed from event storage (events, hashes, groups, actions, applied)
    /// while keeping chain and index consistency and avoiding corrupting active backlink walks.
    ///
    /// Compacted residue (#3797) takes part like a stored event (#13401,
    /// Option A). A residue position is a node of the causal graph with the
    /// edges its residue row records (its backlink and its `after`
    /// frontier), so the walks see the same graph they would have seen
    /// before compaction. A residue behind the cut that nothing protects is
    /// erased with its `compacted`, `hashes` and `applied` rows; the
    /// presence compaction preserved goes exactly where a stored event's
    /// would. The chain rewrite counts surviving residue positions as
    /// applied, so a chain whose surviving prefix ends at a residue keeps
    /// that residue as its head.
    ///
    /// # Errors
    ///
    /// Returns a redb error if the write transaction fails, or
    /// [`StoreError::Corrupt`].
    pub fn prune_behind_cut(
        &mut self,
        cut: &[Hash],
        protected: &[Hash],
    ) -> Result<usize, StoreError> {
        if self.unusable {
            return Err(StoreError::Unusable);
        }
        if cut.is_empty() {
            return Ok(0);
        }

        // Residue rows are read before the write transaction: a store that
        // was never compacted may not have the table, and opening it for
        // write would create it (#13401).
        let residue = {
            let read = self.db.begin_read()?;
            compaction::load_residue_read(&read)?
        };

        let txn = self.db.begin_write()?;
        let (events_by_id, to_prune) = {
            let events_table = txn.open_table(EVENTS)?;
            let actions_table = txn.open_table(ACTIONS)?;

            struct StoredMeta {
                author: AuthorKey,
                seq: SeqNum,
                parents: Vec<Hash>,
                group: Option<Hash>,
                has_action: bool,
                compacted: bool,
                position: [u8; POSITION_LEN],
            }

            let mut events_by_id: HashMap<Hash, StoredMeta> = HashMap::new();
            for row in events_table.iter()? {
                let (pos_bytes, event_bytes) = row?;
                let event = self.decode_stored_event(event_bytes.value())?;
                let (author, seq) = split_position(pos_bytes.value())?;
                let mut position = [0u8; POSITION_LEN];
                position.copy_from_slice(pos_bytes.value());
                let mut parents = event.header.extensions.after.clone();
                if let Some(backlink) = event.header.backlink {
                    parents.push(backlink);
                }
                // A note revision's causal references live in its note operation, not in
                // `after`: the note it revises and the parent revisions it builds on are
                // dependencies too, so a surviving revision keeps its note and its whole
                // parent history alive through a prune (#3814).
                if let Some(id_store::notes::NoteOp::Revise {
                    note,
                    parents: note_parents,
                    ..
                }) = &event.header.extensions.note
                {
                    parents.push(*note);
                    parents.extend(note_parents.iter().copied());
                }
                // A note policy event's causal references live in its note operation
                // the same way (#16717): the note it governs and the policy events it
                // supersedes are dependencies, so a surviving policy event keeps its
                // note and its whole policy chain alive through a prune — otherwise
                // rebuilding after the prune would fail the fold or silently reopen
                // the note's policy.
                if let Some(id_store::notes::NoteOp::SetAccess {
                    note,
                    parents: policy_parents,
                    ..
                }) = &event.header.extensions.note
                {
                    parents.push(*note);
                    parents.extend(policy_parents.iter().copied());
                }
                // A note link's references live in its link operation, not in the after field:
                // the source note, the asserting revision, the target note, and the
                // optional pinned revision are dependencies too, so a surviving link
                // keeps them alive through a prune; otherwise rebuilding the link
                // projection after the prune would fail with UnknownTarget (#3816).
                if let Some(id_store::note_links::NoteLinkOp::Assert {
                    source,
                    revision,
                    target,
                    pin,
                    ..
                }) = &event.header.extensions.link
                {
                    parents.push(*source);
                    parents.push(*revision);
                    parents.push(*target);
                    if let Some(pin) = pin {
                        parents.push(*pin);
                    }
                }
                let has_action = actions_table.get(event.id.as_bytes().as_slice())?.is_some();
                events_by_id.insert(
                    event.id,
                    StoredMeta {
                        author,
                        seq,
                        parents,
                        group: event.header.extensions.group,
                        has_action,
                        compacted: false,
                        position,
                    },
                );
            }
            // A compacted event is still a node of the causal graph: its
            // residue keeps its backlink and `after` edges. Compaction only
            // compacts events with no group row, membership action or
            // device operation, so a residue has none to erase (#13401).
            for item in &residue {
                let mut parents = item.after.clone();
                if let Some(backlink) = item.backlink {
                    parents.push(backlink);
                }
                events_by_id.insert(
                    item.id,
                    StoredMeta {
                        author: item.author,
                        seq: item.seq,
                        parents,
                        group: None,
                        has_action: false,
                        compacted: true,
                        position: position_key(&item.author, item.seq),
                    },
                );
            }

            // Identify all events behind the cut (the cut roots and their causal ancestors)
            let mut behind_cut = HashSet::new();
            let mut queue = VecDeque::new();
            for &h in cut {
                if events_by_id.contains_key(&h) && behind_cut.insert(h) {
                    queue.push_back(h);
                }
            }
            while let Some(current) = queue.pop_front() {
                if let Some(meta) = events_by_id.get(&current) {
                    for &parent in &meta.parents {
                        if events_by_id.contains_key(&parent) && behind_cut.insert(parent) {
                            queue.push_back(parent);
                        }
                    }
                }
            }

            // Identify what must survive:
            // 1. All events in `protected` and their causal ancestors.
            // 2. All events NOT behind the cut and their causal ancestors (to protect open frontiers
            //    and prevent corrupting active backlink walks).
            let mut must_survive = HashSet::new();
            let mut queue = VecDeque::new();
            for &h in protected {
                if events_by_id.contains_key(&h) && must_survive.insert(h) {
                    queue.push_back(h);
                }
            }
            for &h in events_by_id.keys() {
                if !behind_cut.contains(&h) && must_survive.insert(h) {
                    queue.push_back(h);
                }
            }
            while let Some(current) = queue.pop_front() {
                if let Some(meta) = events_by_id.get(&current) {
                    for &parent in &meta.parents {
                        if events_by_id.contains_key(&parent) && must_survive.insert(parent) {
                            queue.push_back(parent);
                        }
                    }
                }
            }

            let to_prune: Vec<Hash> = behind_cut
                .into_iter()
                .filter(|h| !must_survive.contains(h))
                .collect();

            (events_by_id, to_prune)
        };

        let count = to_prune.len();
        if count == 0 {
            txn.abort()?;
            return Ok(0);
        }

        let prune_set: HashSet<Hash> = to_prune.iter().copied().collect();
        let mut affected_authors = HashSet::new();

        {
            let mut events_table = txn.open_table(EVENTS)?;
            let mut hashes_table = txn.open_table(HASHES)?;
            let mut groups_table = txn.open_multimap_table(GROUPS)?;
            let mut actions_table = txn.open_table(ACTIONS)?;
            let mut device_ops_table = txn.open_table(DEVICE_OPS)?;
            let mut applied_table = txn.open_table(APPLIED)?;
            let mut compacted_table = if residue.is_empty() {
                None
            } else {
                Some(txn.open_table(COMPACTED)?)
            };

            for id in &to_prune {
                if let Some(meta) = events_by_id.get(id) {
                    affected_authors.insert(meta.author);
                    if meta.compacted {
                        // A residue's bytes are already gone; its presence
                        // rows go now (#13401).
                        if let Some(table) = compacted_table.as_mut() {
                            table.remove(meta.position.as_slice())?;
                        }
                        hashes_table.remove(id.as_bytes().as_slice())?;
                        applied_table.remove(id.as_bytes().as_slice())?;
                        continue;
                    }
                    events_table.remove(meta.position.as_slice())?;
                    hashes_table.remove(id.as_bytes().as_slice())?;
                    if let Some(group) = meta.group {
                        groups_table
                            .remove(group.as_bytes().as_slice(), meta.position.as_slice())?;
                    }
                    if meta.has_action {
                        actions_table.remove(id.as_bytes().as_slice())?;
                    }
                    device_ops_table.remove(id.as_bytes().as_slice())?;
                    applied_table.remove(id.as_bytes().as_slice())?;
                }
            }
        }

        {
            let mut chains_table = txn.open_table(CHAINS)?;
            let forks_table = txn.open_table(FORKS)?;

            for author in affected_authors {
                let mut surviving: Vec<(&Hash, SeqNum)> = events_by_id
                    .iter()
                    .filter(|(id, meta)| meta.author == author && !prune_set.contains(id))
                    .map(|(id, meta)| (id, meta.seq))
                    .collect();
                surviving.sort_by_key(|(_, seq)| *seq);

                let has_fork = lowest_proof(&forks_table, &author)?.is_some();
                let current_chain = chains_table
                    .get(author.as_slice())?
                    .map(|r| Chain::decode(r.value()))
                    .transpose()?;
                let frozen = current_chain.is_some_and(|c| c.frozen) || has_fork;

                if let Some(&(head_id, max_seq)) = surviving.last() {
                    let chain = Chain {
                        next_seq: max_seq.saturating_add(1),
                        head: Some(*head_id),
                        frozen,
                    };
                    chains_table.insert(author.as_slice(), chain.encode().as_slice())?;
                } else if frozen {
                    let chain = Chain {
                        next_seq: 0,
                        head: None,
                        frozen: true,
                    };
                    chains_table.insert(author.as_slice(), chain.encode().as_slice())?;
                } else {
                    chains_table.remove(author.as_slice())?;
                }
            }
        }

        txn.commit()?;
        // Pruned events leave the stored set, so memoized reads (the
        // roster cache, #13043, and stored decodes, #15328) must re-resolve.
        self.generation = self.generation.wrapping_add(1);
        Ok(count)
    }

    /// Checks the store's own rows against each other: every applied sequence is
    /// stored or compacted, every head matches its event, every index points at a
    /// stored event or a residue, and each frozen chain has a matching fork proof.
    /// The waiting rows agree with the pool, the dependency index, and the applied
    /// state.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Corrupt`] for the first mismatch found, or a redb
    /// error if a read fails.
    pub fn check_invariants(&self) -> Result<(), StoreError> {
        let txn = self.db.begin_read()?;
        let events = txn.open_table(EVENTS)?;
        let hashes = txn.open_table(HASHES)?;
        let applied = txn.open_table(APPLIED)?;
        let chains = txn.open_table(CHAINS)?;
        let forks = txn.open_table(FORKS)?;
        let groups = txn.open_multimap_table(GROUPS)?;
        let proof_ids = txn.open_table(PROOF_IDS)?;
        let proof_headers = txn.open_table(PROOF_HEADERS)?;
        let residue = compaction::load_residue_read(&txn)?;
        let compacted: HashMap<Vec<u8>, &compaction::Residue> = residue
            .iter()
            .map(|item| (position_key(&item.author, item.seq).to_vec(), item))
            .collect();
        let mut after_by_position: HashMap<[u8; POSITION_LEN], Vec<Hash>> = HashMap::new();

        for row in events.iter()? {
            let (position, bytes) = row?;
            let (author, seq) = split_position(position.value())?;
            let event = decode_stored(bytes.value())?;
            let mut position_key = [0; POSITION_LEN];
            position_key.copy_from_slice(position.value());
            if applied.get(event.id.as_bytes().as_slice())?.is_some() {
                after_by_position.insert(position_key, event.header.extensions.after.clone());
            }
            if *event.header.verifying_key.as_bytes() != author || event.header.seq_num != seq {
                return Err(corrupt("an event is stored under another position"));
            }
            let indexed = hashes.get(event.id.as_bytes().as_slice())?;
            if indexed.map(|found| found.value().to_vec()) != Some(position.value().to_vec()) {
                return Err(corrupt("an event is not indexed under its ID"));
            }
            if let Some(group) = event.header.extensions.group {
                let mut found = false;
                for member in groups.get(group.as_bytes().as_slice())? {
                    found |= member?.value() == position.value();
                }
                if !found {
                    return Err(corrupt("an event is missing from its group index"));
                }
            }
        }

        for row in hashes.iter()? {
            let (id, position) = row?;
            match events.get(position.value())? {
                Some(stored) => {
                    if Hash::digest(stored.value()) != hash_of(id.value())? {
                        return Err(corrupt("an ID does not match the event it points at"));
                    }
                }
                None => {
                    // A compacted event's ID still points at its position; the
                    // residue there must name the same ID (#3797).
                    let id_hash = hash_of(id.value())?;
                    let found = compacted
                        .get(position.value())
                        .is_some_and(|residue| residue.id == id_hash);
                    if !found {
                        return Err(corrupt("an ID points at no stored event"));
                    }
                }
            }
        }

        for row in chains.iter()? {
            let (author_bytes, chain_bytes) = row?;
            let author: AuthorKey = author_bytes
                .value()
                .try_into()
                .map_err(|_err| corrupt("a chain row has a short author key"))?;
            let chain = Chain::decode(chain_bytes.value())?;
            if chain.next_seq == 0 && !chain.frozen {
                return Err(corrupt(
                    "a chain with no applied event and no fork has a row",
                ));
            }
            for seq in 0..chain.next_seq {
                let key = position_key(&author, seq);
                if let Some(stored) = events.get(key.as_slice())? {
                    // The first pass decoded and verified the same row in this
                    // read transaction. Reuse just its dependency list here.
                    let Some(deps) = after_by_position.get(&key) else {
                        return Err(corrupt("an applied event was not decoded"));
                    };
                    for dep in deps {
                        if !present_in(&hashes, &proof_ids, dep)? {
                            return Err(corrupt(
                                "an applied event rests on an event that is not present",
                            ));
                        }
                    }
                } else if !compacted.contains_key(key.as_slice()) {
                    // A compacted position counts as stored: the residue is
                    // the record that the event stood there and applied (#3797).
                    return Err(corrupt(format!("applied sequence {seq} is not stored")));
                }
            }
            if let Some(head) = chain.head {
                let last = chain.next_seq.saturating_sub(1);
                let key = position_key(&author, last);
                // The head may be a compacted position: its residue names the
                // head's ID (#3797).
                let matches = match events.get(key.as_slice())? {
                    Some(stored) => Hash::digest(stored.value()) == head,
                    None => match compacted.get(key.as_slice()) {
                        Some(residue) => residue.id == head,
                        None => {
                            return Err(corrupt("the head of a chain is not stored"));
                        }
                    },
                };
                if !matches {
                    return Err(corrupt("the head of a chain does not match its event"));
                }
            }
            let proof = lowest_proof(&forks, &author)?;
            match (chain.frozen, proof) {
                (false, None) => {}
                (true, Some(proof)) if proof.seq >= chain.next_seq => {}
                _ => {
                    return Err(corrupt(
                        "a frozen chain has no fork proof at or above its applied prefix, or an open chain has one",
                    ));
                }
            }
        }

        for row in forks.iter()? {
            let (point, proof_bytes) = row?;
            let (author, seq) = split_position(point.value())?;
            let chain = chains
                .get(author.as_slice())?
                .map(|row| Chain::decode(row.value()))
                .transpose()?;
            if !chain.is_some_and(|chain| chain.frozen) {
                return Err(corrupt(
                    "a fork proof belongs to a chain that is not frozen",
                ));
            }
            let proof = decode_proof(proof_bytes.value())?;
            if proof.seq != seq {
                return Err(corrupt("a fork proof is stored at another fork point"));
            }
            for header in [&proof.first, &proof.second] {
                let indexed = proof_ids.get(header.id.as_bytes().as_slice())?;
                if indexed.map(|row| row.value().to_vec()) != Some(author.to_vec()) {
                    return Err(corrupt("a fork proof header is not indexed as present"));
                }
                let kept = proof_headers.get(header.id.as_bytes().as_slice())?;
                if kept.map(|row| row.value().to_vec()) != Some(header.bytes.clone()) {
                    return Err(corrupt("a fork proof header is not kept with its bytes"));
                }
            }
        }
        for (position, residue) in &compacted {
            if events.get(position.as_slice())?.is_some() {
                return Err(corrupt("a position is both stored and compacted"));
            }
            let indexed = hashes.get(residue.id.as_bytes().as_slice())?;
            if indexed.map(|row| row.value().to_vec()) != Some(position.clone()) {
                return Err(corrupt("a compacted event is not indexed under its ID"));
            }
        }

        self.check_waiting()
    }

    /// Checks the waiting rows against the pool and the applied state. Each row decodes and names
    /// its event, is held by the pool, and is not stored. Each dependency it waits for is not
    /// present, and the dependency index lists exactly those. The pool's counts match the rows,
    /// and no author is over the cap.
    fn check_waiting(&self) -> Result<(), StoreError> {
        let txn = self.db.begin_read()?;
        let rows = txn.open_table(WAITING)?;
        let by_dep = txn.open_multimap_table(WAITING_BY_DEP)?;
        let hashes = txn.open_table(HASHES)?;
        let proof_ids = txn.open_table(PROOF_IDS)?;
        let mut per_author: BTreeMap<AuthorKey, usize> = BTreeMap::new();
        let mut total = 0;
        for entry in rows.iter()? {
            let (key, value) = entry?;
            let row = Row::decode(hash_of(key.value())?, value.value())?;
            row_event(&row)?;
            if hashes.get(row.id.as_bytes().as_slice())?.is_some() {
                return Err(corrupt("a waiting event is also stored"));
            }
            if !self.waiting.contains(&row.id) {
                return Err(corrupt("a waiting row is not held by the pool"));
            }
            for dep in &row.deps {
                if present_in(&hashes, &proof_ids, dep)? {
                    return Err(corrupt(
                        "a waiting event waits for a dependency that is present",
                    ));
                }
                let mut indexed = false;
                for waiter in by_dep.get(dep.as_bytes().as_slice())? {
                    indexed |= hash_of(waiter?.value())? == row.id;
                }
                if !indexed {
                    return Err(corrupt(
                        "a waiting event is missing from the dependency index",
                    ));
                }
            }
            *per_author.entry(row.author).or_default() += 1;
            total += 1;
        }
        for entry in by_dep.iter()? {
            let (dep, waiters) = entry?;
            for waiter in waiters {
                let waiter = hash_of(waiter?.value())?;
                let found = rows.get(waiter.as_bytes().as_slice())?.ok_or_else(|| {
                    corrupt("the dependency index names a waiting event with no row")
                })?;
                let row = Row::decode(waiter, found.value())?;
                if !row
                    .deps
                    .iter()
                    .any(|d| d.as_bytes().as_slice() == dep.value())
                {
                    return Err(corrupt(
                        "the dependency index names a row that does not wait for it",
                    ));
                }
            }
        }
        if total != self.waiting.len() {
            return Err(corrupt(
                "the pool holds a different number of events than the rows",
            ));
        }
        for (author, count) in per_author {
            if count > self.limits.per_author() || self.waiting.waiting_count(author) != count {
                return Err(corrupt(
                    "the pool's count for an author differs from the rows",
                ));
            }
        }
        Ok(())
    }

    /// The IDs of the held events, as their rows on disk name them, in ID order.
    ///
    /// # Errors
    ///
    /// Returns a redb error if the read fails, or [`StoreError::Corrupt`].
    pub fn waiting_ids(&self) -> Result<Vec<Hash>, StoreError> {
        let txn = self.db.begin_read()?;
        let rows = txn.open_table(WAITING)?;
        let mut ids = Vec::new();
        for entry in rows.iter()? {
            let (key, _value) = entry?;
            ids.push(hash_of(key.value())?);
        }
        Ok(ids)
    }

    /// Returns the waiting event with `id`, if held in the waiting pool.
    ///
    /// # Errors
    ///
    /// Returns a redb error if the read fails, or [`StoreError::Corrupt`].
    pub fn waiting_event(&self, id: &Hash) -> Result<Option<Event>, StoreError> {
        let txn = self.db.begin_read()?;
        let rows = txn.open_table(WAITING)?;
        let Some(found) = rows.get(id.as_bytes().as_slice())? else {
            return Ok(None);
        };
        let row = Row::decode(*id, found.value())?;
        row_event(&row).map(Some)
    }

    /// Runs `op` in one write transaction against the waiting pool and its rows. The transaction
    /// commits if `op` reports a change, and is aborted otherwise. If the call fails, the pool may
    /// have moved on from the rows, so it is rebuilt from them. If that fails too, the store
    /// refuses further calls.
    fn transact<T>(
        &mut self,
        now_ms: u64,
        op: impl FnOnce(&mut Mirror<'_>) -> Result<(T, bool), StoreError>,
    ) -> Result<T, StoreError> {
        if self.unusable {
            return Err(StoreError::Unusable);
        }
        let result = self.attempt(op);
        if result.is_err() && self.reload(now_ms).is_err() {
            self.unusable = true;
        }
        result
    }

    fn attempt<T>(
        &mut self,
        op: impl FnOnce(&mut Mirror<'_>) -> Result<(T, bool), StoreError>,
    ) -> Result<T, StoreError> {
        let txn = self.db.begin_write()?;
        let (value, changed) = with_write_transaction(txn, |rows| {
            let mut mirror = Mirror {
                txn: &mut **rows,
                pool: &mut self.waiting,
                arrivals: &mut self.next_arrival,
            };
            op(&mut mirror)
        })?;
        if changed {
            // A committed change moves the stored-state generation, so
            // memoized reads (the roster cache, #13043, and stored decodes,
            // #15328) re-resolve on the next read.
            self.generation = self.generation.wrapping_add(1);
        }
        Ok(value)
    }

    /// Runs redb's own integrity check on the file.
    ///
    /// # Errors
    ///
    /// Returns a redb error if the check cannot run.
    pub fn check_integrity(&mut self) -> Result<bool, StoreError> {
        Ok(self.db.check_integrity()?)
    }
}

/// Builds a new store under [`TEMP_NAME`], then renames it into place.
fn create_fresh<S: Storage>(storage: &S) -> Result<Database, StoreError> {
    storage.remove(TEMP_NAME)?;
    let db = storage.create_database(TEMP_NAME)?;
    initialize(&db)?;
    drop(db);
    storage.sync_file(TEMP_NAME)?;
    storage.sync_dir()?;
    storage.rename(TEMP_NAME, FILE_NAME)?;
    storage.sync_dir()?;
    Ok(storage.open_database(FILE_NAME)?)
}

/// Commits every table and the format row in one transaction.
fn initialize(db: &Database) -> Result<(), StoreError> {
    let txn = db.begin_write()?;
    txn.open_table(EVENTS)?;
    txn.open_table(HASHES)?;
    txn.open_table(CHAINS)?;
    txn.open_table(FORKS)?;
    txn.open_multimap_table(GROUPS)?;
    txn.open_table(PROOF_IDS)?;
    txn.open_table(PROOF_HEADERS)?;
    txn.open_table(WAITING)?;
    txn.open_multimap_table(WAITING_BY_DEP)?;
    txn.open_table(ACTIONS)?;
    txn.open_table(APPLIED)?;
    txn.open_table(BODIES)?;
    txn.open_table(TAG_FOLD)?;
    txn.open_table(COMPACTED)?;
    txn.open_table(FIRST_RECEIPTS)?;
    txn.open_table(TableDefinition::<&[u8], &[u8]>::new(body_material::TABLE))?;
    txn.open_table(BLOCKS)?;
    let mut meta = txn.open_table(META)?;
    meta.insert(FORMAT_KEY, FORMAT)?;
    drop(meta);
    txn.commit()?;
    Ok(())
}

/// Upgrades a format-v8 store to this format in place (see [`FORMAT_V8`]).
/// A store whose format row names anything else is left untouched, for
/// [`verify_schema`] to accept or refuse.
fn upgrade_from_v8(db: &Database) -> Result<(), StoreError> {
    let is_v8 = {
        let txn = db.begin_read()?;
        let Ok(meta) = txn.open_table(META) else {
            return Ok(());
        };
        matches!(meta.get(FORMAT_KEY)?, Some(found) if found.value() == FORMAT_V8)
    };
    if !is_v8 {
        return Ok(());
    }
    // A v8-labelled file missing a v8 table is not a store: refuse it before writing, so
    // NotAStore still leaves the file unchanged.
    verify_v8_tables(&db.begin_read()?)?;
    let txn = db.begin_write()?;
    txn.open_table(BODIES)?;
    let mut meta = txn.open_table(META)?;
    meta.insert(FORMAT_KEY, FORMAT)?;
    drop(meta);
    txn.commit()?;
    tracing::info!("upgraded the event store from format v8 to v9 (added the bodies table)");
    Ok(())
}

/// Checks that every table of format v8 exists. Format v9 adds only [`BODIES`].
fn verify_v8_tables(txn: &redb::ReadTransaction) -> Result<(), StoreError> {
    let missing = |err: redb::TableError| StoreError::NotAStore(err.to_string());
    txn.open_table(EVENTS).map_err(missing)?;
    txn.open_table(HASHES).map_err(missing)?;
    txn.open_table(CHAINS).map_err(missing)?;
    txn.open_table(FORKS).map_err(missing)?;
    txn.open_multimap_table(GROUPS).map_err(missing)?;
    txn.open_table(PROOF_IDS).map_err(missing)?;
    txn.open_table(PROOF_HEADERS).map_err(missing)?;
    txn.open_table(WAITING).map_err(missing)?;
    txn.open_multimap_table(WAITING_BY_DEP).map_err(missing)?;
    txn.open_table(ACTIONS).map_err(missing)?;
    txn.open_table(APPLIED).map_err(missing)?;
    Ok(())
}

/// Checks that every table exists and that the format row is this store's.
fn verify_schema(db: &Database) -> Result<(), StoreError> {
    let txn = db.begin_read()?;
    let missing = |err: redb::TableError| StoreError::NotAStore(err.to_string());
    verify_v8_tables(&txn)?;
    txn.open_table(BODIES).map_err(missing)?;
    let meta = txn.open_table(META).map_err(missing)?;
    match meta.get(FORMAT_KEY)? {
        Some(found) if found.value() == FORMAT => Ok(()),
        _ => Err(StoreError::NotAStore(
            "the format row is missing or names another format".to_owned(),
        )),
    }
}

/// Maps redb's open errors. A second opener is `InUse`. redb reports a file that
/// is not a database as an `InvalidData` I/O error, so that is `NotAStore`, and
/// any other I/O failure is `Io`. Everything else means the file is not a store.
fn open_error(err: DatabaseError) -> StoreError {
    match err {
        DatabaseError::DatabaseAlreadyOpen => StoreError::InUse,
        DatabaseError::Storage(StorageError::Io(err))
            if err.kind() != io::ErrorKind::InvalidData =>
        {
            StoreError::Io(err)
        }
        other => StoreError::NotAStore(other.to_string()),
    }
}

/// The key of `(author, seq)`: the author's bytes, then the sequence number.
pub(crate) fn position_key(author: &AuthorKey, seq: SeqNum) -> [u8; POSITION_LEN] {
    let mut key = [0u8; POSITION_LEN];
    key[..32].copy_from_slice(author);
    key[32..].copy_from_slice(&u64::from(seq).to_be_bytes());
    key
}

/// Splits a position key into its author and sequence number.
fn split_position(key: &[u8]) -> Result<(AuthorKey, SeqNum), StoreError> {
    let key: &[u8; POSITION_LEN] = key
        .try_into()
        .map_err(|_err| corrupt("a position key has the wrong length"))?;
    let author: AuthorKey = key[..32]
        .try_into()
        .map_err(|_err| corrupt("a position key has a short author"))?;
    Ok((author, seq_num(be_u64(&key[32..])?)?))
}

/// How many verified stored events [`decode_stored`] keeps. A full decode costs
/// a signature check (about 7 ms at the test profile's opt-level 0, #15328); a
/// hit costs a BLAKE3 digest of the row and a clone. Past this many entries the
/// memo starts over, which bounds its memory at a few megabytes.
const VERIFIED_CAPACITY: usize = 4096;

/// Stored events that already passed the full decode, keyed by the BLAKE3
/// digest of their bytes. Shared by every store in the process: the key is the
/// content, so two stores holding the same bytes hold the same verified event.
static VERIFIED: std::sync::OnceLock<Mutex<HashMap<[u8; 32], Event>>> = std::sync::OnceLock::new();

/// Decodes a stored event. A stored event decoded when it was accepted, so a
/// failure here means the file changed underneath the store.
///
/// The full decode ([`chain::decode`]) is a pure function of the bytes, so it
/// is memoized on their digest (#15328, folding the fold and
/// `check_invariants` reads that the ID-only path in `stored_id_at` could not
/// reach). Bytes received from a peer never come through here; they keep the
/// full decode at ingest.
///
/// Threat model, as for `stored_id_at`: the digest is recomputed from the
/// bytes actually read on every call, so a row rewritten underneath the store
/// has a digest the memo has never seen and goes through the full decode,
/// which refuses it as [`StoreError::Corrupt`]. A hit would need a second byte
/// string with the same BLAKE3 digest. Only successful decodes are kept, so a
/// refusal is never remembered as a pass.
fn decode_stored(bytes: &[u8]) -> Result<Event, StoreError> {
    let digest = *Hash::digest(bytes).as_bytes();
    let memo = VERIFIED.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(verified) = memo.lock()
        && let Some(event) = verified.get(&digest)
    {
        return Ok(event.clone());
    }
    let event = chain::decode(bytes)
        .map_err(|err| corrupt(format!("a stored event does not decode: {err}")))?;
    if let Ok(mut verified) = memo.lock() {
        if verified.len() >= VERIFIED_CAPACITY {
            verified.clear();
        }
        verified.insert(digest, event.clone());
    }
    Ok(event)
}

/// Decodes a row's event, and checks that the row names it: its ID, its author, and its sequence
/// number.
fn row_event(row: &Row) -> Result<Event, StoreError> {
    let event = chain::decode(&row.bytes)
        .map_err(|err| corrupt(format!("a waiting event does not decode: {err}")))?;
    let author = *event.header.verifying_key.as_bytes();
    if event.id != row.id || author != row.author || event.header.seq_num != row.seq {
        return Err(corrupt("a waiting row does not match its event"));
    }
    Ok(event)
}

/// Encodes a fork proof: the sequence number, the length of the first header,
/// then the two headers, ordered by ID.
pub(crate) fn encode_proof(seq: SeqNum, a: &Event, b: &Event) -> Result<Vec<u8>, StoreError> {
    let (first, second) = if a.id.as_bytes() <= b.id.as_bytes() {
        (a, b)
    } else {
        (b, a)
    };
    let length = u32::try_from(first.bytes.len())
        .map_err(|_err| corrupt("an event is too long for a fork proof"))?;
    let mut out = Vec::with_capacity(12 + first.bytes.len() + second.bytes.len());
    out.extend_from_slice(&u64::from(seq).to_be_bytes());
    out.extend_from_slice(&length.to_be_bytes());
    out.extend_from_slice(&first.bytes);
    out.extend_from_slice(&second.bytes);
    Ok(out)
}

fn decode_proof(bytes: &[u8]) -> Result<ForkProof, StoreError> {
    if bytes.len() < 12 {
        return Err(corrupt("a fork proof is shorter than its header"));
    }
    let seq = seq_num(be_u64(&bytes[..8])?)?;
    let length: [u8; 4] = bytes[8..12]
        .try_into()
        .map_err(|_err| corrupt("a fork proof has a short length"))?;
    let length = u32::from_be_bytes(length) as usize;
    let rest = &bytes[12..];
    if length > rest.len() {
        return Err(corrupt("a fork proof names more bytes than it holds"));
    }
    let (first, second) = rest.split_at(length);
    Ok(ForkProof {
        seq,
        first: decode_stored(first)?,
        second: decode_stored(second)?,
    })
}

/// Stores an accepted event at its position, and indexes it by ID and group.
/// A position that is already stored is refused, inside the same transaction.
pub fn store_event(mut txn: impl RowWrite, event: &Event) -> Result<(), StoreError> {
    let author = *event.header.verifying_key.as_bytes();
    let seq = event.header.seq_num;
    let key = position_key(&author, seq);
    if txn.get("events", key.as_slice())?.is_some() {
        return Err(StoreError::Occupied { seq });
    }
    txn.put("events", key.as_slice(), event.bytes.as_slice())?;
    txn.put("hashes", event.id.as_bytes().as_slice(), key.as_slice())?;
    if let Some(group) = event.header.extensions.group {
        txn.multi_put("groups", group.as_bytes().as_slice(), key.as_slice())?;
    }
    Ok(())
}

/// Stores the verified body of an event, by event ID. The caller has checked the body
/// against the header's commitment (hash and size); a body already stored is replaced by
/// the same bytes, because only the committed body ever passes that check.
pub fn store_body(mut txn: impl RowWrite, id: &Hash, body: &[u8]) -> Result<(), StoreError> {
    txn.put("bodies", id.as_bytes().as_slice(), body)
}

/// Writes an author's chain row.
pub fn store_chain(
    mut txn: impl RowWrite,
    author: &AuthorKey,
    chain: Chain,
) -> Result<(), StoreError> {
    txn.put("chains", author.as_slice(), chain.encode().as_slice())
}

/// Writes the fork proof at `seq`, replacing the proof at that point only. Both headers become
/// present, and their bytes are kept. A proof at a lower point later does not remove them.
pub fn store_fork(
    mut txn: impl RowWrite,
    author: &AuthorKey,
    seq: SeqNum,
    a: &Event,
    b: &Event,
) -> Result<(), StoreError> {
    let proof = encode_proof(seq, a, b)?;
    txn.put(
        "forks",
        position_key(author, seq).as_slice(),
        proof.as_slice(),
    )?;
    for header in [a, b] {
        txn.put(
            "proof_ids",
            header.id.as_bytes().as_slice(),
            author.as_slice(),
        )?;
        txn.put(
            "proof_headers",
            header.id.as_bytes().as_slice(),
            header.bytes.as_slice(),
        )?;
    }
    Ok(())
}

/// The fork proof at `author`'s `seq`, if the author has forked there. A proof above the
/// lowest point still governs its own sequence number: it keeps the two lowest IDs there.
pub(super) fn proof_at(
    forks: &impl ReadableTable<&'static [u8], &'static [u8]>,
    author: &AuthorKey,
    seq: SeqNum,
) -> Result<Option<ForkProof>, StoreError> {
    let row = forks.get(position_key(author, seq).as_slice())?;
    row.map(|row| decode_proof(row.value())).transpose()
}

/// The fork proof at `author`'s lowest fork point, if the author has forked. That point freezes
/// the chain. The rows are keyed by position, so the first row of the author's range is the lowest.
pub(super) fn lowest_proof(
    forks: &impl ReadableTable<&'static [u8], &'static [u8]>,
    author: &AuthorKey,
) -> Result<Option<ForkProof>, StoreError> {
    let start = position_key(author, 0);
    let end = position_key(author, SeqNum::MAX);
    match forks.range(start.as_slice()..=end.as_slice())?.next() {
        Some(row) => {
            let (_, proof) = row?;
            Ok(Some(decode_proof(proof.value())?))
        }
        None => Ok(None),
    }
}

/// The fork proof at `(author, seq)`, through the shared event-row interface.
pub(super) fn proof_at_rows<T: RowRead + ?Sized>(
    rows: &mut T,
    author: &AuthorKey,
    seq: SeqNum,
) -> Result<Option<ForkProof>, StoreError> {
    let key = position_key(author, seq);
    rows.get("forks", &key)?
        .map(|bytes| decode_proof(&bytes))
        .transpose()
}

/// The lowest fork proof for `author`, through the shared event-row interface.
pub(super) fn lowest_proof_rows<T: RowRead + ?Sized>(
    rows: &mut T,
    author: &AuthorKey,
) -> Result<Option<ForkProof>, StoreError> {
    for (key, bytes) in rows.scan_all("forks")? {
        let (found_author, _seq) = split_position(&key)?;
        if &found_author == author {
            return Ok(Some(decode_proof(&bytes)?));
        }
    }
    Ok(None)
}

impl<B: EventStoreStorage> EventStore<B> {
    /// The applied events of `author` with sequence numbers in `(after, until]`, in sequence
    /// order, at most `limit` of them. `after` is exclusive and `until` is inclusive. `None`
    /// leaves that side open. Events past a fork point are stored but not applied, so they are
    /// not returned.
    ///
    /// # Errors
    ///
    /// Returns a redb error if the read fails, or [`StoreError::Corrupt`].
    pub fn applied_events(
        &self,
        author: &AuthorKey,
        after: Option<SeqNum>,
        until: Option<SeqNum>,
        limit: usize,
    ) -> Result<Vec<Event>, StoreError> {
        let first = match after {
            Some(after) => after.checked_add(1),
            None => Some(0),
        };
        let Some(first) = first else {
            return Ok(Vec::new());
        };
        self.db.with_read(|rows| {
            let Some(chain_bytes) = rows.get("chains", author.as_slice())? else {
                return Ok(Vec::new());
            };
            let chain = Chain::decode(&chain_bytes)?;
            let Some(chain_last) = chain.next_seq.checked_sub(1) else {
                return Ok(Vec::new());
            };
            let last = until.unwrap_or(SeqNum::MAX).min(chain_last);
            if first > last {
                return Ok(Vec::new());
            }
            let mut found = Vec::new();
            let mut seq = first;
            while seq <= last && found.len() < limit {
                let key = position_key(author, seq);
                if let Some(bytes) = rows.get("events", &key)? {
                    let event = self.decode_stored_event(&bytes)?;
                    if rows.get("applied", event.id.as_bytes())?.is_some() {
                        found.push(event);
                    }
                }
                seq = match seq.checked_add(1) {
                    Some(next) => next,
                    None => break,
                };
            }
            Ok(found)
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use id_store::chain::{ChainExt, sign};
    use p2panda_core::SigningKey;

    fn key(n: u8) -> SigningKey {
        SigningKey::from_bytes(&[n; 32])
    }

    fn author(key: &SigningKey) -> AuthorKey {
        *key.verifying_key().as_bytes()
    }

    fn ext(kind: &str, group: Option<Hash>) -> ChainExt {
        ChainExt {
            kind: kind.to_owned(),
            group,
            after: Vec::new(),
            tag: None,
            document: None,
            removes: None,
            note: None,
            link: None,
            checkpoint: None,
            rotation: None,
            chat: None,
            anchor: None,
            thread: None,
        }
    }

    /// The first `count` events of `key`'s chain, each naming the one before.
    fn chain_of(key: &SigningKey, count: SeqNum) -> Vec<Event> {
        let mut events: Vec<Event> = Vec::new();
        for seq in 0..count {
            let backlink = events.last().map(|event| event.id);
            let event = sign(key, seq, backlink, None, ext("message", None)).unwrap();
            events.push(event);
        }
        events
    }

    #[test]
    fn test_decode_stored_memo_returns_the_verified_event_and_refuses_tampering() {
        let events = chain_of(&key(91), 1);
        let bytes = events[0].bytes.clone();
        let first = decode_stored(&bytes).unwrap();
        let again = decode_stored(&bytes).unwrap();
        assert_eq!(first, events[0]);
        assert_eq!(again, first);

        // A row rewritten after its bytes were memoized has another digest, so
        // it misses the memo and the full decode refuses it by name.
        let mut tampered = bytes;
        let last = tampered.len() - 1;
        tampered[last] ^= 0xff;
        for _ in 0..2 {
            assert!(matches!(
                decode_stored(&tampered),
                Err(StoreError::Corrupt(_))
            ));
        }
    }

    fn open_temp() -> (tempfile::TempDir, EventStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        (dir, store)
    }

    #[test]
    fn unknown_group_rosters_stay_empty_and_cache_is_bounded() {
        // Oracle: unknown group hashes have empty rosters, and querying
        // more distinct hashes than the memo capacity cannot increase
        // retained cache payload beyond its declared bound.
        let (_dir, store) = open_temp();
        for n in 0u64..(MAX_ROSTER_CACHE_ENTRIES as u64 + 64) {
            let group = Hash::digest(n.to_be_bytes());
            assert_eq!(store.roster(&group).unwrap(), [] as [[u8; 32]; 0]);
            assert!(store.roster_cache_entries() <= MAX_ROSTER_CACHE_ENTRIES);
            assert!(store.roster_cache_payload_bytes() <= MAX_ROSTER_CACHE_PAYLOAD_BYTES);
        }
        assert_eq!(store.roster_cache_entries(), MAX_ROSTER_CACHE_ENTRIES);
        assert_eq!(
            store.roster_cache_payload_bytes(),
            MAX_ROSTER_CACHE_ENTRIES * std::mem::size_of::<Hash>()
        );
        let last_group = Hash::digest((MAX_ROSTER_CACHE_ENTRIES as u64 + 63).to_be_bytes());
        let resolutions = store.roster_resolutions();
        assert_eq!(store.roster(&last_group).unwrap(), [] as [[u8; 32]; 0]);
        assert_eq!(
            store.roster_resolutions(),
            resolutions,
            "a retained negative result must remain a cache hit"
        );
    }

    #[test]
    fn test_a_new_store_is_created_empty_and_reopens() {
        let dir = tempfile::tempdir().unwrap();
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        assert!(store.chain(&author(&key(1))).unwrap().is_none());
        store.check_invariants().unwrap();
        assert!(dir.path().join(FILE_NAME).exists());
        assert!(!dir.path().join(TEMP_NAME).exists(), "no temp file is left");
        drop(store);
        let reopened = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        reopened.check_invariants().unwrap();
    }

    #[test]
    fn test_a_stale_temp_file_is_replaced_not_trusted() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(TEMP_NAME), b"half a store from a crash").unwrap();
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        store.check_invariants().unwrap();
        assert!(!dir.path().join(TEMP_NAME).exists());
    }

    #[test]
    fn test_a_file_that_is_not_a_store_is_refused_and_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let garbage = b"this is not a redb database at all".to_vec();
        fs::write(dir.path().join(FILE_NAME), &garbage).unwrap();
        let err = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap_err();
        assert!(
            matches!(err, StoreError::NotAStore(_)),
            "unexpected error: {err}"
        );
        assert!(err.to_string().contains(FILE_NAME), "{err}");
        assert_eq!(fs::read(dir.path().join(FILE_NAME)).unwrap(), garbage);
    }

    #[test]
    fn test_a_second_opener_is_refused_while_the_first_is_open() {
        let (dir, store) = open_temp();
        let err = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap_err();
        assert!(matches!(err, StoreError::InUse), "unexpected error: {err}");
        drop(store);
        EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
    }

    #[test]
    fn test_a_second_event_at_one_position_is_refused_in_the_same_transaction() {
        let (_dir, store) = open_temp();
        let signer = key(2);
        let first = chain_of(&signer, 1).remove(0);
        let rival = sign(&signer, 0, None, None, ext("other", None)).unwrap();
        let result = store.write(|txn| {
            store_event(txn, &first)?;
            store_event(txn, &rival)
        });
        assert!(matches!(result, Err(StoreError::Occupied { seq: 0 })));
        // The transaction was aborted, so the first event was not stored either.
        assert!(store.event(&author(&signer), 0).unwrap().is_none());
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_a_stored_event_reads_back_by_position_id_and_group() {
        let (_dir, store) = open_temp();
        let signer = key(3);
        let group = Hash::digest(b"group");
        let event = sign(&signer, 0, None, None, ext("message", Some(group))).unwrap();
        store.write(|txn| store_event(txn, &event)).unwrap();
        let who = author(&signer);
        assert_eq!(store.event(&who, 0).unwrap(), Some(event.clone()));
        assert_eq!(store.event_by_id(&event.id).unwrap(), Some(event.clone()));
        assert_eq!(store.group_members(&group).unwrap(), vec![(who, 0)]);
        assert_eq!(
            store.group_members(&Hash::digest(b"other")).unwrap(),
            [] as [([u8; 32], p2panda_core::SeqNum); 0]
        );
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_stored_event_decode_is_memoized_for_unchanged_bytes_15328() {
        // Oracle: byte-identical reads in one store generation reuse the prior
        // full verified decode instead of verifying and canonicalizing again.
        let (_dir, store) = open_temp();
        let signer = key(38);
        let event = chain_of(&signer, 1).remove(0);
        store.write(|txn| store_event(txn, &event)).unwrap();
        let who = author(&signer);

        assert_eq!(store.event(&who, 0).unwrap(), Some(event.clone()));
        {
            let cache = store.stored_event_cache.lock().unwrap();
            assert_eq!(cache.entries.len(), 1);
            assert_eq!(cache.verified_decodes, 1);
            assert_eq!(cache.cache_hits, 0);
        }

        assert_eq!(store.event(&who, 0).unwrap(), Some(event));
        let cache = store.stored_event_cache.lock().unwrap();
        assert_eq!(cache.entries.len(), 1);
        assert_eq!(cache.verified_decodes, 1);
        assert_eq!(cache.cache_hits, 1);
    }

    #[test]
    fn test_stored_event_decode_cache_resets_after_ingest_15328() {
        // Oracle: a committed ingest advances the store generation, so a
        // subsequent read verifies bytes again instead of using stale memo data.
        let (_dir, mut store) = open_temp();
        let signer = key(39);
        let events = chain_of(&signer, 2);
        let who = author(&signer);
        store.ingest(&events[0].bytes, 0).unwrap();
        assert_eq!(store.event(&who, 0).unwrap(), Some(events[0].clone()));
        assert_eq!(store.event(&who, 0).unwrap(), Some(events[0].clone()));
        {
            let cache = store.stored_event_cache.lock().unwrap();
            assert_eq!(cache.verified_decodes, 1);
            assert_eq!(cache.cache_hits, 1);
        }

        store.ingest(&events[1].bytes, 0).unwrap();
        assert_eq!(store.event(&who, 0).unwrap(), Some(events[0].clone()));
        let cache = store.stored_event_cache.lock().unwrap();
        assert_eq!(cache.entries.len(), 1);
        assert_eq!(cache.verified_decodes, 2);
        assert_eq!(cache.cache_hits, 1);
    }

    #[test]
    fn test_applied_event_reads_reuse_verified_stored_decode_15328() {
        // Oracle: repeated reads of the same applied row in one generation
        // reuse the full verified decode.
        let (_dir, mut store) = open_temp();
        let signer = key(41);
        let event = chain_of(&signer, 1).remove(0);
        store.ingest(&event.bytes, 0).unwrap();

        assert_eq!(
            store
                .applied_events(&author(&signer), None, None, 10)
                .unwrap(),
            vec![event.clone()]
        );
        assert_eq!(
            store
                .applied_events(&author(&signer), None, None, 10)
                .unwrap(),
            vec![event]
        );
        let cache = store.stored_event_cache.lock().unwrap();
        assert_eq!(cache.verified_decodes, 1);
        assert_eq!(cache.cache_hits, 1);
    }

    #[test]
    fn test_stored_event_decode_cache_does_not_hide_rewritten_bytes_15328() {
        // Oracle: the digest is recomputed from actual row bytes; tampering
        // changes the key, misses the memo, and still fails full verification.
        let (_dir, store) = open_temp();
        let signer = key(40);
        let event = chain_of(&signer, 1).remove(0);
        store.write(|txn| store_event(txn, &event)).unwrap();
        let who = author(&signer);
        assert_eq!(store.event(&who, 0).unwrap(), Some(event));

        store
            .write(|txn| {
                let mut events = txn.open_table(EVENTS)?;
                events.insert(position_key(&who, 0).as_slice(), b"tampered".as_slice())?;
                Ok(())
            })
            .unwrap();
        assert!(matches!(store.event(&who, 0), Err(StoreError::Corrupt(_))));
        let cache = store.stored_event_cache.lock().unwrap();
        assert_eq!(cache.cache_hits, 0);
        assert_eq!(cache.verified_decodes, 1);
    }

    #[test]
    fn test_a_chain_row_round_trips_with_and_without_a_head() {
        let (_dir, store) = open_temp();
        let who = author(&key(4));
        let empty = Chain {
            next_seq: 0,
            head: None,
            frozen: false,
        };
        store.write(|txn| store_chain(txn, &who, empty)).unwrap();
        assert_eq!(store.chain(&who).unwrap(), Some(empty));
        let head = Chain {
            next_seq: 5,
            head: Some(Hash::digest(b"head")),
            frozen: false,
        };
        store.write(|txn| store_chain(txn, &who, head)).unwrap();
        assert_eq!(store.chain(&who).unwrap(), Some(head));
    }

    #[test]
    fn test_a_fork_proof_holds_both_headers_in_id_order() {
        let (_dir, store) = open_temp();
        let signer = key(5);
        let original = chain_of(&signer, 1).remove(0);
        let rival = sign(&signer, 0, None, None, ext("rival", None)).unwrap();
        let who = author(&signer);
        store
            .write(|txn| {
                store_event(txn, &original)?;
                store_fork(txn, &who, 0, &rival, &original)?;
                store_chain(
                    txn,
                    &who,
                    Chain {
                        next_seq: 0,
                        head: None,
                        frozen: true,
                    },
                )
            })
            .unwrap();
        let proof = store.fork_proof(&who).unwrap().expect("a proof is stored");
        assert_eq!(proof.seq, 0);
        assert!(proof.first.id.as_bytes() < proof.second.id.as_bytes());
        let mut ids = [original.id, rival.id];
        ids.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
        assert_eq!([proof.first.id, proof.second.id], ids);
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_invariants_refuse_a_head_with_no_stored_event() {
        let (_dir, store) = open_temp();
        let who = author(&key(6));
        let claims_two = Chain {
            next_seq: 2,
            head: Some(Hash::digest(b"second")),
            frozen: false,
        };
        store
            .write(|txn| store_chain(txn, &who, claims_two))
            .unwrap();
        assert!(matches!(
            store.check_invariants(),
            Err(StoreError::Corrupt(_))
        ));
    }

    #[test]
    fn test_invariants_refuse_a_frozen_chain_without_a_proof() {
        let (_dir, store) = open_temp();
        let who = author(&key(7));
        let frozen = Chain {
            next_seq: 0,
            head: None,
            frozen: true,
        };
        store.write(|txn| store_chain(txn, &who, frozen)).unwrap();
        assert!(matches!(
            store.check_invariants(),
            Err(StoreError::Corrupt(_))
        ));
    }

    #[test]
    fn test_applied_events_is_the_applied_prefix_in_range() {
        let (_dir, mut store) = open_temp();
        let signer = key(16);
        let who = author(&signer);
        let events = chain_of(&signer, 4);
        for event in &events {
            assert!(matches!(
                store.ingest(&event.bytes, 0).unwrap(),
                Ingest::Accepted { .. }
            ));
        }
        let seqs = |found: Vec<Event>| -> Vec<SeqNum> {
            found.iter().map(|event| event.header.seq_num).collect()
        };
        assert_eq!(
            seqs(store.applied_events(&who, None, None, 10).unwrap()),
            vec![0, 1, 2, 3]
        );
        assert_eq!(
            seqs(store.applied_events(&who, Some(0), Some(2), 10).unwrap()),
            vec![1, 2]
        );
        assert_eq!(
            seqs(store.applied_events(&who, None, None, 2).unwrap()),
            vec![0, 1]
        );
        assert_eq!(
            store.applied_events(&who, Some(3), None, 10).unwrap(),
            [] as [Event; 0]
        );
        assert_eq!(
            store
                .applied_events(&author(&key(17)), None, None, 10)
                .unwrap(),
            [] as [Event; 0]
        );
        // A fork at seq 2 leaves seq 0 and 1 applied. Seq 3 stays stored, but it is not returned.
        let rival = sign(&signer, 2, Some(events[1].id), None, ext("rival", None)).unwrap();
        assert!(matches!(
            store.ingest(&rival.bytes, 0).unwrap(),
            Ingest::Fork { seq: 2, .. }
        ));
        assert_eq!(
            seqs(store.applied_events(&who, None, None, 10).unwrap()),
            vec![0, 1]
        );
        assert!(store.event(&who, 3).unwrap().is_some());
    }

    #[test]
    fn test_a_store_of_the_previous_format_is_refused_and_keeps_its_data() {
        let dir = tempfile::tempdir().unwrap();
        // The tables of format v2, which had no waiting rows.
        let db = Database::builder()
            .create(dir.path().join(FILE_NAME))
            .unwrap();
        let txn = db.begin_write().unwrap();
        txn.open_table(EVENTS).unwrap();
        txn.open_table(HASHES).unwrap();
        txn.open_table(CHAINS).unwrap();
        txn.open_table(FORKS).unwrap();
        txn.open_multimap_table(GROUPS).unwrap();
        // The v2 format indexed each event's dependents in its own multimap table.
        let dependents: MultimapTableDefinition<'static, &'static [u8], &'static [u8]> =
            MultimapTableDefinition::new("dependents");
        txn.open_multimap_table(dependents).unwrap();
        {
            let mut meta = txn.open_table(META).unwrap();
            meta.insert(FORMAT_KEY, b"id.events.store.v2".as_slice())
                .unwrap();
        }
        txn.commit().unwrap();
        drop(db);
        let err = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap_err();
        assert!(
            matches!(err, StoreError::NotAStore(_)),
            "unexpected error: {err}"
        );
        // redb's own open may bump its header counter, so the bytes can change. The data must not:
        // the format row still names the old format.
        let db = Database::builder()
            .open(dir.path().join(FILE_NAME))
            .unwrap();
        let txn = db.begin_read().unwrap();
        let meta = txn.open_table(META).unwrap();
        let found = meta.get(FORMAT_KEY).unwrap().unwrap();
        assert_eq!(found.value(), b"id.events.store.v2".as_slice());
    }

    #[test]
    fn test_a_v8_store_is_upgraded_in_place_and_keeps_its_data() {
        let dir = tempfile::tempdir().unwrap();
        // A v9 store, turned back into v8: no bodies table, the v8 format row.
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        drop(store);
        let db = Database::builder()
            .open(dir.path().join(FILE_NAME))
            .unwrap();
        let txn = db.begin_write().unwrap();
        assert!(txn.delete_table(BODIES).unwrap());
        {
            let mut meta = txn.open_table(META).unwrap();
            meta.insert(FORMAT_KEY, FORMAT_V8).unwrap();
            meta.insert(b"marker".as_slice(), b"kept".as_slice())
                .unwrap();
        }
        txn.commit().unwrap();
        drop(db);

        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        store.check_invariants().unwrap();
        drop(store);

        let db = Database::builder()
            .open(dir.path().join(FILE_NAME))
            .unwrap();
        let txn = db.begin_read().unwrap();
        txn.open_table(BODIES).unwrap();
        let meta = txn.open_table(META).unwrap();
        assert_eq!(meta.get(FORMAT_KEY).unwrap().unwrap().value(), FORMAT);
        assert_eq!(
            meta.get(b"marker".as_slice()).unwrap().unwrap().value(),
            b"kept".as_slice()
        );
    }

    #[test]
    fn test_a_v8_label_without_the_v8_tables_is_refused_and_left_at_v8() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::builder()
            .create(dir.path().join(FILE_NAME))
            .unwrap();
        let txn = db.begin_write().unwrap();
        txn.open_table(EVENTS).unwrap();
        {
            let mut meta = txn.open_table(META).unwrap();
            meta.insert(FORMAT_KEY, FORMAT_V8).unwrap();
        }
        txn.commit().unwrap();
        drop(db);
        let err = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap_err();
        assert!(
            matches!(err, StoreError::NotAStore(_)),
            "unexpected error: {err}"
        );
        let db = Database::builder()
            .open(dir.path().join(FILE_NAME))
            .unwrap();
        let txn = db.begin_read().unwrap();
        assert!(txn.open_table(BODIES).is_err(), "no bodies table was added");
        let meta = txn.open_table(META).unwrap();
        assert_eq!(meta.get(FORMAT_KEY).unwrap().unwrap().value(), FORMAT_V8);
    }

    fn block(kind: BlockKind, value: &[u8], expires_at_ms: Option<u64>) -> Block {
        Block {
            kind,
            value: value.to_vec(),
            added_at_ms: 1_000,
            reason: "test block".to_owned(),
            expires_at_ms,
        }
    }

    #[test]
    fn test_blocks_persist_across_restart() {
        let dir = tempfile::tempdir().unwrap();
        let peer = block(BlockKind::PeerKey, &[7u8; 32], None);
        {
            let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
            store.add_block(&peer).unwrap();
            store
                .add_block(&block(BlockKind::Ip, b"192.0.2.1", None))
                .unwrap();
        }
        let reopened = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let listed = reopened.blocks().unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0], peer, "peer-key rows sort before IP rows");
        assert!(
            reopened
                .is_blocked(BlockKind::PeerKey, &[7u8; 32], 2_000)
                .unwrap()
        );
        assert!(
            !reopened
                .is_blocked(BlockKind::PeerKey, &[8u8; 32], 2_000)
                .unwrap()
        );
    }

    #[test]
    fn test_an_expired_block_is_listed_but_not_enforced() {
        let (_dir, store) = open_temp();
        let expiring = block(BlockKind::TopicTag, b"spam", Some(1_500));
        store.add_block(&expiring).unwrap();
        assert_eq!(
            store
                .active_block(BlockKind::TopicTag, b"spam", 1_499)
                .unwrap(),
            Some(expiring.clone())
        );
        assert_eq!(
            store
                .active_block(BlockKind::TopicTag, b"spam", 1_500)
                .unwrap(),
            None,
            "expiry is exclusive: at the expiry instant the block no longer applies"
        );
        assert!(
            !store
                .is_blocked(BlockKind::TopicTag, b"spam", 9_999)
                .unwrap()
        );
        assert_eq!(
            store.blocks().unwrap(),
            vec![expiring],
            "the expired row stays on the list as the operator's record"
        );
    }

    #[test]
    fn test_block_list_answers_peer_topic_and_ip_from_the_store() {
        let (_dir, store) = open_temp();
        store
            .add_block(&block(BlockKind::PeerKey, &[7u8; 32], None))
            .unwrap();
        store
            .add_block(&block(BlockKind::TopicTag, b"spam", None))
            .unwrap();
        store
            .add_block(&block(BlockKind::Ip, b"192.0.2.1", None))
            .unwrap();
        // The trait is what the enforcement seams hold: it answers from the
        // store's live rows, with no clock handed in.
        let list: &dyn BlockList = &store;
        assert!(list.peer_blocked(&[7u8; 32]));
        assert!(!list.peer_blocked(&[8u8; 32]));
        assert!(list.topic_tag_blocked(b"spam"));
        assert!(!list.topic_tag_blocked(b"ham"));
        let blocked_ip: std::net::IpAddr = "192.0.2.1".parse().unwrap();
        let other_ip: std::net::IpAddr = "192.0.2.2".parse().unwrap();
        assert!(list.ip_blocked(&blocked_ip));
        assert!(!list.ip_blocked(&other_ip));
        // An expired block is listed but never enforced, through the trait
        // exactly as through the store (its expiry, 1_500, is long past).
        store
            .add_block(&block(BlockKind::PeerKey, &[9u8; 32], Some(1_500)))
            .unwrap();
        assert!(!list.peer_blocked(&[9u8; 32]));
        assert_eq!(store.blocks().unwrap().len(), 4);
    }

    /// #8750 error oracle: a block row that cannot decode is a failed
    /// lookup, and the trait must say so — `Indeterminate(Corrupt)` —
    /// instead of erasing it to the same `false` an ordinary unblocked
    /// answer returns. The bool seam keeps its fail-open meaning.
    #[test]
    fn test_block_list_lookup_reports_a_corrupt_row_as_indeterminate() {
        let (_dir, store) = open_temp();
        store
            .add_block(&block(BlockKind::PeerKey, &[7u8; 32], None))
            .unwrap();
        // A row whose value cannot decode, written raw under a second
        // peer's key, exactly as a damaged store file would hold it.
        {
            let mut key = vec![BlockKind::PeerKey.tag()];
            key.extend_from_slice(&[9u8; 32]);
            let txn = store.db.begin_write().unwrap();
            {
                let mut blocks = txn.open_table(BLOCKS).unwrap();
                blocks.insert(key.as_slice(), b"x".as_slice()).unwrap();
            }
            txn.commit().unwrap();
        }
        let list: &dyn BlockList = &store;
        assert_eq!(
            list.lookup(BlockKind::PeerKey, &[7u8; 32]),
            BlockLookup::Blocked
        );
        assert_eq!(
            list.lookup(BlockKind::PeerKey, &[8u8; 32]),
            BlockLookup::Unblocked
        );
        assert_eq!(
            list.lookup(BlockKind::PeerKey, &[9u8; 32]),
            BlockLookup::Indeterminate(BlockLookupFailure::Corrupt),
            "a failed lookup must not read as an ordinary unblocked result"
        );
        assert_eq!(
            list.peer_lookup(&[9u8; 32]),
            BlockLookup::Indeterminate(BlockLookupFailure::Corrupt)
        );
        // The bool seam keeps its documented fail-open meaning.
        assert!(!list.peer_blocked(&[9u8; 32]));
    }

    /// The #2245 invariant: a block changes serving and subscribing only.
    /// Signed events from a blocked author are ingested and applied by the
    /// ordinary rules — if ingest ever consulted the block list, the graph
    /// would diverge between nodes that block and nodes that do not.
    #[test]
    fn test_a_blocked_authors_signed_events_are_still_ingested() {
        let (_dir, mut store) = open_temp();
        let signer = key(41);
        let who = author(&signer);
        store
            .add_block(&block(BlockKind::PeerKey, &who, None))
            .unwrap();
        assert!(store.is_blocked(BlockKind::PeerKey, &who, 2_000).unwrap());
        let events = chain_of(&signer, 2);
        for event in &events {
            assert!(
                matches!(
                    store.ingest(&event.bytes, 0).unwrap(),
                    Ingest::Accepted { .. }
                ),
                "a blocked author's signed event was not accepted"
            );
        }
        assert_eq!(
            store.chain(&who).unwrap().map(|chain| chain.next_seq),
            Some(2),
            "both events applied, block notwithstanding"
        );
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_remove_block() {
        let (_dir, store) = open_temp();
        store
            .add_block(&block(BlockKind::Ip, b"198.51.100.7", None))
            .unwrap();
        assert!(store.remove_block(BlockKind::Ip, b"198.51.100.7").unwrap());
        assert!(
            !store.remove_block(BlockKind::Ip, b"198.51.100.7").unwrap(),
            "removing an absent block is false, not an error"
        );
        assert_eq!(store.blocks().unwrap(), [] as [Block; 0]);
    }
}

// Step 2a of the crate split (#4405): the store traits in id-store are
// generic over this backend surface (seam 3 — the traits crate holds
// traits only and cannot name the concrete store above it). Each method
// delegates to the inherent method of the same name above.
impl<B: EventStoreStorage> id_store::store_traits::EventStoreBackend for EventStore<B> {
    fn ingest_with_body(
        &mut self,
        bytes: &[u8],
        body: Option<&[u8]>,
        now_ms: u64,
    ) -> Result<Ingest, StoreError> {
        self.ingest_with_body(bytes, body, now_ms)
    }

    fn ingest_batch(&mut self, batch: &[Vec<u8>], now_ms: u64) -> Result<Vec<Ingest>, StoreError> {
        self.ingest_batch(batch, now_ms)
    }

    fn ingest_events(
        &mut self,
        events: Vec<Event>,
        now_ms: u64,
    ) -> Result<Vec<Ingest>, StoreError> {
        self.ingest_events(events, now_ms)
    }

    fn ingest_events_with_bodies(
        &mut self,
        events: Vec<(Event, Option<Vec<u8>>)>,
        now_ms: u64,
    ) -> Result<Vec<Ingest>, StoreError> {
        self.ingest_events_with_bodies(events, now_ms)
    }

    fn stored_body(&self, id: &Hash) -> Result<Option<Vec<u8>>, StoreError> {
        self.stored_body(id)
    }

    fn sync_entries(&self) -> Result<Vec<(id_store::range::Key, id_store::range::Id)>, StoreError> {
        self.sync_entries()
    }

    fn sync_bytes(&self, id: &id_store::range::Id) -> Result<Option<Vec<u8>>, StoreError> {
        self.sync_bytes(id)
    }

    fn check_invariants(&self) -> Result<(), StoreError> {
        self.check_invariants_backend()
    }

    fn event(&self, author: &AuthorKey, seq: SeqNum) -> Result<Option<Event>, StoreError> {
        self.event(author, seq)
    }

    fn applied_events(
        &self,
        author: &AuthorKey,
        after: Option<SeqNum>,
        until: Option<SeqNum>,
        limit: usize,
    ) -> Result<Vec<Event>, StoreError> {
        self.applied_events(author, after, until, limit)
    }

    fn group_members(&self, group: &Hash) -> Result<Vec<(AuthorKey, SeqNum)>, StoreError> {
        self.group_members(group)
    }

    fn chain(&self, author: &AuthorKey) -> Result<Option<Chain>, StoreError> {
        self.chain(author)
    }

    fn is_blocked_at(
        &self,
        kind: BlockKind,
        value: &[u8],
        now_ms: u64,
    ) -> Result<bool, StoreError> {
        EventStore::is_blocked(self, kind, value, now_ms)
    }

    fn tag_claims(&self) -> Result<Vec<id_store::tag_claims::Claim>, StoreError> {
        self.db.with_read(|rows| claims::tag_claims_rows(rows))
    }

    fn event_by_id(&self, id: &Hash) -> Result<Option<Event>, StoreError> {
        self.event_by_id(id)
    }
}
