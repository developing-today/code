//! Durable ACID persistence for the Default `id` Layout View state.
//!
//! Stores all mutable state for `id-web`'s `DefaultHomeState` in an embedded
//! `redb` database (`.default-home.redb`, sibling to `.identity.redb`) with:
//!
//! - **BLAKE3 content-addressed blobs (`dh_blobs_v1`)**: every payload stored
//!   under its 32-byte BLAKE3 digest and re-verified on read.
//! - **BLAKE3 hash-chained append-only journal (`dh_journal_v1`)**: contiguous
//!   1-based sequence linking `prev_hash`, `payload_hash`, and operation tag,
//!   verified on load and via [`DefaultHomeStore::verify_journal`].
//! - **Materialized domain tables**: QOTD quotes, global stream entries,
//!   host sessions, `#176` scoped hashes, Gemini TLS TOFU pins, revoked
//!   capabilities, monotonic ID counters, and the persisted Ed25519 carrier
//!   signing key.
//! - **Optional untagged `iroh_blobs` mirroring**: mirrors content-addressed
//!   bytes into an attached [`iroh_blobs::api::Store`] through [`ContentStore`]
//!   using a private untagged [`BlobBackend`] (`add_bytes(...).temp_tag()`),
//!   guaranteeing zero writes to `store.tags()` or `TagStore::node`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::OpenOptions;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use ed25519_dalek::SigningKey;
use id_core::id_shape::ContentId;
use id_core::layout::SessionDescriptor;
use iroh_blobs::Hash;
use iroh_blobs::api::Store;
use iroh_blobs::api::blobs::Blobs;
use redb::{
    Database, ReadOnlyTable, ReadTransaction, ReadableDatabase as _, ReadableTable as _,
    ReadableTableMetadata as _, Table, TableDefinition, WriteTransaction,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::content_id::{IROH_PROFILE, raw_content_id};
use crate::content_store::{
    BlobBackend, ContentStore, ContentStoreConfig, ContentStoreError, Ingested,
};

/// Default filename for the persistent `DefaultHomeState` database, stored as
/// a sibling of `.identity.redb`.
pub const DEFAULT_HOME_STORE_FILE_NAME: &str = ".default-home.redb";

/// On-disk schema version enforced by [`DefaultHomeStore::open`].
pub const DEFAULT_HOME_SCHEMA_VERSION: u64 = 1;

const JOURNAL_HASH_DOMAIN: &[u8] = b"id-default-home-journal-v1";

const DH_META: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("dh_meta_v1");
const DH_BLOBS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("dh_blobs_v1");
const DH_JOURNAL: TableDefinition<'static, u64, &'static [u8]> =
    TableDefinition::new("dh_journal_v1");
const DH_QOTD: TableDefinition<'static, u64, &'static [u8]> = TableDefinition::new("dh_qotd_v1");
const DH_STREAM: TableDefinition<'static, u64, &'static [u8]> =
    TableDefinition::new("dh_stream_v1");
const DH_SESSIONS: TableDefinition<'static, u64, &'static [u8]> =
    TableDefinition::new("dh_sessions_v1");
const DH_SCOPED_HASHES: TableDefinition<'static, (&'static str, &'static str), &'static [u8]> =
    TableDefinition::new("dh_scoped_hashes_v1");
const DH_TOFU_PINS: TableDefinition<'static, &'static str, &'static str> =
    TableDefinition::new("dh_tofu_pins_v1");
const DH_REVOKED_CAPS: TableDefinition<'static, &'static str, ()> =
    TableDefinition::new("dh_revoked_caps_v1");
const DH_RECO_EDGES: TableDefinition<'static, u64, &'static [u8]> =
    TableDefinition::new("dh_reco_edges_v1");
const DH_ROUTE_STATE: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("dh_route_state_v1");

const META_SCHEMA_VERSION: &str = "schema_version";
const META_INITIALIZED: &str = "initialized";
const META_NEXT_STREAM_ID: &str = "next_stream_id";
const META_NEXT_SESSION_NUM: &str = "next_session_num";
const META_CARRIER_SIGNING_KEY: &str = "carrier_signing_key";
const META_JOURNAL_SEQ: &str = "journal_seq";
const META_JOURNAL_HEAD_HASH: &str = "journal_head_hash";
const META_QOTD_SEQ: &str = "qotd_seq";
const META_STREAM_SEQ: &str = "stream_seq";
const META_SESSION_SEQ: &str = "session_seq";
const META_RECO_SEQ: &str = "reco_seq";

/// Quote of the Day corpus entry.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct QotdQuote {
    /// Stable quote identifier.
    pub id: String,
    /// Quote author attribution.
    pub author: String,
    /// Full quote body text.
    pub text: String,
}

/// One entry in the Global All-`id` Interactive Stream.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StreamEntry {
    /// Stable entry identifier (e.g., `st-1`).
    pub id: String,
    /// Entry kind (`chat`, `phpbb`, `tweet`, or `app_result`).
    pub kind: String,
    /// Author handle.
    pub author: String,
    /// Plain-text body (always HTML-escaped on render).
    pub body: String,
    /// Optional parent entry ID when replying.
    #[serde(rename = "replyTo", skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<String>,
    /// Optional source app ID for `app_result` entries.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
    /// Optional result kind (`match`, `score`, `completion`, `artifact`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result_kind: Option<String>,
    /// Optional outcome label (e.g., `1-0`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,
    /// Optional structured `app_result` metadata.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_result: Option<Value>,
}

/// Per-scope content-addressed alias record (`#176` isolation).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScopedHashRecord {
    /// Owning isolation scope identifier.
    pub scope_id: String,
    /// Alias filename inside `scope_id`.
    pub alias: String,
    /// Stored UTF-8 payload content.
    pub content: String,
}

/// Persisted recommendation edge stored in `dh_reco_edges_v1`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RecommendationEdge {
    /// Monotonic 1-based version assigned atomically by [`DefaultHomeStore`].
    pub version: u64,
    /// Optional subject object ID anchoring this recommendation (`None` = workspace-wide).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject_id: Option<String>,
    /// Recommended target object identifier.
    pub object_id: String,
    /// Human-readable title displayed in recommendation envelopes and sidebars.
    pub title: String,
    /// Explanation describing why this candidate was recommended.
    pub reason: String,
    /// Identifier of the recommendation rule that produced this edge.
    pub rule_id: String,
    /// Candidate signal family (`cooccur`, `similar-user`, `content`, `graph-neighbor`, etc.).
    pub signal: String,
    /// Optional author handle allowed to read private edges they created.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// Explicit allowlist of reader handles (overrides `is_public` when present).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub readable_by: Option<Vec<String>>,
    /// Whether the target is publicly readable when `readable_by` is absent.
    pub is_public: bool,
    /// RFC 3339 capture timestamp.
    pub captured_at: String,
    /// Provenance reference identifying inputs used to compute this edge.
    pub inputs_ref: String,
    /// Edge age in hours enforced against the 48-hour recommendation TTL.
    pub age_hours: u32,
    /// Optional absolute expiration timestamp in Unix epoch milliseconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at_ms: Option<u64>,
    /// k-anonymity cohort size for `similar-user` edges.
    pub cohort_k: usize,
    /// Whether the target belongs to the top-1% popularity tier.
    pub top1_pct: bool,
    /// Deterministic ranking score scaled to `[0..=1000]`.
    pub score_millis: u32,
}

/// Complete hydrated snapshot of durable Default `id` Layout View state.
#[derive(Clone, PartialEq, Eq)]
pub struct DefaultHomeSnapshot {
    /// Ordered Quote of the Day corpus.
    pub qotd_quotes: Vec<QotdQuote>,
    /// Ordered global stream entries.
    pub stream_entries: Vec<StreamEntry>,
    /// Next monotonic numeric suffix for `st-{N}` stream IDs.
    pub next_stream_id: u64,
    /// Ordered host session descriptors.
    pub sessions: Vec<SessionDescriptor>,
    /// Next monotonic numeric suffix for `sess-live-{N}` session IDs.
    pub next_session_num: u64,
    /// Per-scope `#176` content-addressed records (`scope_id -> hash_hex -> record`).
    pub scoped_hashes: BTreeMap<String, BTreeMap<String, ScopedHashRecord>>,
    /// Raw 32-byte Ed25519 secret key seed for carrier transport signing.
    pub carrier_signing_key_bytes: [u8; 32],
    /// Gemini TLS TOFU pins (`"host:port" -> fingerprint`).
    pub tofu_pins: BTreeMap<String, String>,
    /// Revoked capability references checked on carrier dispatch receipt.
    pub revoked_caps: BTreeSet<String>,
    /// Ordered dynamically ingested recommendation edges.
    pub recommendation_edges: Vec<RecommendationEdge>,
    /// Persisted serialized route-state snapshots keyed by namespace (`dh_route_state_v1`).
    pub route_states: BTreeMap<String, Vec<u8>>,
    /// Current 1-based journal sequence number (`0` before seeding).
    pub journal_seq: u64,
    /// BLAKE3 head hash of the journal chain (`[0; 32]` before seeding).
    pub journal_head_hash: [u8; 32],
}

impl DefaultHomeSnapshot {
    /// Reconstruct the Ed25519 [`SigningKey`] from [`Self::carrier_signing_key_bytes`].
    pub fn carrier_signing_key(&self) -> SigningKey {
        SigningKey::from_bytes(&self.carrier_signing_key_bytes)
    }
}

impl fmt::Debug for DefaultHomeSnapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DefaultHomeSnapshot")
            .field("qotd_quotes", &self.qotd_quotes.len())
            .field("stream_entries", &self.stream_entries.len())
            .field("next_stream_id", &self.next_stream_id)
            .field("sessions", &self.sessions.len())
            .field("next_session_num", &self.next_session_num)
            .field("scoped_hashes", &self.scoped_hashes.len())
            .field("carrier_signing_key_bytes", &"<redacted>")
            .field("tofu_pins", &self.tofu_pins.len())
            .field("revoked_caps", &self.revoked_caps.len())
            .field("recommendation_edges", &self.recommendation_edges.len())
            .field("route_states", &self.route_states.len())
            .field("journal_seq", &self.journal_seq)
            .field("journal_head_hash", &hex::encode(self.journal_head_hash))
            .finish()
    }
}

/// Operation tag recorded in [`JournalRecord`].
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum JournalOp {
    /// Initial deterministic seed committed on first open.
    SeedInitial,
    /// Quote of the Day submission.
    AddQotd,
    /// Global interactive stream append.
    AppendStream,
    /// Session creation or in-place upsert.
    UpsertSession,
    /// Per-scope `#176` hash alias write.
    PutScopedHash,
    /// Gemini TLS TOFU fingerprint pin.
    PinTofu,
    /// Capability revocation.
    RevokeCap,
    /// Dynamic recommendation edge ingestion.
    PutRecoEdge,
    /// Modular route-state namespace upsert (`dh_route_state_v1`).
    SaveRouteState,
    /// Modular route-state namespace removal (`dh_route_state_v1`).
    DeleteRouteState,
}

impl JournalOp {
    /// Stable wire tag mixed into the BLAKE3 journal chain digest.
    pub const fn tag(self) -> &'static str {
        match self {
            Self::SeedInitial => "seed_initial",
            Self::AddQotd => "add_qotd",
            Self::AppendStream => "append_stream",
            Self::UpsertSession => "upsert_session",
            Self::PutScopedHash => "put_scoped_hash",
            Self::PinTofu => "pin_tofu",
            Self::RevokeCap => "revoke_cap",
            Self::PutRecoEdge => "put_reco_edge",
            Self::SaveRouteState => "save_route_state",
            Self::DeleteRouteState => "delete_route_state",
        }
    }
}

/// One hash-chained entry in `dh_journal_v1`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct JournalRecord {
    /// Contiguous 1-based sequence number.
    pub seq: u64,
    /// Previous entry's [`Self::record_hash`] (`[0; 32]` for `seq == 1`).
    pub prev_hash: [u8; 32],
    /// BLAKE3 digest chaining `seq`, `prev_hash`, `payload_hash`, and `op`.
    pub record_hash: [u8; 32],
    /// 32-byte BLAKE3 digest referencing the serialized payload in `dh_blobs_v1`.
    pub payload_hash: [u8; 32],
    /// Operation kind performed by this transaction.
    pub op: JournalOp,
}

/// Errors returned by [`DefaultHomeStore`].
#[derive(Debug, thiserror::Error)]
pub enum DefaultHomeStoreError {
    /// Filesystem I/O failure during creation, rename, or directory sync.
    #[error("default-home store I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// Embedded `redb` database error.
    #[error("default-home store database error: {0}")]
    Redb(#[source] Box<redb::Error>),
    /// JSON encoding or decoding failure.
    #[error("default-home store serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
    /// On-disk schema version is not supported by this binary.
    #[error("unsupported default-home schema version {0} (expected {DEFAULT_HOME_SCHEMA_VERSION})")]
    UnsupportedSchema(u64),
    /// A blob stored in `dh_blobs_v1` failed BLAKE3 integrity verification.
    #[error("corrupt blob in dh_blobs_v1: expected {expected}, actual {actual}")]
    CorruptBlob {
        /// Expected 64-char lowercase hex BLAKE3 digest.
        expected: String,
        /// Recomputed 64-char lowercase hex BLAKE3 digest.
        actual: String,
    },
    /// An entry in `dh_journal_v1` failed sequence, chain-hash, or payload checks.
    #[error("corrupt journal entry at seq {seq}: {reason}")]
    CorruptJournal {
        /// 1-based sequence number where corruption was detected.
        seq: u64,
        /// Human-readable explanation of the invariant violation.
        reason: String,
    },
    /// Missing or malformed metadata or index record.
    #[error("corrupt default-home metadata: {0}")]
    CorruptMeta(&'static str),
    /// Mirroring to or reading from the optional `iroh_blobs` store failed.
    #[error("iroh-blobs content mirror error: {0}")]
    BlobMirror(#[source] Box<ContentStoreError>),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ScopedHashIndexEntry {
    scope_id: String,
    alias: String,
    content_hash: [u8; 32],
}

/// Private [`BlobBackend`] wrapper over [`iroh_blobs::api::blobs::Blobs`] that
/// commits blobs via [`add_bytes(...).temp_tag()`](iroh_blobs::api::blobs::AddProgress::temp_tag)
/// so zero persistent `auto-*` tags are ever written into `store.tags()`.
struct UntaggedIrohBlobs(Blobs);

impl BlobBackend for UntaggedIrohBlobs {
    async fn has(&self, hash: Hash) -> Result<bool, anyhow::Error> {
        Ok(self.0.has(hash).await?)
    }

    async fn read(&self, hash: Hash) -> Result<Option<Vec<u8>>, anyhow::Error> {
        if !self.0.has(hash).await? {
            return Ok(None);
        }
        Ok(Some(self.0.get_bytes(hash).await?.to_vec()))
    }

    async fn commit(&self, bytes: Vec<u8>) -> Result<Hash, anyhow::Error> {
        let temp_tag = self.0.add_bytes(bytes).temp_tag().await?;
        Ok(temp_tag.hash())
    }
}

/// ACID `redb`-backed persistent store for `DefaultHomeState` with optional
/// untagged `iroh_blobs` content-addressed mirroring.
pub struct DefaultHomeStore {
    db: Database,
    blob_store: Option<Store>,
}

impl fmt::Debug for DefaultHomeStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DefaultHomeStore")
            .field("db", &"<redb::Database>")
            .field("blob_store", &self.blob_store.is_some())
            .finish()
    }
}

impl DefaultHomeStore {
    /// Open an existing `.default-home.redb` file with full integrity checks,
    /// or crash-safely create and initialize a new one via an owner-only
    /// (`0o600` on Unix) sibling temp file, non-destructive publication
    /// (`hard_link` on Unix so concurrent first-openers never overwrite a
    /// winner's inode), and parent-directory `fsync`.
    ///
    /// Existing files are validated read-only against
    /// [`DEFAULT_HOME_SCHEMA_VERSION`] and are never silently wiped on error.
    pub fn open(
        path: impl AsRef<Path>,
        blob_store: Option<Store>,
    ) -> Result<Self, DefaultHomeStoreError> {
        let path = path.as_ref();
        if path.exists() {
            return open_existing(path, blob_store);
        }

        let parent = parent_dir(path);
        std::fs::create_dir_all(parent)?;
        let (temp, file) = loop {
            let candidate = creating_path(path);
            let mut open_opts = OpenOptions::new();
            open_opts.read(true).write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt as _;
                open_opts.mode(0o600);
            }
            match open_opts.open(&candidate) {
                Ok(file) => break (candidate, file),
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(err) => return Err(err.into()),
            }
        };

        let db =
            match Database::builder().create_with_backend(redb::backends::FileBackend::new(file)) {
                Ok(db) => db,
                Err(err) => {
                    let _ = std::fs::remove_file(&temp);
                    return Err(redb_err(err));
                }
            };

        if let Err(err) = init_new_schema(&db) {
            drop(db);
            let _ = std::fs::remove_file(&temp);
            return Err(err);
        }

        #[cfg(unix)]
        {
            match std::fs::hard_link(&temp, path) {
                Ok(()) => {
                    let _ = std::fs::remove_file(&temp);
                    sync_dir(parent)?;
                    Ok(Self { db, blob_store })
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                    drop(db);
                    let _ = std::fs::remove_file(&temp);
                    open_existing(path, blob_store)
                }
                Err(err) if err.kind() == std::io::ErrorKind::Unsupported => {
                    if path.exists() {
                        drop(db);
                        let _ = std::fs::remove_file(&temp);
                        return open_existing(path, blob_store);
                    }
                    if let Err(rename_err) = std::fs::rename(&temp, path) {
                        drop(db);
                        let _ = std::fs::remove_file(&temp);
                        return Err(rename_err.into());
                    }
                    sync_dir(parent)?;
                    Ok(Self { db, blob_store })
                }
                Err(err) => {
                    drop(db);
                    let _ = std::fs::remove_file(&temp);
                    Err(err.into())
                }
            }
        }
        #[cfg(not(unix))]
        {
            if let Err(err) = std::fs::rename(&temp, path) {
                drop(db);
                let _ = std::fs::remove_file(&temp);
                return Err(err.into());
            }
            sync_dir(parent)?;
            Ok(Self { db, blob_store })
        }
    }

    /// Construct an ephemeral in-memory [`DefaultHomeStore`] backed by
    /// [`redb::backends::InMemoryBackend`], creating zero files on disk.
    pub fn in_memory(blob_store: Option<Store>) -> Result<Self, DefaultHomeStoreError> {
        let db = Database::builder()
            .create_with_backend(redb::backends::InMemoryBackend::new())
            .map_err(redb_err)?;
        init_new_schema(&db)?;
        Ok(Self { db, blob_store })
    }

    /// Load the persisted [`DefaultHomeSnapshot`] if already initialized, or
    /// atomically commit `seed` and journal entry `#1` (`SeedInitial`) on first
    /// boot.
    ///
    /// On an existing database, re-verifies every blob in `dh_blobs_v1`, every
    /// `dh_scoped_hashes_v1` reference, the complete BLAKE3 hash chain in
    /// `dh_journal_v1`, and strict monotonic consistency of all sequence and ID
    /// counters. Fails closed if `initialized` is missing on a non-empty store
    /// or holds invalid marker bytes.
    pub fn load_or_seed(
        &self,
        seed: DefaultHomeSnapshot,
    ) -> Result<DefaultHomeSnapshot, DefaultHomeStoreError> {
        {
            let rtxn = self.db.begin_read().map_err(redb_err)?;
            let meta = rtxn.open_table(DH_META).map_err(redb_err)?;
            if read_initialized_marker(&meta)? {
                drop(meta);
                return load_snapshot_in_txn(&rtxn);
            }
        }

        let wtxn = self.db.begin_write().map_err(redb_err)?;
        {
            let meta = wtxn.open_table(DH_META).map_err(redb_err)?;
            if read_initialized_marker_mut(&meta)? {
                drop(meta);
                drop(wtxn);
                let rtxn = self.db.begin_read().map_err(redb_err)?;
                return load_snapshot_in_txn(&rtxn);
            }
        }

        let hydrated = seed_in_txn(&wtxn, seed)?;
        wtxn.commit().map_err(redb_err)?;
        Ok(hydrated)
    }

    /// Append a Quote of the Day entry atomically, allocating its monotonic
    /// `q-{N}` ID inside the `redb` write transaction.
    pub fn add_qotd(
        &self,
        author: String,
        text: String,
    ) -> Result<QotdQuote, DefaultHomeStoreError> {
        let wtxn = self.db.begin_write().map_err(redb_err)?;
        let quote = {
            let mut meta = wtxn.open_table(DH_META).map_err(redb_err)?;
            require_initialized_mut(&meta)?;
            let mut blobs = wtxn.open_table(DH_BLOBS).map_err(redb_err)?;
            let mut journal = wtxn.open_table(DH_JOURNAL).map_err(redb_err)?;
            let mut qotd = wtxn.open_table(DH_QOTD).map_err(redb_err)?;

            let meta_qotd_seq = read_meta_u64_mut(&meta, META_QOTD_SEQ)?
                .ok_or(DefaultHomeStoreError::CorruptMeta("missing qotd_seq"))?;
            let mut max_qotd_key = 0u64;
            let mut max_qotd_id_num = 0u64;
            {
                let iter = qotd.iter().map_err(redb_err)?;
                for row in iter {
                    let (key, val) = row.map_err(redb_err)?;
                    max_qotd_key = max_qotd_key.max(key.value());
                    let stored: QotdQuote = serde_json::from_slice(val.value())?;
                    if let Some(num) = parse_prefixed_u64(&stored.id, "q-") {
                        max_qotd_id_num = max_qotd_id_num.max(num);
                    }
                }
            }
            if meta_qotd_seq < max_qotd_key || meta_qotd_seq < max_qotd_id_num {
                return Err(DefaultHomeStoreError::CorruptMeta(
                    "qotd_seq below existing qotd entry",
                ));
            }

            let next_seq = meta_qotd_seq
                .max(max_qotd_key)
                .max(max_qotd_id_num)
                .checked_add(1)
                .ok_or(DefaultHomeStoreError::CorruptMeta("qotd_seq overflow"))?;
            let quote = QotdQuote {
                id: format!("q-{next_seq}"),
                author,
                text,
            };
            let quote_bytes = serde_json::to_vec(&quote)?;
            qotd.insert(next_seq, quote_bytes.as_slice())
                .map_err(redb_err)?;
            write_meta_u64(&mut meta, META_QOTD_SEQ, next_seq)?;
            append_journal_entry(
                &mut meta,
                &mut blobs,
                &mut journal,
                JournalOp::AddQotd,
                &quote_bytes,
            )?;
            quote
        };
        wtxn.commit().map_err(redb_err)?;
        Ok(quote)
    }

    /// Append a global stream entry atomically, passing the next monotonic
    /// `st-{N}` identifier to `make_entry` and keeping `next_stream_id` strictly
    /// above any explicit `st-{M}` identifier.
    pub fn append_stream_entry(
        &self,
        make_entry: impl FnOnce(String) -> StreamEntry,
    ) -> Result<StreamEntry, DefaultHomeStoreError> {
        let wtxn = self.db.begin_write().map_err(redb_err)?;
        let entry = {
            let mut meta = wtxn.open_table(DH_META).map_err(redb_err)?;
            require_initialized_mut(&meta)?;
            let mut blobs = wtxn.open_table(DH_BLOBS).map_err(redb_err)?;
            let mut journal = wtxn.open_table(DH_JOURNAL).map_err(redb_err)?;
            let mut stream = wtxn.open_table(DH_STREAM).map_err(redb_err)?;

            let next_id = read_meta_u64_mut(&meta, META_NEXT_STREAM_ID)?
                .ok_or(DefaultHomeStoreError::CorruptMeta("missing next_stream_id"))?;
            let meta_stream_seq = read_meta_u64_mut(&meta, META_STREAM_SEQ)?
                .ok_or(DefaultHomeStoreError::CorruptMeta("missing stream_seq"))?;
            let mut max_stream_key = 0u64;
            let mut max_stream_num = 0u64;
            {
                let iter = stream.iter().map_err(redb_err)?;
                for row in iter {
                    let (key, val) = row.map_err(redb_err)?;
                    max_stream_key = max_stream_key.max(key.value());
                    let stored: StreamEntry = serde_json::from_slice(val.value())?;
                    if let Some(num) = parse_prefixed_u64(&stored.id, "st-") {
                        max_stream_num = max_stream_num.max(num);
                    }
                }
            }
            if next_id <= max_stream_num {
                return Err(DefaultHomeStoreError::CorruptMeta(
                    "next_stream_id below existing stream entry id",
                ));
            }
            if meta_stream_seq < max_stream_key {
                return Err(DefaultHomeStoreError::CorruptMeta(
                    "stream_seq below existing stream row",
                ));
            }

            let suggested = format!("st-{next_id}");
            let entry = make_entry(suggested.clone());

            let mut new_next = if entry.id == suggested {
                next_id
                    .checked_add(1)
                    .ok_or(DefaultHomeStoreError::CorruptMeta(
                        "next_stream_id overflow",
                    ))?
            } else {
                next_id
            };
            if let Some(explicit_num) = parse_prefixed_u64(&entry.id, "st-") {
                let floor =
                    explicit_num
                        .checked_add(1)
                        .ok_or(DefaultHomeStoreError::CorruptMeta(
                            "next_stream_id overflow",
                        ))?;
                new_next = new_next.max(floor);
            }

            let next_seq = meta_stream_seq
                .max(max_stream_key)
                .checked_add(1)
                .ok_or(DefaultHomeStoreError::CorruptMeta("stream_seq overflow"))?;

            let entry_bytes = serde_json::to_vec(&entry)?;
            stream
                .insert(next_seq, entry_bytes.as_slice())
                .map_err(redb_err)?;
            write_meta_u64(&mut meta, META_STREAM_SEQ, next_seq)?;
            write_meta_u64(&mut meta, META_NEXT_STREAM_ID, new_next)?;
            append_journal_entry(
                &mut meta,
                &mut blobs,
                &mut journal,
                JournalOp::AppendStream,
                &entry_bytes,
            )?;
            entry
        };
        wtxn.commit().map_err(redb_err)?;
        Ok(entry)
    }

    /// Create or update-in-place a [`SessionDescriptor`] keyed by `session_id`,
    /// advancing `next_session_num` monotonically past any `sess-live-{K}` ID.
    ///
    /// Returns the committed descriptor and the total persisted session count.
    pub fn upsert_session(
        &self,
        make_session: impl FnOnce(u64) -> SessionDescriptor,
    ) -> Result<(SessionDescriptor, usize), DefaultHomeStoreError> {
        let wtxn = self.db.begin_write().map_err(redb_err)?;
        let (desc, count) = {
            let mut meta = wtxn.open_table(DH_META).map_err(redb_err)?;
            require_initialized_mut(&meta)?;
            let mut blobs = wtxn.open_table(DH_BLOBS).map_err(redb_err)?;
            let mut journal = wtxn.open_table(DH_JOURNAL).map_err(redb_err)?;
            let mut sessions = wtxn.open_table(DH_SESSIONS).map_err(redb_err)?;

            let next_num = read_meta_u64_mut(&meta, META_NEXT_SESSION_NUM)?.ok_or(
                DefaultHomeStoreError::CorruptMeta("missing next_session_num"),
            )?;
            let meta_session_seq = read_meta_u64_mut(&meta, META_SESSION_SEQ)?
                .ok_or(DefaultHomeStoreError::CorruptMeta("missing session_seq"))?;

            let mut existing_rows = Vec::new();
            let mut max_session_key = 0u64;
            let mut max_session_num = 0u64;
            {
                let iter = sessions.iter().map_err(redb_err)?;
                for row in iter {
                    let (key, val) = row.map_err(redb_err)?;
                    let seq_key = key.value();
                    max_session_key = max_session_key.max(seq_key);
                    let stored: SessionDescriptor = serde_json::from_slice(val.value())?;
                    if let Some(num) = parse_prefixed_u64(&stored.session_id, "sess-live-") {
                        max_session_num = max_session_num.max(num);
                    }
                    existing_rows.push((seq_key, stored.session_id));
                }
            }
            if next_num <= max_session_num {
                return Err(DefaultHomeStoreError::CorruptMeta(
                    "next_session_num below existing session id",
                ));
            }
            if meta_session_seq < max_session_key {
                return Err(DefaultHomeStoreError::CorruptMeta(
                    "session_seq below existing session row",
                ));
            }

            let suggested_id = format!("sess-live-{next_num}");
            let desc = make_session(next_num);

            let mut new_next = if desc.session_id == suggested_id {
                next_num
                    .checked_add(1)
                    .ok_or(DefaultHomeStoreError::CorruptMeta(
                        "next_session_num overflow",
                    ))?
            } else {
                next_num
            };
            if let Some(explicit_num) = parse_prefixed_u64(&desc.session_id, "sess-live-") {
                let floor =
                    explicit_num
                        .checked_add(1)
                        .ok_or(DefaultHomeStoreError::CorruptMeta(
                            "next_session_num overflow",
                        ))?;
                new_next = new_next.max(floor);
            }

            let existing_seq = existing_rows
                .iter()
                .find_map(|(seq, id)| (*id == desc.session_id).then_some(*seq));

            let desc_bytes = serde_json::to_vec(&desc)?;
            if let Some(seq) = existing_seq {
                sessions
                    .insert(seq, desc_bytes.as_slice())
                    .map_err(redb_err)?;
            } else {
                let next_seq = meta_session_seq
                    .max(max_session_key)
                    .checked_add(1)
                    .ok_or(DefaultHomeStoreError::CorruptMeta("session_seq overflow"))?;
                sessions
                    .insert(next_seq, desc_bytes.as_slice())
                    .map_err(redb_err)?;
                write_meta_u64(&mut meta, META_SESSION_SEQ, next_seq)?;
            }

            write_meta_u64(&mut meta, META_NEXT_SESSION_NUM, new_next)?;
            append_journal_entry(
                &mut meta,
                &mut blobs,
                &mut journal,
                JournalOp::UpsertSession,
                &desc_bytes,
            )?;

            let total = sessions.len().map_err(redb_err)?;
            let count = usize::try_from(total)
                .map_err(|_err| DefaultHomeStoreError::CorruptMeta("session count overflow"))?;
            (desc, count)
        };
        wtxn.commit().map_err(redb_err)?;
        Ok((desc, count))
    }

    /// Persist a `#176` scoped hash record, deduplicating raw content bytes by
    /// BLAKE3 digest in `dh_blobs_v1` while strictly isolating `(scope_id, hash)`
    /// keys in `dh_scoped_hashes_v1` and atomically superseding any prior hash
    /// bound to the same `(scope_id, alias)`.
    pub fn put_scoped_hash(
        &self,
        scope_id: &str,
        alias: &str,
        content: &str,
    ) -> Result<(String, ScopedHashRecord), DefaultHomeStoreError> {
        let digest = *blake3::hash(content.as_bytes()).as_bytes();
        let hash_hex = hex::encode(digest);
        let index_entry = ScopedHashIndexEntry {
            scope_id: scope_id.to_owned(),
            alias: alias.to_owned(),
            content_hash: digest,
        };
        let index_bytes = serde_json::to_vec(&index_entry)?;

        let wtxn = self.db.begin_write().map_err(redb_err)?;
        {
            let mut meta = wtxn.open_table(DH_META).map_err(redb_err)?;
            require_initialized_mut(&meta)?;
            let mut blobs = wtxn.open_table(DH_BLOBS).map_err(redb_err)?;
            let mut journal = wtxn.open_table(DH_JOURNAL).map_err(redb_err)?;
            let mut scoped = wtxn.open_table(DH_SCOPED_HASHES).map_err(redb_err)?;

            let mut superseded_hashes = Vec::new();
            {
                let range = scoped.range((scope_id, "")..).map_err(redb_err)?;
                for row in range {
                    let (key, val) = row.map_err(redb_err)?;
                    let (row_scope, row_hash) = key.value();
                    if row_scope != scope_id {
                        break;
                    }
                    if row_hash == hash_hex.as_str() {
                        continue;
                    }
                    let existing: ScopedHashIndexEntry = serde_json::from_slice(val.value())?;
                    if existing.alias == alias {
                        superseded_hashes.push(row_hash.to_owned());
                    }
                }
            }
            for old_hash in &superseded_hashes {
                scoped
                    .remove((scope_id, old_hash.as_str()))
                    .map_err(redb_err)?;
            }

            blobs
                .insert(digest.as_slice(), content.as_bytes())
                .map_err(redb_err)?;
            scoped
                .insert((scope_id, hash_hex.as_str()), index_bytes.as_slice())
                .map_err(redb_err)?;
            append_journal_entry(
                &mut meta,
                &mut blobs,
                &mut journal,
                JournalOp::PutScopedHash,
                &index_bytes,
            )?;
        }
        wtxn.commit().map_err(redb_err)?;

        Ok((
            hash_hex,
            ScopedHashRecord {
                scope_id: scope_id.to_owned(),
                alias: alias.to_owned(),
                content: content.to_owned(),
            },
        ))
    }

    /// Persist a Gemini TLS TOFU fingerprint pin for `"host:port"`.
    pub fn pin_tofu(
        &self,
        host_port: &str,
        fingerprint: &str,
    ) -> Result<(), DefaultHomeStoreError> {
        let payload_bytes = serde_json::to_vec(&json!({
            "host_port": host_port,
            "fingerprint": fingerprint,
        }))?;
        let wtxn = self.db.begin_write().map_err(redb_err)?;
        {
            let mut meta = wtxn.open_table(DH_META).map_err(redb_err)?;
            require_initialized_mut(&meta)?;
            let mut blobs = wtxn.open_table(DH_BLOBS).map_err(redb_err)?;
            let mut journal = wtxn.open_table(DH_JOURNAL).map_err(redb_err)?;
            let mut pins = wtxn.open_table(DH_TOFU_PINS).map_err(redb_err)?;

            pins.insert(host_port, fingerprint).map_err(redb_err)?;
            append_journal_entry(
                &mut meta,
                &mut blobs,
                &mut journal,
                JournalOp::PinTofu,
                &payload_bytes,
            )?;
        }
        wtxn.commit().map_err(redb_err)?;
        Ok(())
    }

    /// Persist a revoked capability reference checked on transport dispatch.
    pub fn revoke_cap(&self, cap_ref: &str) -> Result<(), DefaultHomeStoreError> {
        let payload_bytes = serde_json::to_vec(&json!({
            "cap_ref": cap_ref,
        }))?;
        let wtxn = self.db.begin_write().map_err(redb_err)?;
        {
            let mut meta = wtxn.open_table(DH_META).map_err(redb_err)?;
            require_initialized_mut(&meta)?;
            let mut blobs = wtxn.open_table(DH_BLOBS).map_err(redb_err)?;
            let mut journal = wtxn.open_table(DH_JOURNAL).map_err(redb_err)?;
            let mut revoked = wtxn.open_table(DH_REVOKED_CAPS).map_err(redb_err)?;

            revoked.insert(cap_ref, ()).map_err(redb_err)?;
            append_journal_entry(
                &mut meta,
                &mut blobs,
                &mut journal,
                JournalOp::RevokeCap,
                &payload_bytes,
            )?;
        }
        wtxn.commit().map_err(redb_err)?;
        Ok(())
    }

    /// Persist a dynamically ingested [`RecommendationEdge`], assigning its
    /// monotonic 1-based `version` atomically inside the `redb` write
    /// transaction and appending a [`JournalOp::PutRecoEdge`] record.
    pub fn add_recommendation_edge(
        &self,
        make_edge: impl FnOnce(u64) -> RecommendationEdge,
    ) -> Result<RecommendationEdge, DefaultHomeStoreError> {
        let wtxn = self.db.begin_write().map_err(redb_err)?;
        let edge = {
            let mut meta = wtxn.open_table(DH_META).map_err(redb_err)?;
            require_initialized_mut(&meta)?;
            let mut blobs = wtxn.open_table(DH_BLOBS).map_err(redb_err)?;
            let mut journal = wtxn.open_table(DH_JOURNAL).map_err(redb_err)?;
            let mut reco_edges = wtxn.open_table(DH_RECO_EDGES).map_err(redb_err)?;

            let meta_reco_seq = read_meta_u64_mut(&meta, META_RECO_SEQ)?
                .ok_or(DefaultHomeStoreError::CorruptMeta("missing reco_seq"))?;
            let mut max_reco_key = 0u64;
            let mut max_reco_ver = 0u64;
            {
                let iter = reco_edges.iter().map_err(redb_err)?;
                for row in iter {
                    let (key, val) = row.map_err(redb_err)?;
                    max_reco_key = max_reco_key.max(key.value());
                    let stored: RecommendationEdge = serde_json::from_slice(val.value())?;
                    max_reco_ver = max_reco_ver.max(stored.version);
                }
            }
            if meta_reco_seq < max_reco_key || meta_reco_seq < max_reco_ver {
                return Err(DefaultHomeStoreError::CorruptMeta(
                    "reco_seq below existing recommendation edge",
                ));
            }

            let next_seq = meta_reco_seq
                .max(max_reco_key)
                .max(max_reco_ver)
                .checked_add(1)
                .ok_or(DefaultHomeStoreError::CorruptMeta("reco_seq overflow"))?;
            let mut edge = make_edge(next_seq);
            edge.version = next_seq;
            let edge_bytes = serde_json::to_vec(&edge)?;
            reco_edges
                .insert(next_seq, edge_bytes.as_slice())
                .map_err(redb_err)?;
            write_meta_u64(&mut meta, META_RECO_SEQ, next_seq)?;
            append_journal_entry(
                &mut meta,
                &mut blobs,
                &mut journal,
                JournalOp::PutRecoEdge,
                &edge_bytes,
            )?;
            edge
        };
        wtxn.commit().map_err(redb_err)?;
        Ok(edge)
    }

    /// Atomically persist a BLAKE3-verified route-state snapshot under `namespace`
    /// in `dh_route_state_v1` and append a compact hash-chained journal summary.
    ///
    /// # Errors
    ///
    /// Returns [`DefaultHomeStoreError::CorruptMeta`] if `namespace` is empty or the
    /// store is uninitialized, or database/serialization errors on commit failure.
    pub fn save_route_state(
        &self,
        namespace: &str,
        payload: &[u8],
    ) -> Result<(), DefaultHomeStoreError> {
        if namespace.trim().is_empty() {
            return Err(DefaultHomeStoreError::CorruptMeta(
                "empty route state namespace",
            ));
        }
        let (digest, encoded) = encode_route_state_envelope(payload);
        let summary = serde_json::to_vec(&json!({
            "namespace": namespace,
            "payload_blake3": hex::encode(digest),
            "byte_len": payload.len(),
        }))?;
        let wtxn = self.db.begin_write().map_err(redb_err)?;
        {
            let mut meta = wtxn.open_table(DH_META).map_err(redb_err)?;
            require_initialized_mut(&meta)?;
            let mut blobs = wtxn.open_table(DH_BLOBS).map_err(redb_err)?;
            let mut journal = wtxn.open_table(DH_JOURNAL).map_err(redb_err)?;
            let mut route_states = wtxn.open_table(DH_ROUTE_STATE).map_err(redb_err)?;

            route_states
                .insert(namespace, encoded.as_slice())
                .map_err(redb_err)?;
            append_journal_entry(
                &mut meta,
                &mut blobs,
                &mut journal,
                JournalOp::SaveRouteState,
                &summary,
            )?;
        }
        wtxn.commit().map_err(redb_err)?;
        Ok(())
    }

    /// Load and BLAKE3-verify a single persisted route-state snapshot from `dh_route_state_v1`.
    ///
    /// # Errors
    ///
    /// Returns [`DefaultHomeStoreError::CorruptMeta`] if stored bytes are
    /// truncated (`< 32` bytes), [`DefaultHomeStoreError::CorruptBlob`] if
    /// BLAKE3 verification fails, or a database error on read failure.
    pub fn load_route_state(
        &self,
        namespace: &str,
    ) -> Result<Option<Vec<u8>>, DefaultHomeStoreError> {
        let rtxn = self.db.begin_read().map_err(redb_err)?;
        let table = rtxn.open_table(DH_ROUTE_STATE).map_err(redb_err)?;
        match table.get(namespace).map_err(redb_err)? {
            Some(val) => Ok(Some(decode_verified_route_state_envelope(val.value())?)),
            None => Ok(None),
        }
    }

    /// Load and BLAKE3-verify all persisted route-state snapshots from `dh_route_state_v1`.
    ///
    /// # Errors
    ///
    /// Returns [`DefaultHomeStoreError::CorruptMeta`] if any stored entry is
    /// truncated (`< 32` bytes), [`DefaultHomeStoreError::CorruptBlob`] if any
    /// namespace blob fails BLAKE3 verification, or a database error on read failure.
    pub fn load_all_route_states(
        &self,
    ) -> Result<BTreeMap<String, Vec<u8>>, DefaultHomeStoreError> {
        let rtxn = self.db.begin_read().map_err(redb_err)?;
        read_all_verified_route_states(&rtxn)
    }

    /// Delete a persisted route-state namespace from `dh_route_state_v1`.
    ///
    /// Returns `Ok(true)` and appends a [`JournalOp::DeleteRouteState`] entry if the
    /// namespace existed; returns `Ok(false)` without mutating the journal if absent.
    ///
    /// # Errors
    ///
    /// Returns [`DefaultHomeStoreError::CorruptMeta`] if `namespace` is empty or the
    /// store is uninitialized, or database/serialization errors on commit failure.
    pub fn delete_route_state(&self, namespace: &str) -> Result<bool, DefaultHomeStoreError> {
        if namespace.trim().is_empty() {
            return Err(DefaultHomeStoreError::CorruptMeta(
                "empty route state namespace",
            ));
        }
        let wtxn = self.db.begin_write().map_err(redb_err)?;
        let removed = {
            let mut meta = wtxn.open_table(DH_META).map_err(redb_err)?;
            require_initialized_mut(&meta)?;
            let mut blobs = wtxn.open_table(DH_BLOBS).map_err(redb_err)?;
            let mut journal = wtxn.open_table(DH_JOURNAL).map_err(redb_err)?;
            let mut route_states = wtxn.open_table(DH_ROUTE_STATE).map_err(redb_err)?;

            let existed = route_states.remove(namespace).map_err(redb_err)?.is_some();
            if existed {
                let summary = serde_json::to_vec(&json!({ "namespace": namespace }))?;
                append_journal_entry(
                    &mut meta,
                    &mut blobs,
                    &mut journal,
                    JournalOp::DeleteRouteState,
                    &summary,
                )?;
            }
            existed
        };
        if removed {
            wtxn.commit().map_err(redb_err)?;
        }
        Ok(removed)
    }

    /// Verify the entire contiguous BLAKE3 hash chain in `dh_journal_v1`,
    /// verifying every referenced payload blob in `dh_blobs_v1` and exact
    /// agreement with `dh_meta_v1` head pointers.
    ///
    /// Returns the verified journal sequence length.
    pub fn verify_journal(&self) -> Result<u64, DefaultHomeStoreError> {
        let rtxn = self.db.begin_read().map_err(redb_err)?;
        let (seq, _head) = verify_journal_in_txn(&rtxn)?;
        Ok(seq)
    }

    /// Read a blob from `dh_blobs_v1` by 32-byte BLAKE3 digest, re-verifying
    /// its digest before returning the bytes.
    pub fn get_verified_blob(
        &self,
        digest: &[u8; 32],
    ) -> Result<Option<Vec<u8>>, DefaultHomeStoreError> {
        let rtxn = self.db.begin_read().map_err(redb_err)?;
        let blobs = rtxn.open_table(DH_BLOBS).map_err(redb_err)?;
        read_verified_blob(&blobs, digest)
    }

    /// Return the total number of distinct content-addressed entries stored in
    /// `dh_blobs_v1`.
    pub fn blob_count(&self) -> Result<u64, DefaultHomeStoreError> {
        let rtxn = self.db.begin_read().map_err(redb_err)?;
        let blobs = rtxn.open_table(DH_BLOBS).map_err(redb_err)?;
        blobs.len().map_err(redb_err)
    }

    /// Mirror content-addressed bytes into the optional [`iroh_blobs::api::Store`]
    /// through [`ContentStore`] using `UntaggedIrohBlobs` so zero persistent
    /// tags are written to `store.tags()`.
    pub async fn mirror_blob_to_iroh(
        &self,
        bytes: Vec<u8>,
    ) -> Result<Option<Ingested>, DefaultHomeStoreError> {
        let Some(store) = &self.blob_store else {
            return Ok(None);
        };
        let cid = raw_content_id(&bytes);
        let len = u64::try_from(bytes.len())
            .map_err(|_err| DefaultHomeStoreError::CorruptMeta("blob length exceeds u64"))?;
        let content_store = ContentStore::new(
            UntaggedIrohBlobs(store.blobs().clone()),
            ContentStoreConfig::default(),
        );
        let ingested = content_store
            .ingest(&cid, len, Cursor::new(&bytes))
            .await
            .map_err(|err| DefaultHomeStoreError::BlobMirror(Box::new(err)))?;
        Ok(Some(ingested))
    }

    /// Read and BLAKE3-verify a previously mirrored blob from the optional
    /// [`iroh_blobs::api::Store`] through [`ContentStore`].
    pub async fn read_mirrored_blob(
        &self,
        digest: &[u8; 32],
    ) -> Result<Option<Vec<u8>>, DefaultHomeStoreError> {
        let Some(store) = &self.blob_store else {
            return Ok(None);
        };
        let cid = ContentId::new(IROH_PROFILE, *digest);
        let content_store = ContentStore::new(
            UntaggedIrohBlobs(store.blobs().clone()),
            ContentStoreConfig::default(),
        );
        content_store
            .get(&cid)
            .await
            .map_err(|err| DefaultHomeStoreError::BlobMirror(Box::new(err)))
    }
}

fn open_existing(
    path: &Path,
    blob_store: Option<Store>,
) -> Result<DefaultHomeStore, DefaultHomeStoreError> {
    let db = Database::builder()
        .set_check_integrity_on_open(true)
        .open(path)
        .map_err(redb_err)?;
    validate_existing_schema(&db)?;
    Ok(DefaultHomeStore { db, blob_store })
}

fn redb_err(err: impl Into<redb::Error>) -> DefaultHomeStoreError {
    DefaultHomeStoreError::Redb(Box::new(err.into()))
}

fn parent_dir(path: &Path) -> &Path {
    match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    }
}

fn creating_path(path: &Path) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let base = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(DEFAULT_HOME_STORE_FILE_NAME);
    parent_dir(path).join(format!("{base}.creating.{pid}.{n}"))
}

fn sync_dir(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        std::fs::File::open(dir)?.sync_all()?;
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
    }
    Ok(())
}

fn init_new_schema(db: &Database) -> Result<(), DefaultHomeStoreError> {
    let wtxn = db.begin_write().map_err(redb_err)?;
    {
        let mut meta = wtxn.open_table(DH_META).map_err(redb_err)?;
        let _ = wtxn.open_table(DH_BLOBS).map_err(redb_err)?;
        let _ = wtxn.open_table(DH_JOURNAL).map_err(redb_err)?;
        let _ = wtxn.open_table(DH_QOTD).map_err(redb_err)?;
        let _ = wtxn.open_table(DH_STREAM).map_err(redb_err)?;
        let _ = wtxn.open_table(DH_SESSIONS).map_err(redb_err)?;
        let _ = wtxn.open_table(DH_SCOPED_HASHES).map_err(redb_err)?;
        let _ = wtxn.open_table(DH_TOFU_PINS).map_err(redb_err)?;
        let _ = wtxn.open_table(DH_REVOKED_CAPS).map_err(redb_err)?;
        let _ = wtxn.open_table(DH_RECO_EDGES).map_err(redb_err)?;
        let _ = wtxn.open_table(DH_ROUTE_STATE).map_err(redb_err)?;

        write_meta_u64(&mut meta, META_SCHEMA_VERSION, DEFAULT_HOME_SCHEMA_VERSION)?;
        write_meta_u64(&mut meta, META_JOURNAL_SEQ, 0)?;
        meta.insert(META_JOURNAL_HEAD_HASH, [0u8; 32].as_slice())
            .map_err(redb_err)?;
    }
    wtxn.commit().map_err(redb_err)?;
    Ok(())
}

fn validate_existing_schema(db: &Database) -> Result<(), DefaultHomeStoreError> {
    let needs_route_state_table = {
        let rtxn = db.begin_read().map_err(redb_err)?;
        let meta = rtxn
            .open_table(DH_META)
            .map_err(|_err| DefaultHomeStoreError::CorruptMeta("missing dh_meta_v1 table"))?;
        let version = read_meta_u64(&meta, META_SCHEMA_VERSION)?
            .ok_or(DefaultHomeStoreError::CorruptMeta("missing schema_version"))?;
        if version != DEFAULT_HOME_SCHEMA_VERSION {
            return Err(DefaultHomeStoreError::UnsupportedSchema(version));
        }

        let _ = rtxn
            .open_table(DH_BLOBS)
            .map_err(|_err| DefaultHomeStoreError::CorruptMeta("missing dh_blobs_v1 table"))?;
        let _ = rtxn
            .open_table(DH_JOURNAL)
            .map_err(|_err| DefaultHomeStoreError::CorruptMeta("missing dh_journal_v1 table"))?;
        let _ = rtxn
            .open_table(DH_QOTD)
            .map_err(|_err| DefaultHomeStoreError::CorruptMeta("missing dh_qotd_v1 table"))?;
        let _ = rtxn
            .open_table(DH_STREAM)
            .map_err(|_err| DefaultHomeStoreError::CorruptMeta("missing dh_stream_v1 table"))?;
        let _ = rtxn
            .open_table(DH_SESSIONS)
            .map_err(|_err| DefaultHomeStoreError::CorruptMeta("missing dh_sessions_v1 table"))?;
        let _ = rtxn.open_table(DH_SCOPED_HASHES).map_err(|_err| {
            DefaultHomeStoreError::CorruptMeta("missing dh_scoped_hashes_v1 table")
        })?;
        let _ = rtxn
            .open_table(DH_TOFU_PINS)
            .map_err(|_err| DefaultHomeStoreError::CorruptMeta("missing dh_tofu_pins_v1 table"))?;
        let _ = rtxn.open_table(DH_REVOKED_CAPS).map_err(|_err| {
            DefaultHomeStoreError::CorruptMeta("missing dh_revoked_caps_v1 table")
        })?;
        let _ = rtxn
            .open_table(DH_RECO_EDGES)
            .map_err(|_err| DefaultHomeStoreError::CorruptMeta("missing dh_reco_edges_v1 table"))?;

        match rtxn.open_table(DH_ROUTE_STATE) {
            Ok(_) => false,
            Err(redb::TableError::TableDoesNotExist(_)) => true,
            Err(err) => return Err(redb_err(err)),
        }
    };

    if needs_route_state_table {
        // Additive schema-v1 upgrade: pre-C5-R2 databases contain the 10 core
        // v1 tables (`dh_meta_v1..dh_reco_edges_v1`) without `dh_route_state_v1`.
        // Create the empty additive table in a single atomic transaction
        // without mutating `dh_journal_v1` so existing hash chains stay intact.
        let wtxn = db.begin_write().map_err(redb_err)?;
        {
            let _ = wtxn.open_table(DH_ROUTE_STATE).map_err(redb_err)?;
        }
        wtxn.commit().map_err(redb_err)?;
    }

    Ok(())
}

fn seed_in_txn(
    wtxn: &WriteTransaction,
    mut seed: DefaultHomeSnapshot,
) -> Result<DefaultHomeSnapshot, DefaultHomeStoreError> {
    let mut meta = wtxn.open_table(DH_META).map_err(redb_err)?;
    let mut blobs = wtxn.open_table(DH_BLOBS).map_err(redb_err)?;
    let mut journal = wtxn.open_table(DH_JOURNAL).map_err(redb_err)?;
    let mut qotd = wtxn.open_table(DH_QOTD).map_err(redb_err)?;
    let mut stream = wtxn.open_table(DH_STREAM).map_err(redb_err)?;
    let mut sessions = wtxn.open_table(DH_SESSIONS).map_err(redb_err)?;
    let mut scoped = wtxn.open_table(DH_SCOPED_HASHES).map_err(redb_err)?;
    let mut pins = wtxn.open_table(DH_TOFU_PINS).map_err(redb_err)?;
    let mut revoked = wtxn.open_table(DH_REVOKED_CAPS).map_err(redb_err)?;
    let mut reco_edges = wtxn.open_table(DH_RECO_EDGES).map_err(redb_err)?;
    let mut route_states = wtxn.open_table(DH_ROUTE_STATE).map_err(redb_err)?;

    if read_initialized_marker_mut(&meta)? {
        return Err(DefaultHomeStoreError::CorruptMeta(
            "store already initialized",
        ));
    }

    let is_pristine = read_meta_u64_mut(&meta, META_JOURNAL_SEQ)? == Some(0)
        && read_meta_bytes32_mut(&meta, META_JOURNAL_HEAD_HASH)? == Some([0u8; 32])
        && meta
            .get(META_CARRIER_SIGNING_KEY)
            .map_err(redb_err)?
            .is_none()
        && meta.get(META_NEXT_STREAM_ID).map_err(redb_err)?.is_none()
        && meta.get(META_NEXT_SESSION_NUM).map_err(redb_err)?.is_none()
        && meta.get(META_QOTD_SEQ).map_err(redb_err)?.is_none()
        && meta.get(META_STREAM_SEQ).map_err(redb_err)?.is_none()
        && meta.get(META_SESSION_SEQ).map_err(redb_err)?.is_none()
        && meta.get(META_RECO_SEQ).map_err(redb_err)?.is_none()
        && journal.is_empty().map_err(redb_err)?
        && blobs.is_empty().map_err(redb_err)?
        && qotd.is_empty().map_err(redb_err)?
        && stream.is_empty().map_err(redb_err)?
        && sessions.is_empty().map_err(redb_err)?
        && scoped.is_empty().map_err(redb_err)?
        && pins.is_empty().map_err(redb_err)?
        && revoked.is_empty().map_err(redb_err)?
        && reco_edges.is_empty().map_err(redb_err)?
        && route_states.is_empty().map_err(redb_err)?;
    if !is_pristine {
        return Err(DefaultHomeStoreError::CorruptMeta(
            "initialized marker missing on non-empty store",
        ));
    }

    let mut qotd_seq = 0u64;
    for (idx, quote) in seed.qotd_quotes.iter().enumerate() {
        let seq = u64::try_from(idx)
            .ok()
            .and_then(|n| n.checked_add(1))
            .ok_or(DefaultHomeStoreError::CorruptMeta("qotd index overflow"))?;
        let bytes = serde_json::to_vec(quote)?;
        qotd.insert(seq, bytes.as_slice()).map_err(redb_err)?;
        qotd_seq = qotd_seq.max(seq);
        if let Some(num) = parse_prefixed_u64(&quote.id, "q-") {
            qotd_seq = qotd_seq.max(num);
        }
    }

    let mut stream_seq = 0u64;
    let mut max_stream_num = 0u64;
    for (idx, entry) in seed.stream_entries.iter().enumerate() {
        let seq = u64::try_from(idx)
            .ok()
            .and_then(|n| n.checked_add(1))
            .ok_or(DefaultHomeStoreError::CorruptMeta("stream index overflow"))?;
        let bytes = serde_json::to_vec(entry)?;
        let digest = *blake3::hash(&bytes).as_bytes();
        blobs
            .insert(digest.as_slice(), bytes.as_slice())
            .map_err(redb_err)?;
        stream.insert(seq, bytes.as_slice()).map_err(redb_err)?;
        stream_seq = stream_seq.max(seq);
        if let Some(num) = parse_prefixed_u64(&entry.id, "st-") {
            max_stream_num = max_stream_num.max(num);
        }
    }
    let stream_floor = max_stream_num
        .checked_add(1)
        .ok_or(DefaultHomeStoreError::CorruptMeta(
            "next_stream_id overflow",
        ))?;
    let next_stream_id = seed.next_stream_id.max(stream_floor);

    let mut session_seq = 0u64;
    let mut max_session_num = 0u64;
    for (idx, desc) in seed.sessions.iter().enumerate() {
        let seq = u64::try_from(idx)
            .ok()
            .and_then(|n| n.checked_add(1))
            .ok_or(DefaultHomeStoreError::CorruptMeta("session index overflow"))?;
        let bytes = serde_json::to_vec(desc)?;
        sessions.insert(seq, bytes.as_slice()).map_err(redb_err)?;
        session_seq = session_seq.max(seq);
        if let Some(num) = parse_prefixed_u64(&desc.session_id, "sess-live-") {
            max_session_num = max_session_num.max(num);
        }
    }
    let session_floor =
        max_session_num
            .checked_add(1)
            .ok_or(DefaultHomeStoreError::CorruptMeta(
                "next_session_num overflow",
            ))?;
    let next_session_num = seed.next_session_num.max(session_floor);

    let mut scoped_count = 0usize;
    for (scope_id, records) in &seed.scoped_hashes {
        for (hash_hex, rec) in records {
            if rec.scope_id != *scope_id {
                return Err(DefaultHomeStoreError::CorruptMeta(
                    "seed scoped hash scope_id mismatch",
                ));
            }
            let digest = *blake3::hash(rec.content.as_bytes()).as_bytes();
            let expected_hex = hex::encode(digest);
            if *hash_hex != expected_hex {
                return Err(DefaultHomeStoreError::CorruptMeta(
                    "seed scoped hash key does not match content digest",
                ));
            }
            blobs
                .insert(digest.as_slice(), rec.content.as_bytes())
                .map_err(redb_err)?;
            let idx_entry = ScopedHashIndexEntry {
                scope_id: rec.scope_id.clone(),
                alias: rec.alias.clone(),
                content_hash: digest,
            };
            let idx_bytes = serde_json::to_vec(&idx_entry)?;
            scoped
                .insert((scope_id.as_str(), hash_hex.as_str()), idx_bytes.as_slice())
                .map_err(redb_err)?;
            scoped_count = scoped_count
                .checked_add(1)
                .ok_or(DefaultHomeStoreError::CorruptMeta("scoped count overflow"))?;
        }
    }

    for (host_port, fp) in &seed.tofu_pins {
        pins.insert(host_port.as_str(), fp.as_str())
            .map_err(redb_err)?;
    }

    for cap in &seed.revoked_caps {
        revoked.insert(cap.as_str(), ()).map_err(redb_err)?;
    }

    let mut reco_seq = 0u64;
    for (idx, edge) in seed.recommendation_edges.iter_mut().enumerate() {
        let seq = u64::try_from(idx)
            .ok()
            .and_then(|n| n.checked_add(1))
            .ok_or(DefaultHomeStoreError::CorruptMeta("reco index overflow"))?;
        if edge.version == 0 {
            edge.version = seq;
        }
        let bytes = serde_json::to_vec(edge)?;
        reco_edges.insert(seq, bytes.as_slice()).map_err(redb_err)?;
        reco_seq = reco_seq.max(seq).max(edge.version);
    }

    for (ns, payload) in &seed.route_states {
        if ns.trim().is_empty() {
            return Err(DefaultHomeStoreError::CorruptMeta(
                "empty route state namespace in seed",
            ));
        }
        let (_digest, encoded) = encode_route_state_envelope(payload);
        route_states
            .insert(ns.as_str(), encoded.as_slice())
            .map_err(redb_err)?;
    }

    meta.insert(
        META_CARRIER_SIGNING_KEY,
        seed.carrier_signing_key_bytes.as_slice(),
    )
    .map_err(redb_err)?;
    write_meta_u64(&mut meta, META_QOTD_SEQ, qotd_seq)?;
    write_meta_u64(&mut meta, META_STREAM_SEQ, stream_seq)?;
    write_meta_u64(&mut meta, META_NEXT_STREAM_ID, next_stream_id)?;
    write_meta_u64(&mut meta, META_SESSION_SEQ, session_seq)?;
    write_meta_u64(&mut meta, META_NEXT_SESSION_NUM, next_session_num)?;
    write_meta_u64(&mut meta, META_RECO_SEQ, reco_seq)?;
    meta.insert(META_INITIALIZED, [1u8].as_slice())
        .map_err(redb_err)?;

    let carrier_pub_hex = hex::encode(seed.carrier_signing_key().verifying_key().as_bytes());
    let seed_summary = serde_json::to_vec(&json!({
        "qotd_count": seed.qotd_quotes.len(),
        "stream_count": seed.stream_entries.len(),
        "session_count": seed.sessions.len(),
        "scoped_count": scoped_count,
        "tofu_count": seed.tofu_pins.len(),
        "revoked_count": seed.revoked_caps.len(),
        "reco_count": seed.recommendation_edges.len(),
        "route_state_count": seed.route_states.len(),
        "carrier_pub_hex": carrier_pub_hex,
    }))?;
    let rec = append_journal_entry(
        &mut meta,
        &mut blobs,
        &mut journal,
        JournalOp::SeedInitial,
        &seed_summary,
    )?;

    seed.next_stream_id = next_stream_id;
    seed.next_session_num = next_session_num;
    seed.journal_seq = rec.seq;
    seed.journal_head_hash = rec.record_hash;
    Ok(seed)
}

fn load_snapshot_in_txn(
    rtxn: &ReadTransaction,
) -> Result<DefaultHomeSnapshot, DefaultHomeStoreError> {
    let meta = rtxn.open_table(DH_META).map_err(redb_err)?;
    if !read_initialized_marker(&meta)? {
        return Err(DefaultHomeStoreError::CorruptMeta("store not initialized"));
    }
    let blobs = rtxn.open_table(DH_BLOBS).map_err(redb_err)?;

    // 1. Re-verify every stored blob digest in dh_blobs_v1.
    verify_all_blobs_in_table(&blobs)?;

    // 2. Re-verify the full contiguous BLAKE3 hash-chained journal.
    let (journal_seq, journal_head_hash) = verify_journal_in_txn(rtxn)?;

    // 3. Load materialized domain tables in key order.
    let qotd_table = rtxn.open_table(DH_QOTD).map_err(redb_err)?;
    let mut qotd_quotes = Vec::new();
    let mut max_qotd_key = 0u64;
    let mut max_qotd_id_num = 0u64;
    for row in qotd_table.iter().map_err(redb_err)? {
        let (seq, val) = row.map_err(redb_err)?;
        max_qotd_key = max_qotd_key.max(seq.value());
        let quote: QotdQuote = serde_json::from_slice(val.value())?;
        if let Some(num) = parse_prefixed_u64(&quote.id, "q-") {
            max_qotd_id_num = max_qotd_id_num.max(num);
        }
        qotd_quotes.push(quote);
    }

    let stream_table = rtxn.open_table(DH_STREAM).map_err(redb_err)?;
    let mut stream_entries = Vec::new();
    let mut max_stream_key = 0u64;
    let mut max_stream_num = 0u64;
    for row in stream_table.iter().map_err(redb_err)? {
        let (seq, val) = row.map_err(redb_err)?;
        max_stream_key = max_stream_key.max(seq.value());
        let entry: StreamEntry = serde_json::from_slice(val.value())?;
        if let Some(num) = parse_prefixed_u64(&entry.id, "st-") {
            max_stream_num = max_stream_num.max(num);
        }
        stream_entries.push(entry);
    }

    let sessions_table = rtxn.open_table(DH_SESSIONS).map_err(redb_err)?;
    let mut sessions = Vec::new();
    let mut max_session_key = 0u64;
    let mut max_session_num = 0u64;
    for row in sessions_table.iter().map_err(redb_err)? {
        let (seq, val) = row.map_err(redb_err)?;
        max_session_key = max_session_key.max(seq.value());
        let desc: SessionDescriptor = serde_json::from_slice(val.value())?;
        if let Some(num) = parse_prefixed_u64(&desc.session_id, "sess-live-") {
            max_session_num = max_session_num.max(num);
        }
        sessions.push(desc);
    }

    let scoped_table = rtxn.open_table(DH_SCOPED_HASHES).map_err(redb_err)?;
    let mut scoped_hashes: BTreeMap<String, BTreeMap<String, ScopedHashRecord>> = BTreeMap::new();
    for row in scoped_table.iter().map_err(redb_err)? {
        let (key, val) = row.map_err(redb_err)?;
        let (scope_id, hash_hex) = key.value();
        let idx_entry: ScopedHashIndexEntry = serde_json::from_slice(val.value())?;
        if idx_entry.scope_id != scope_id || hex::encode(idx_entry.content_hash) != hash_hex {
            return Err(DefaultHomeStoreError::CorruptMeta(
                "scoped hash index key mismatch",
            ));
        }
        let raw_content = read_verified_blob(&blobs, &idx_entry.content_hash)?.ok_or(
            DefaultHomeStoreError::CorruptMeta("missing blob for scoped hash"),
        )?;
        let content = String::from_utf8(raw_content).map_err(|_err| {
            DefaultHomeStoreError::CorruptMeta("scoped hash blob is not valid UTF-8")
        })?;
        scoped_hashes
            .entry(scope_id.to_owned())
            .or_default()
            .insert(
                hash_hex.to_owned(),
                ScopedHashRecord {
                    scope_id: idx_entry.scope_id,
                    alias: idx_entry.alias,
                    content,
                },
            );
    }

    let pins_table = rtxn.open_table(DH_TOFU_PINS).map_err(redb_err)?;
    let mut tofu_pins = BTreeMap::new();
    for row in pins_table.iter().map_err(redb_err)? {
        let (k, v) = row.map_err(redb_err)?;
        tofu_pins.insert(k.value().to_owned(), v.value().to_owned());
    }

    let revoked_table = rtxn.open_table(DH_REVOKED_CAPS).map_err(redb_err)?;
    let mut revoked_caps = BTreeSet::new();
    for row in revoked_table.iter().map_err(redb_err)? {
        let (k, _v) = row.map_err(redb_err)?;
        revoked_caps.insert(k.value().to_owned());
    }

    let reco_table = rtxn.open_table(DH_RECO_EDGES).map_err(redb_err)?;
    let mut recommendation_edges = Vec::new();
    let mut max_reco_key = 0u64;
    let mut max_reco_ver = 0u64;
    for row in reco_table.iter().map_err(redb_err)? {
        let (seq, val) = row.map_err(redb_err)?;
        max_reco_key = max_reco_key.max(seq.value());
        let edge: RecommendationEdge = serde_json::from_slice(val.value())?;
        max_reco_ver = max_reco_ver.max(edge.version);
        recommendation_edges.push(edge);
    }

    let route_states = read_all_verified_route_states(rtxn)?;

    let carrier_signing_key_bytes = read_meta_bytes32(&meta, META_CARRIER_SIGNING_KEY)?.ok_or(
        DefaultHomeStoreError::CorruptMeta("missing carrier_signing_key"),
    )?;
    let qotd_seq = read_meta_u64(&meta, META_QOTD_SEQ)?
        .ok_or(DefaultHomeStoreError::CorruptMeta("missing qotd_seq"))?;
    if qotd_seq < max_qotd_key || qotd_seq < max_qotd_id_num {
        return Err(DefaultHomeStoreError::CorruptMeta(
            "qotd_seq below existing qotd entry",
        ));
    }
    let stream_seq = read_meta_u64(&meta, META_STREAM_SEQ)?
        .ok_or(DefaultHomeStoreError::CorruptMeta("missing stream_seq"))?;
    if stream_seq < max_stream_key {
        return Err(DefaultHomeStoreError::CorruptMeta(
            "stream_seq below existing stream row",
        ));
    }
    let next_stream_id = read_meta_u64(&meta, META_NEXT_STREAM_ID)?
        .ok_or(DefaultHomeStoreError::CorruptMeta("missing next_stream_id"))?;
    if next_stream_id <= max_stream_num {
        return Err(DefaultHomeStoreError::CorruptMeta(
            "next_stream_id below existing stream entry id",
        ));
    }
    let session_seq = read_meta_u64(&meta, META_SESSION_SEQ)?
        .ok_or(DefaultHomeStoreError::CorruptMeta("missing session_seq"))?;
    if session_seq < max_session_key {
        return Err(DefaultHomeStoreError::CorruptMeta(
            "session_seq below existing session row",
        ));
    }
    let next_session_num = read_meta_u64(&meta, META_NEXT_SESSION_NUM)?.ok_or(
        DefaultHomeStoreError::CorruptMeta("missing next_session_num"),
    )?;
    if next_session_num <= max_session_num {
        return Err(DefaultHomeStoreError::CorruptMeta(
            "next_session_num below existing session id",
        ));
    }
    let reco_seq = read_meta_u64(&meta, META_RECO_SEQ)?
        .ok_or(DefaultHomeStoreError::CorruptMeta("missing reco_seq"))?;
    if reco_seq < max_reco_key || reco_seq < max_reco_ver {
        return Err(DefaultHomeStoreError::CorruptMeta(
            "reco_seq below existing recommendation edge",
        ));
    }

    Ok(DefaultHomeSnapshot {
        qotd_quotes,
        stream_entries,
        next_stream_id,
        sessions,
        next_session_num,
        scoped_hashes,
        carrier_signing_key_bytes,
        tofu_pins,
        revoked_caps,
        recommendation_edges,
        route_states,
        journal_seq,
        journal_head_hash,
    })
}

fn encode_route_state_envelope(payload: &[u8]) -> ([u8; 32], Vec<u8>) {
    let digest = *blake3::hash(payload).as_bytes();
    let mut encoded = Vec::with_capacity(32_usize.saturating_add(payload.len()));
    encoded.extend_from_slice(&digest);
    encoded.extend_from_slice(payload);
    (digest, encoded)
}

fn decode_verified_route_state_envelope(raw: &[u8]) -> Result<Vec<u8>, DefaultHomeStoreError> {
    let (expected, payload) =
        raw.split_at_checked(32)
            .ok_or(DefaultHomeStoreError::CorruptMeta(
                "truncated route state envelope",
            ))?;
    let actual = *blake3::hash(payload).as_bytes();
    if actual.as_slice() != expected {
        return Err(DefaultHomeStoreError::CorruptBlob {
            expected: hex::encode(expected),
            actual: hex::encode(actual),
        });
    }
    Ok(payload.to_vec())
}

fn read_all_verified_route_states(
    rtxn: &ReadTransaction,
) -> Result<BTreeMap<String, Vec<u8>>, DefaultHomeStoreError> {
    let table = rtxn.open_table(DH_ROUTE_STATE).map_err(redb_err)?;
    let mut out = BTreeMap::new();
    for row in table.iter().map_err(redb_err)? {
        let (k, v) = row.map_err(redb_err)?;
        let payload = decode_verified_route_state_envelope(v.value())?;
        out.insert(k.value().to_owned(), payload);
    }
    Ok(out)
}

fn verify_all_blobs_in_table(
    blobs: &ReadOnlyTable<&'static [u8], &'static [u8]>,
) -> Result<(), DefaultHomeStoreError> {
    for row in blobs.iter().map_err(redb_err)? {
        let (key, val) = row.map_err(redb_err)?;
        let expected = key.value();
        if expected.len() != 32 {
            return Err(DefaultHomeStoreError::CorruptMeta(
                "invalid blob digest length in dh_blobs_v1",
            ));
        }
        let actual = *blake3::hash(val.value()).as_bytes();
        if actual.as_slice() != expected {
            return Err(DefaultHomeStoreError::CorruptBlob {
                expected: hex::encode(expected),
                actual: hex::encode(actual),
            });
        }
    }
    Ok(())
}

fn read_verified_blob(
    blobs: &ReadOnlyTable<&'static [u8], &'static [u8]>,
    digest: &[u8; 32],
) -> Result<Option<Vec<u8>>, DefaultHomeStoreError> {
    let Some(val) = blobs.get(digest.as_slice()).map_err(redb_err)? else {
        return Ok(None);
    };
    let bytes = val.value().to_vec();
    let actual = *blake3::hash(&bytes).as_bytes();
    if actual != *digest {
        return Err(DefaultHomeStoreError::CorruptBlob {
            expected: hex::encode(digest),
            actual: hex::encode(actual),
        });
    }
    Ok(Some(bytes))
}

fn verify_journal_in_txn(rtxn: &ReadTransaction) -> Result<(u64, [u8; 32]), DefaultHomeStoreError> {
    let meta = rtxn.open_table(DH_META).map_err(redb_err)?;
    let blobs = rtxn.open_table(DH_BLOBS).map_err(redb_err)?;
    let journal = rtxn.open_table(DH_JOURNAL).map_err(redb_err)?;

    let initialized = read_initialized_marker(&meta)?;
    let meta_seq = read_meta_u64(&meta, META_JOURNAL_SEQ)?
        .ok_or(DefaultHomeStoreError::CorruptMeta("missing journal_seq"))?;
    let meta_head = read_meta_bytes32(&meta, META_JOURNAL_HEAD_HASH)?.ok_or(
        DefaultHomeStoreError::CorruptMeta("missing journal_head_hash"),
    )?;

    let mut expected_seq = 1u64;
    let mut running_hash = [0u8; 32];
    let mut count = 0u64;

    for row in journal.iter().map_err(redb_err)? {
        let (key, val) = row.map_err(redb_err)?;
        let key_seq = key.value();
        if key_seq != expected_seq {
            return Err(DefaultHomeStoreError::CorruptJournal {
                seq: expected_seq,
                reason: format!("expected contiguous seq {expected_seq}, found {key_seq}"),
            });
        }
        let rec: JournalRecord = serde_json::from_slice(val.value()).map_err(|err| {
            DefaultHomeStoreError::CorruptJournal {
                seq: key_seq,
                reason: format!("invalid journal JSON: {err}"),
            }
        })?;
        if rec.seq != key_seq {
            return Err(DefaultHomeStoreError::CorruptJournal {
                seq: key_seq,
                reason: format!("record seq {} does not match key {key_seq}", rec.seq),
            });
        }
        if rec.prev_hash != running_hash {
            return Err(DefaultHomeStoreError::CorruptJournal {
                seq: key_seq,
                reason: "prev_hash chain mismatch".to_owned(),
            });
        }
        let recomputed = compute_journal_hash(rec.seq, &rec.prev_hash, &rec.payload_hash, rec.op);
        if rec.record_hash != recomputed {
            return Err(DefaultHomeStoreError::CorruptJournal {
                seq: key_seq,
                reason: "record_hash digest mismatch".to_owned(),
            });
        }
        if read_verified_blob(&blobs, &rec.payload_hash)?.is_none() {
            return Err(DefaultHomeStoreError::CorruptJournal {
                seq: key_seq,
                reason: "missing payload blob in dh_blobs_v1".to_owned(),
            });
        }

        running_hash = rec.record_hash;
        count = key_seq;
        expected_seq =
            expected_seq
                .checked_add(1)
                .ok_or_else(|| DefaultHomeStoreError::CorruptJournal {
                    seq: key_seq,
                    reason: "journal sequence overflow".to_owned(),
                })?;
    }

    if initialized && count == 0 {
        return Err(DefaultHomeStoreError::CorruptJournal {
            seq: 1,
            reason: "initialized store has empty journal".to_owned(),
        });
    }
    if !initialized && count > 0 {
        return Err(DefaultHomeStoreError::CorruptMeta(
            "initialized marker missing on non-empty store",
        ));
    }
    if count != meta_seq {
        return Err(DefaultHomeStoreError::CorruptJournal {
            seq: count.max(meta_seq),
            reason: format!("journal length {count} disagrees with meta journal_seq {meta_seq}"),
        });
    }
    if running_hash != meta_head {
        return Err(DefaultHomeStoreError::CorruptJournal {
            seq: count,
            reason: "journal head hash disagrees with meta journal_head_hash".to_owned(),
        });
    }
    Ok((count, running_hash))
}

fn append_journal_entry(
    meta: &mut Table<'_, &'static str, &'static [u8]>,
    blobs: &mut Table<'_, &'static [u8], &'static [u8]>,
    journal: &mut Table<'_, u64, &'static [u8]>,
    op: JournalOp,
    payload_bytes: &[u8],
) -> Result<JournalRecord, DefaultHomeStoreError> {
    let prev_seq = read_meta_u64_mut(meta, META_JOURNAL_SEQ)?
        .ok_or(DefaultHomeStoreError::CorruptMeta("missing journal_seq"))?;
    let prev_hash = read_meta_bytes32_mut(meta, META_JOURNAL_HEAD_HASH)?.ok_or(
        DefaultHomeStoreError::CorruptMeta("missing journal_head_hash"),
    )?;

    match journal.last().map_err(redb_err)? {
        None => {
            if op != JournalOp::SeedInitial || prev_seq != 0 || prev_hash != [0u8; 32] {
                return Err(DefaultHomeStoreError::CorruptMeta(
                    "journal metadata disagrees with empty journal",
                ));
            }
        }
        Some((last_key, last_val)) => {
            let tail_seq = last_key.value();
            let last_rec: JournalRecord =
                serde_json::from_slice(last_val.value()).map_err(|err| {
                    DefaultHomeStoreError::CorruptJournal {
                        seq: tail_seq,
                        reason: format!("invalid tail journal record json: {err}"),
                    }
                })?;
            if tail_seq == 0
                || prev_seq != tail_seq
                || last_rec.seq != tail_seq
                || prev_hash != last_rec.record_hash
            {
                return Err(DefaultHomeStoreError::CorruptMeta(
                    "journal metadata disagrees with journal tail",
                ));
            }
            let recomputed = compute_journal_hash(
                last_rec.seq,
                &last_rec.prev_hash,
                &last_rec.payload_hash,
                last_rec.op,
            );
            if last_rec.record_hash != recomputed {
                return Err(DefaultHomeStoreError::CorruptJournal {
                    seq: tail_seq,
                    reason: "tail journal record_hash digest mismatch".to_owned(),
                });
            }
        }
    }

    let seq = prev_seq
        .checked_add(1)
        .ok_or(DefaultHomeStoreError::CorruptMeta("journal_seq overflow"))?;

    let payload_hash = *blake3::hash(payload_bytes).as_bytes();
    blobs
        .insert(payload_hash.as_slice(), payload_bytes)
        .map_err(redb_err)?;

    let record_hash = compute_journal_hash(seq, &prev_hash, &payload_hash, op);
    let record = JournalRecord {
        seq,
        prev_hash,
        record_hash,
        payload_hash,
        op,
    };
    let record_bytes = serde_json::to_vec(&record)?;
    journal
        .insert(seq, record_bytes.as_slice())
        .map_err(redb_err)?;
    write_meta_u64(meta, META_JOURNAL_SEQ, seq)?;
    meta.insert(META_JOURNAL_HEAD_HASH, record_hash.as_slice())
        .map_err(redb_err)?;
    Ok(record)
}

fn compute_journal_hash(
    seq: u64,
    prev_hash: &[u8; 32],
    payload_hash: &[u8; 32],
    op: JournalOp,
) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(JOURNAL_HASH_DOMAIN);
    hasher.update(&seq.to_be_bytes());
    hasher.update(prev_hash);
    hasher.update(payload_hash);
    hasher.update(op.tag().as_bytes());
    *hasher.finalize().as_bytes()
}

fn write_meta_u64(
    meta: &mut Table<'_, &'static str, &'static [u8]>,
    key: &'static str,
    val: u64,
) -> Result<(), DefaultHomeStoreError> {
    meta.insert(key, val.to_be_bytes().as_slice())
        .map_err(redb_err)?;
    Ok(())
}

fn read_meta_u64(
    meta: &ReadOnlyTable<&'static str, &'static [u8]>,
    key: &'static str,
) -> Result<Option<u64>, DefaultHomeStoreError> {
    let Some(val) = meta.get(key).map_err(redb_err)? else {
        return Ok(None);
    };
    let bytes: [u8; 8] = val
        .value()
        .try_into()
        .map_err(|_err| DefaultHomeStoreError::CorruptMeta("invalid u64 metadata length"))?;
    Ok(Some(u64::from_be_bytes(bytes)))
}

fn read_meta_u64_mut(
    meta: &Table<'_, &'static str, &'static [u8]>,
    key: &'static str,
) -> Result<Option<u64>, DefaultHomeStoreError> {
    let Some(val) = meta.get(key).map_err(redb_err)? else {
        return Ok(None);
    };
    let bytes: [u8; 8] = val
        .value()
        .try_into()
        .map_err(|_err| DefaultHomeStoreError::CorruptMeta("invalid u64 metadata length"))?;
    Ok(Some(u64::from_be_bytes(bytes)))
}

fn read_meta_bytes32(
    meta: &ReadOnlyTable<&'static str, &'static [u8]>,
    key: &'static str,
) -> Result<Option<[u8; 32]>, DefaultHomeStoreError> {
    let Some(val) = meta.get(key).map_err(redb_err)? else {
        return Ok(None);
    };
    let bytes: [u8; 32] = val
        .value()
        .try_into()
        .map_err(|_err| DefaultHomeStoreError::CorruptMeta("invalid 32-byte metadata length"))?;
    Ok(Some(bytes))
}

fn read_meta_bytes32_mut(
    meta: &Table<'_, &'static str, &'static [u8]>,
    key: &'static str,
) -> Result<Option<[u8; 32]>, DefaultHomeStoreError> {
    let Some(val) = meta.get(key).map_err(redb_err)? else {
        return Ok(None);
    };
    let bytes: [u8; 32] = val
        .value()
        .try_into()
        .map_err(|_err| DefaultHomeStoreError::CorruptMeta("invalid 32-byte metadata length"))?;
    Ok(Some(bytes))
}

fn read_initialized_marker(
    meta: &ReadOnlyTable<&'static str, &'static [u8]>,
) -> Result<bool, DefaultHomeStoreError> {
    let Some(val) = meta.get(META_INITIALIZED).map_err(redb_err)? else {
        return Ok(false);
    };
    if val.value() != [1u8] {
        return Err(DefaultHomeStoreError::CorruptMeta(
            "invalid initialized marker",
        ));
    }
    Ok(true)
}

fn read_initialized_marker_mut(
    meta: &Table<'_, &'static str, &'static [u8]>,
) -> Result<bool, DefaultHomeStoreError> {
    let Some(val) = meta.get(META_INITIALIZED).map_err(redb_err)? else {
        return Ok(false);
    };
    if val.value() != [1u8] {
        return Err(DefaultHomeStoreError::CorruptMeta(
            "invalid initialized marker",
        ));
    }
    Ok(true)
}

fn require_initialized_mut(
    meta: &Table<'_, &'static str, &'static [u8]>,
) -> Result<(), DefaultHomeStoreError> {
    if !read_initialized_marker_mut(meta)? {
        return Err(DefaultHomeStoreError::CorruptMeta("store not initialized"));
    }
    Ok(())
}

fn parse_prefixed_u64(id: &str, prefix: &str) -> Option<u64> {
    let rest = id.strip_prefix(prefix)?;
    if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    rest.parse::<u64>().ok()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use futures_lite::StreamExt as _;
    use id_core::layout::{EmbedMode, Rect, SessionStatus};
    use iroh_blobs::store::fs::FsStore;
    use iroh_blobs::store::mem::MemStore;

    fn sample_seed() -> DefaultHomeSnapshot {
        DefaultHomeSnapshot {
            qotd_quotes: vec![
                QotdQuote {
                    id: "q-1".to_owned(),
                    author: "Edsger Dijkstra".to_owned(),
                    text: "Simplicity is prerequisite for reliability.".to_owned(),
                },
                QotdQuote {
                    id: "q-2".to_owned(),
                    author: "Barbara Liskov".to_owned(),
                    text: "Abstraction is the key to managing software complexity.".to_owned(),
                },
                QotdQuote {
                    id: "q-3".to_owned(),
                    author: "Leslie Lamport".to_owned(),
                    text: "A distributed system is one in which the failure of a computer you did not know existed can render your own computer unusable.".to_owned(),
                },
                QotdQuote {
                    id: "q-4".to_owned(),
                    author: "Donald Knuth".to_owned(),
                    text: "Programs are meant to be read by humans and only incidentally for computers to execute.".to_owned(),
                },
            ],
            stream_entries: vec![
                StreamEntry {
                    id: "st-1".to_owned(),
                    kind: "chat".to_owned(),
                    author: "alice".to_owned(),
                    body: "Welcome to the unified ID stream!".to_owned(),
                    reply_to: None,
                    app_id: None,
                    result_kind: None,
                    outcome: None,
                    app_result: None,
                },
                StreamEntry {
                    id: "st-2".to_owned(),
                    kind: "phpbb".to_owned(),
                    author: "bob".to_owned(),
                    body: "Thread: Architecture notes for default view.".to_owned(),
                    reply_to: None,
                    app_id: None,
                    result_kind: None,
                    outcome: None,
                    app_result: None,
                },
                StreamEntry {
                    id: "st-3".to_owned(),
                    kind: "tweet".to_owned(),
                    author: "carol".to_owned(),
                    body: "Deterministic polar radial graphs shipped!".to_owned(),
                    reply_to: None,
                    app_id: None,
                    result_kind: None,
                    outcome: None,
                    app_result: None,
                },
                StreamEntry {
                    id: "st-4".to_owned(),
                    kind: "app_result".to_owned(),
                    author: "dave".to_owned(),
                    body: "dave defeated bob in 28 moves.".to_owned(),
                    reply_to: None,
                    app_id: Some("chess".to_owned()),
                    result_kind: Some("match".to_owned()),
                    outcome: Some("1-0".to_owned()),
                    app_result: None,
                },
            ],
            next_stream_id: 5,
            sessions: vec![SessionDescriptor {
                session_id: "sess-initial-1".to_owned(),
                app_id: "docs-viewer".to_owned(),
                slot_id: Some("slot-1".to_owned()),
                page_id: "workspace".to_owned(),
                status: SessionStatus::Foreground,
                mode: EmbedMode::Embed,
                rect: Rect::new(0, 0, 720, 640),
                focused: true,
                is_pure: true,
                tick_count: 1,
                last_active_at: 1,
                escalated: false,
            }],
            next_session_num: 2,
            scoped_hashes: BTreeMap::new(),
            carrier_signing_key_bytes: [42u8; 32],
            tofu_pins: BTreeMap::new(),
            revoked_caps: BTreeSet::new(),
            recommendation_edges: Vec::new(),
            route_states: BTreeMap::new(),
            journal_seq: 0,
            journal_head_hash: [0u8; 32],
        }
    }

    #[test]
    fn fresh_store_seeds_defaults_and_is_idempotent_across_reopen() {
        // Bare relative paths normalize empty parent() to "." (critical for `id serve`).
        assert_eq!(
            parent_dir(Path::new(DEFAULT_HOME_STORE_FILE_NAME)),
            Path::new(".")
        );
        assert_eq!(
            parent_dir(Path::new("nested/sub/.default-home.redb")),
            Path::new("nested/sub")
        );

        let dir = tempfile::tempdir().unwrap();
        let db_path = dir
            .path()
            .join("nested")
            .join("sub")
            .join(DEFAULT_HOME_STORE_FILE_NAME);

        let snap1 = {
            let store = DefaultHomeStore::open(&db_path, None).unwrap();
            let snap = store.load_or_seed(sample_seed()).unwrap();
            assert_eq!(snap.qotd_quotes.len(), 4);
            assert_eq!(snap.stream_entries.len(), 4);
            assert_eq!(snap.next_stream_id, 5);
            assert_eq!(snap.sessions.len(), 1);
            assert_eq!(snap.next_session_num, 2);
            assert_eq!(snap.journal_seq, 1);
            assert_ne!(snap.journal_head_hash, [0u8; 32]);
            assert_eq!(store.verify_journal().unwrap(), 1);
            snap
        };

        // Reopen with a different seed key; must return persisted snapshot verbatim.
        let mut alternate_seed = sample_seed();
        alternate_seed.carrier_signing_key_bytes = [99u8; 32];
        let store2 = DefaultHomeStore::open(&db_path, None).unwrap();
        let snap2 = store2.load_or_seed(alternate_seed).unwrap();
        assert_eq!(snap2, snap1);
        assert_eq!(snap2.journal_seq, 1);
        assert_eq!(snap2.carrier_signing_key_bytes, [42u8; 32]);
        assert_eq!(store2.verify_journal().unwrap(), 1);
    }

    #[test]
    fn all_mutations_survive_full_drop_and_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join(DEFAULT_HOME_STORE_FILE_NAME);

        let expected_hash_hex: String;
        let expected_empty_hex: String;
        let expected_key_bytes: [u8; 32];
        let expected_journal_seq: u64;

        {
            let store = DefaultHomeStore::open(&db_path, None).unwrap();
            let seed_snap = store.load_or_seed(sample_seed()).unwrap();
            expected_key_bytes = seed_snap.carrier_signing_key_bytes;

            // QOTD mutation
            let q5 = store
                .add_qotd("Ada Lovelace".to_owned(), "Analytical Engine.".to_owned())
                .unwrap();
            assert_eq!(q5.id, "q-5");

            // Stream mutations: auto-allocated, reply, app_result, and explicit st-42
            let st5 = store
                .append_stream_entry(|id| StreamEntry {
                    id,
                    kind: "chat".to_owned(),
                    author: "alice".to_owned(),
                    body: "persistent chat".to_owned(),
                    reply_to: None,
                    app_id: None,
                    result_kind: None,
                    outcome: None,
                    app_result: None,
                })
                .unwrap();
            assert_eq!(st5.id, "st-5");

            let st6 = store
                .append_stream_entry(|id| StreamEntry {
                    id,
                    kind: "chat".to_owned(),
                    author: "bob".to_owned(),
                    body: "reply body".to_owned(),
                    reply_to: Some("st-5".to_owned()),
                    app_id: None,
                    result_kind: None,
                    outcome: None,
                    app_result: None,
                })
                .unwrap();
            assert_eq!(st6.id, "st-6");

            let st7 = store
                .append_stream_entry(|id| StreamEntry {
                    id,
                    kind: "app_result".to_owned(),
                    author: "host".to_owned(),
                    body: "chess 1-0".to_owned(),
                    reply_to: None,
                    app_id: Some("chess".to_owned()),
                    result_kind: Some("match".to_owned()),
                    outcome: Some("1-0".to_owned()),
                    app_result: Some(json!({ "attested": false, "badge": "unattested" })),
                })
                .unwrap();
            assert_eq!(st7.id, "st-7");

            let st42 = store
                .append_stream_entry(|_suggested| StreamEntry {
                    id: "st-42".to_owned(),
                    kind: "tweet".to_owned(),
                    author: "carol".to_owned(),
                    body: "explicit high id".to_owned(),
                    reply_to: None,
                    app_id: None,
                    result_kind: None,
                    outcome: None,
                    app_result: None,
                })
                .unwrap();
            assert_eq!(st42.id, "st-42");

            // Sessions: new background session + in-place update of sess-initial-1 (no dup!)
            let (sess2, count2) = store
                .upsert_session(|num| SessionDescriptor {
                    session_id: format!("sess-live-{num}"),
                    app_id: "obsidian".to_owned(),
                    slot_id: Some(format!("slot-{num}")),
                    page_id: "workspace".to_owned(),
                    status: SessionStatus::Background,
                    mode: EmbedMode::Embed,
                    rect: Rect::new(0, 0, 480, 360),
                    focused: false,
                    is_pure: true,
                    tick_count: 3,
                    last_active_at: num,
                    escalated: false,
                })
                .unwrap();
            assert_eq!(sess2.session_id, "sess-live-2");
            assert_eq!(count2, 2);

            let (updated_initial, count_after_upsert) = store
                .upsert_session(|_num| SessionDescriptor {
                    session_id: "sess-initial-1".to_owned(),
                    app_id: "docs-viewer".to_owned(),
                    slot_id: Some("slot-1".to_owned()),
                    page_id: "workspace".to_owned(),
                    status: SessionStatus::Background,
                    mode: EmbedMode::Embed,
                    rect: Rect::new(0, 0, 720, 640),
                    focused: false,
                    is_pure: true,
                    tick_count: 9,
                    last_active_at: 99,
                    escalated: false,
                })
                .unwrap();
            assert_eq!(updated_initial.tick_count, 9);
            assert_eq!(count_after_upsert, 2);

            // Scoped hashes: identical content across two scopes deduplicates in DH_BLOBS
            let blobs_before_scoped = store.blob_count().unwrap();
            let (h_a, rec_a) = store
                .put_scoped_hash("scope-a", "alpha.md", "Identical #176 payload")
                .unwrap();
            let blobs_after_first = store.blob_count().unwrap();
            let (h_b, rec_b) = store
                .put_scoped_hash("scope-b", "beta.md", "Identical #176 payload")
                .unwrap();
            let blobs_after_second = store.blob_count().unwrap();
            assert_eq!(h_a, h_b);
            assert_eq!(rec_a.alias, "alpha.md");
            assert_eq!(rec_b.alias, "beta.md");
            // First put adds content blob + journal payload (+2); second deduplicates content (+1).
            assert_eq!(blobs_after_first, blobs_before_scoped + 2);
            assert_eq!(blobs_after_second, blobs_after_first + 1);
            expected_hash_hex = h_a;

            // Empty payload in scoped hash
            let (h_empty, _) = store
                .put_scoped_hash("scope-empty", "empty.txt", "")
                .unwrap();
            expected_empty_hex = h_empty;

            // TOFU pin & revoked cap
            store
                .pin_tofu("gemini.example:1965", "SHA256:pinned-cert-1")
                .unwrap();
            store.revoke_cap("cap-custom-revoked").unwrap();

            expected_journal_seq = store.verify_journal().unwrap();
            assert_eq!(expected_journal_seq, 13);
        }

        // Reopen completely fresh from disk
        let store2 = DefaultHomeStore::open(&db_path, None).unwrap();
        let snap = store2.load_or_seed(sample_seed()).unwrap();
        assert_eq!(snap.qotd_quotes.len(), 5);
        assert_eq!(snap.qotd_quotes[4].id, "q-5");
        assert_eq!(snap.qotd_quotes[4].author, "Ada Lovelace");

        assert_eq!(snap.stream_entries.len(), 8);
        assert_eq!(snap.stream_entries[4].id, "st-5");
        assert_eq!(snap.stream_entries[5].reply_to.as_deref(), Some("st-5"));
        assert_eq!(snap.stream_entries[6].kind, "app_result");
        assert_eq!(snap.stream_entries[7].id, "st-42");
        assert_eq!(snap.next_stream_id, 43);

        assert_eq!(snap.sessions.len(), 2);
        assert_eq!(snap.sessions[0].session_id, "sess-initial-1");
        assert_eq!(snap.sessions[0].tick_count, 9);
        assert_eq!(snap.sessions[0].status, SessionStatus::Background);
        assert_eq!(snap.sessions[1].session_id, "sess-live-2");
        assert_eq!(snap.next_session_num, 3);

        assert_eq!(
            snap.scoped_hashes["scope-a"][&expected_hash_hex].alias,
            "alpha.md"
        );
        assert_eq!(
            snap.scoped_hashes["scope-b"][&expected_hash_hex].alias,
            "beta.md"
        );
        assert_eq!(
            snap.scoped_hashes["scope-empty"][&expected_empty_hex].content,
            ""
        );

        assert_eq!(
            snap.tofu_pins
                .get("gemini.example:1965")
                .map(String::as_str),
            Some("SHA256:pinned-cert-1")
        );
        assert!(!snap.revoked_caps.contains("cap-revoked-after-send"));
        assert!(snap.revoked_caps.contains("cap-custom-revoked"));
        assert_eq!(snap.carrier_signing_key_bytes, expected_key_bytes);
        assert_eq!(snap.carrier_signing_key().to_bytes(), expected_key_bytes);
        assert_eq!(snap.journal_seq, expected_journal_seq);
        assert_eq!(store2.verify_journal().unwrap(), expected_journal_seq);

        // Post-reopen allocations must never collide with persisted IDs.
        let q6 = store2
            .add_qotd("Grace Hopper".to_owned(), "Ship it.".to_owned())
            .unwrap();
        assert_eq!(q6.id, "q-6");

        let st43 = store2
            .append_stream_entry(|id| StreamEntry {
                id,
                kind: "chat".to_owned(),
                author: "alice".to_owned(),
                body: "post-reopen".to_owned(),
                reply_to: None,
                app_id: None,
                result_kind: None,
                outcome: None,
                app_result: None,
            })
            .unwrap();
        assert_eq!(st43.id, "st-43");

        let (sess3, count3) = store2
            .upsert_session(|num| SessionDescriptor {
                session_id: format!("sess-live-{num}"),
                app_id: "chess".to_owned(),
                slot_id: Some(format!("slot-{num}")),
                page_id: "workspace".to_owned(),
                status: SessionStatus::Foreground,
                mode: EmbedMode::Embed,
                rect: Rect::new(0, 0, 480, 360),
                focused: false,
                is_pure: true,
                tick_count: 1,
                last_active_at: num,
                escalated: false,
            })
            .unwrap();
        assert_eq!(sess3.session_id, "sess-live-3");
        assert_eq!(count3, 3);
    }

    #[test]
    fn corruption_truncation_tamper_and_bad_schema_fail_closed() {
        let dir = tempfile::tempdir().unwrap();

        // 1. 0-byte truncated file must fail closed (never silently wipe).
        let zero_path = dir.path().join("zero.redb");
        std::fs::write(&zero_path, b"").unwrap();
        let err = DefaultHomeStore::open(&zero_path, None).unwrap_err();
        assert!(matches!(err, DefaultHomeStoreError::Redb(_)));
        assert_eq!(std::fs::metadata(&zero_path).unwrap().len(), 0);

        // 2. Garbage bytes must fail closed without panicking.
        let garbage_path = dir.path().join("garbage.redb");
        std::fs::write(&garbage_path, b"not-a-valid-redb-file-at-all").unwrap();
        let err = DefaultHomeStore::open(&garbage_path, None).unwrap_err();
        assert!(matches!(err, DefaultHomeStoreError::Redb(_)));

        // 3. Flipped byte in DH_BLOBS -> CorruptBlob on load_or_seed & get_verified_blob.
        let blob_tamper_path = dir.path().join("blob_tamper.redb");
        let content_digest = *blake3::hash(b"integrity-protected").as_bytes();
        {
            let store = DefaultHomeStore::open(&blob_tamper_path, None).unwrap();
            store.load_or_seed(sample_seed()).unwrap();
            store
                .put_scoped_hash("scope-sec", "doc.txt", "integrity-protected")
                .unwrap();
        }
        {
            let raw_db = Database::open(&blob_tamper_path).unwrap();
            let wtxn = raw_db.begin_write().unwrap();
            {
                let mut blobs = wtxn.open_table(DH_BLOBS).unwrap();
                blobs
                    .insert(content_digest.as_slice(), b"integrity-CORRUPTED".as_slice())
                    .unwrap();
            }
            wtxn.commit().unwrap();
        }
        {
            let store = DefaultHomeStore::open(&blob_tamper_path, None).unwrap();
            let err = store.get_verified_blob(&content_digest).unwrap_err();
            assert!(matches!(err, DefaultHomeStoreError::CorruptBlob { .. }));
            let err = store.load_or_seed(sample_seed()).unwrap_err();
            assert!(matches!(err, DefaultHomeStoreError::CorruptBlob { .. }));
        }

        // 4. Tampered DH_JOURNAL entry -> CorruptJournal.
        let journal_tamper_path = dir.path().join("journal_tamper.redb");
        {
            let store = DefaultHomeStore::open(&journal_tamper_path, None).unwrap();
            store.load_or_seed(sample_seed()).unwrap();
            store.pin_tofu("host:1965", "SHA256:abc").unwrap();
        }
        {
            let raw_db = Database::open(&journal_tamper_path).unwrap();
            let wtxn = raw_db.begin_write().unwrap();
            {
                let mut journal = wtxn.open_table(DH_JOURNAL).unwrap();
                let mut rec: JournalRecord = {
                    let existing = journal.get(2).unwrap().unwrap();
                    serde_json::from_slice(existing.value()).unwrap()
                };
                rec.record_hash[0] ^= 0xFF;
                let tampered = serde_json::to_vec(&rec).unwrap();
                journal.insert(2, tampered.as_slice()).unwrap();
            }
            wtxn.commit().unwrap();
        }
        {
            let store = DefaultHomeStore::open(&journal_tamper_path, None).unwrap();
            let err = store.verify_journal().unwrap_err();
            assert!(matches!(
                err,
                DefaultHomeStoreError::CorruptJournal { seq: 2, .. }
            ));
            let err = store.load_or_seed(sample_seed()).unwrap_err();
            assert!(matches!(
                err,
                DefaultHomeStoreError::CorruptJournal { seq: 2, .. }
            ));
        }

        // 5. Unsupported schema_version == 99 -> UnsupportedSchema(99), data never wiped.
        let schema_path = dir.path().join("schema99.redb");
        {
            let store = DefaultHomeStore::open(&schema_path, None).unwrap();
            store.load_or_seed(sample_seed()).unwrap();
        }
        {
            let raw_db = Database::open(&schema_path).unwrap();
            let wtxn = raw_db.begin_write().unwrap();
            {
                let mut meta = wtxn.open_table(DH_META).unwrap();
                write_meta_u64(&mut meta, META_SCHEMA_VERSION, 99).unwrap();
            }
            wtxn.commit().unwrap();
        }
        let err = DefaultHomeStore::open(&schema_path, None).unwrap_err();
        assert!(matches!(err, DefaultHomeStoreError::UnsupportedSchema(99)));
        // Verify schema_version is still 99 and file was not wiped.
        {
            let raw_db = Database::open(&schema_path).unwrap();
            let rtxn = raw_db.begin_read().unwrap();
            let meta = rtxn.open_table(DH_META).unwrap();
            assert_eq!(read_meta_u64(&meta, META_SCHEMA_VERSION).unwrap(), Some(99));
        }
    }

    #[tokio::test]
    async fn iroh_blobs_fs_store_mirror_is_idempotent_and_never_pollutes_tags() {
        let dir = tempfile::tempdir().unwrap();
        let blobs_dir = dir.path().join("blobs");
        let db_path = dir.path().join(DEFAULT_HOME_STORE_FILE_NAME);
        let payload = b"mirrored-content-addressed-payload-176".to_vec();
        let digest = *blake3::hash(&payload).as_bytes();
        let iroh_hash = Hash::from_bytes(digest);

        {
            let fs_store = FsStore::load(&blobs_dir).await.unwrap();
            let api_store: Store = fs_store.clone().into();
            let store = DefaultHomeStore::open(&db_path, Some(api_store.clone())).unwrap();
            store.load_or_seed(sample_seed()).unwrap();

            let first = store
                .mirror_blob_to_iroh(payload.clone())
                .await
                .unwrap()
                .unwrap();
            assert!(first.newly_stored);
            assert_eq!(first.bytes, u64::try_from(payload.len()).unwrap());

            let second = store
                .mirror_blob_to_iroh(payload.clone())
                .await
                .unwrap()
                .unwrap();
            assert!(!second.newly_stored);

            assert!(api_store.blobs().has(iroh_hash).await.unwrap());
            assert_eq!(
                store.read_mirrored_blob(&digest).await.unwrap().as_deref(),
                Some(payload.as_slice())
            );

            // CRITICAL: store.tags().list() must remain 100% empty (zero auto-* tags!).
            let tags: Vec<_> = api_store
                .tags()
                .list()
                .await
                .unwrap()
                .try_collect()
                .await
                .unwrap();
            assert!(tags.is_empty(), "expected zero tags, found {tags:?}");

            drop(store);
            drop(api_store);
            fs_store.shutdown().await.unwrap();
        }

        // Reopen both FsStore and DefaultHomeStore and verify durable readback + zero tags.
        let fs_store2 = FsStore::load(&blobs_dir).await.unwrap();
        let api_store2: Store = fs_store2.clone().into();
        let store2 = DefaultHomeStore::open(&db_path, Some(api_store2.clone())).unwrap();
        assert!(api_store2.blobs().has(iroh_hash).await.unwrap());
        assert_eq!(
            store2.read_mirrored_blob(&digest).await.unwrap().as_deref(),
            Some(payload.as_slice())
        );
        let tags2: Vec<_> = api_store2
            .tags()
            .list()
            .await
            .unwrap()
            .try_collect()
            .await
            .unwrap();
        assert!(
            tags2.is_empty(),
            "expected zero tags after reopen, found {tags2:?}"
        );

        drop(store2);
        drop(api_store2);
        fs_store2.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn in_memory_backend_runs_full_lifecycle_with_zero_disk_files() {
        let mem: Store = MemStore::new().into();
        let store = DefaultHomeStore::in_memory(Some(mem.clone())).unwrap();
        let snap = store.load_or_seed(sample_seed()).unwrap();
        assert_eq!(snap.journal_seq, 1);

        let q5 = store
            .add_qotd("Author".to_owned(), "In-memory quote".to_owned())
            .unwrap();
        assert_eq!(q5.id, "q-5");

        let st5 = store
            .append_stream_entry(|id| StreamEntry {
                id,
                kind: "chat".to_owned(),
                author: "mem".to_owned(),
                body: "hello mem".to_owned(),
                reply_to: None,
                app_id: None,
                result_kind: None,
                outcome: None,
                app_result: None,
            })
            .unwrap();
        assert_eq!(st5.id, "st-5");

        let (sess2, count) = store
            .upsert_session(|num| SessionDescriptor {
                session_id: format!("sess-live-{num}"),
                app_id: "chess".to_owned(),
                slot_id: Some(format!("slot-{num}")),
                page_id: "workspace".to_owned(),
                status: SessionStatus::Background,
                mode: EmbedMode::Embed,
                rect: Rect::new(0, 0, 480, 360),
                focused: false,
                is_pure: true,
                tick_count: 1,
                last_active_at: num,
                escalated: false,
            })
            .unwrap();
        assert_eq!(sess2.session_id, "sess-live-2");
        assert_eq!(count, 2);

        let (h, rec) = store
            .put_scoped_hash("mem-scope", "note.md", "in-memory content")
            .unwrap();
        assert_eq!(rec.content, "in-memory content");
        let digest = *blake3::hash(b"in-memory content").as_bytes();
        assert_eq!(h, hex::encode(digest));

        let ingested = store
            .mirror_blob_to_iroh(b"in-memory content".to_vec())
            .await
            .unwrap()
            .unwrap();
        assert!(ingested.newly_stored);
        let tags: Vec<_> = mem
            .tags()
            .list()
            .await
            .unwrap()
            .try_collect()
            .await
            .unwrap();
        assert!(
            tags.is_empty(),
            "expected zero in-memory tags, found {tags:?}"
        );

        store.pin_tofu("mem.local:1965", "SHA256:mem").unwrap();
        store.revoke_cap("cap-mem").unwrap();
        assert_eq!(store.verify_journal().unwrap(), 7);
    }

    #[test]
    fn missing_initialized_marker_on_populated_store_fails_closed() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("missing_init.redb");
        let scoped_digest = *blake3::hash(b"secret-payload").as_bytes();

        // Populate store with seed + 5 domain mutations (journal_seq == 6).
        {
            let store = DefaultHomeStore::open(&db_path, None).unwrap();
            let snap = store.load_or_seed(sample_seed()).unwrap();
            assert_eq!(snap.carrier_signing_key_bytes, [42u8; 32]);
            store
                .add_qotd("Author".to_owned(), "Extra quote".to_owned())
                .unwrap();
            let st5 = store
                .append_stream_entry(|id| StreamEntry {
                    id,
                    kind: "chat".to_owned(),
                    author: "alice".to_owned(),
                    body: "existing st-5".to_owned(),
                    reply_to: None,
                    app_id: None,
                    result_kind: None,
                    outcome: None,
                    app_result: None,
                })
                .unwrap();
            assert_eq!(st5.id, "st-5");
            store
                .put_scoped_hash("scope-a", "doc.txt", "secret-payload")
                .unwrap();
            store.pin_tofu("host:1965", "SHA256:pin-1").unwrap();
            store.revoke_cap("cap-1").unwrap();
            assert_eq!(store.verify_journal().unwrap(), 6);
        }

        // Delete META_INITIALIZED and flip bits in a stored blob.
        {
            let raw_db = Database::open(&db_path).unwrap();
            let wtxn = raw_db.begin_write().unwrap();
            {
                let mut meta = wtxn.open_table(DH_META).unwrap();
                meta.remove(META_INITIALIZED).unwrap();
                let mut blobs = wtxn.open_table(DH_BLOBS).unwrap();
                let mut corrupted = blobs
                    .get(scoped_digest.as_slice())
                    .unwrap()
                    .unwrap()
                    .value()
                    .to_vec();
                corrupted[0] ^= 0xFF;
                blobs
                    .insert(scoped_digest.as_slice(), corrupted.as_slice())
                    .unwrap();
            }
            wtxn.commit().unwrap();
        }

        // Reopen: load_or_seed MUST fail closed without overwriting signing key or reseeding.
        {
            let store = DefaultHomeStore::open(&db_path, None).unwrap();
            let mut alt_seed = sample_seed();
            alt_seed.carrier_signing_key_bytes = [0xEEu8; 32];
            let err = store.load_or_seed(alt_seed).unwrap_err();
            assert!(
                matches!(
                    err,
                    DefaultHomeStoreError::CorruptMeta(
                        "initialized marker missing on non-empty store"
                    )
                ),
                "expected CorruptMeta for missing initialized marker, got {err:?}"
            );
            let j_err = store.verify_journal().unwrap_err();
            assert!(
                matches!(
                    j_err,
                    DefaultHomeStoreError::CorruptMeta(
                        "initialized marker missing on non-empty store"
                    )
                ),
                "expected verify_journal to fail on missing initialized marker, got {j_err:?}"
            );
            let m_err = store
                .append_stream_entry(|id| StreamEntry {
                    id,
                    kind: "chat".to_owned(),
                    author: "bob".to_owned(),
                    body: "should fail".to_owned(),
                    reply_to: None,
                    app_id: None,
                    result_kind: None,
                    outcome: None,
                    app_result: None,
                })
                .unwrap_err();
            assert!(matches!(
                m_err,
                DefaultHomeStoreError::CorruptMeta("store not initialized")
            ));
        }

        // Verify original signing key and journal length were never overwritten.
        {
            let raw_db = Database::open(&db_path).unwrap();
            let rtxn = raw_db.begin_read().unwrap();
            let meta = rtxn.open_table(DH_META).unwrap();
            assert_eq!(
                read_meta_bytes32(&meta, META_CARRIER_SIGNING_KEY).unwrap(),
                Some([42u8; 32])
            );
            let journal = rtxn.open_table(DH_JOURNAL).unwrap();
            assert_eq!(journal.len().unwrap(), 6);
        }

        // Invalid initialized marker bytes ([0u8], [2u8]) must also fail closed.
        let invalid_marker_path = dir.path().join("invalid_init.redb");
        {
            let store = DefaultHomeStore::open(&invalid_marker_path, None).unwrap();
            store.load_or_seed(sample_seed()).unwrap();
        }
        for bad_marker in [[0u8].as_slice(), [2u8].as_slice(), [].as_slice()] {
            {
                let raw_db = Database::open(&invalid_marker_path).unwrap();
                let wtxn = raw_db.begin_write().unwrap();
                {
                    let mut meta = wtxn.open_table(DH_META).unwrap();
                    meta.insert(META_INITIALIZED, bad_marker).unwrap();
                }
                wtxn.commit().unwrap();
            }
            let store = DefaultHomeStore::open(&invalid_marker_path, None).unwrap();
            let err = store.load_or_seed(sample_seed()).unwrap_err();
            assert!(
                matches!(
                    err,
                    DefaultHomeStoreError::CorruptMeta("invalid initialized marker")
                ),
                "expected invalid initialized marker for {bad_marker:?}, got {err:?}"
            );
            let j_err = store.verify_journal().unwrap_err();
            assert!(matches!(
                j_err,
                DefaultHomeStoreError::CorruptMeta("invalid initialized marker")
            ));
        }

        // Seed scoped_hashes with mismatched rec.scope_id must fail closed during seed.
        let mismatch_seed_path = dir.path().join("mismatch_seed.redb");
        let store = DefaultHomeStore::open(&mismatch_seed_path, None).unwrap();
        let mut bad_seed = sample_seed();
        let digest_hex = hex::encode(blake3::hash(b"hello").as_bytes());
        let mut scope_map = BTreeMap::new();
        scope_map.insert(
            digest_hex,
            ScopedHashRecord {
                scope_id: "scope-wrong".to_owned(),
                alias: "doc.txt".to_owned(),
                content: "hello".to_owned(),
            },
        );
        bad_seed
            .scoped_hashes
            .insert("scope-a".to_owned(), scope_map);
        let err = store.load_or_seed(bad_seed).unwrap_err();
        assert!(matches!(
            err,
            DefaultHomeStoreError::CorruptMeta("seed scoped hash scope_id mismatch")
        ));
    }

    #[test]
    fn missing_or_downgraded_counter_metadata_fails_closed() {
        let dir = tempfile::tempdir().unwrap();

        let make_populated = |name: &str| -> PathBuf {
            let path = dir.path().join(name);
            let store = DefaultHomeStore::open(&path, None).unwrap();
            store.load_or_seed(sample_seed()).unwrap();
            let q5 = store
                .add_qotd("Author".to_owned(), "Quote 5".to_owned())
                .unwrap();
            assert_eq!(q5.id, "q-5");
            let st5 = store
                .append_stream_entry(|id| StreamEntry {
                    id,
                    kind: "chat".to_owned(),
                    author: "alice".to_owned(),
                    body: "entry 5".to_owned(),
                    reply_to: None,
                    app_id: None,
                    result_kind: None,
                    outcome: None,
                    app_result: None,
                })
                .unwrap();
            assert_eq!(st5.id, "st-5");
            let (sess2, _) = store
                .upsert_session(|num| SessionDescriptor {
                    session_id: format!("sess-live-{num}"),
                    app_id: "chess".to_owned(),
                    slot_id: Some(format!("slot-{num}")),
                    page_id: "workspace".to_owned(),
                    status: SessionStatus::Background,
                    mode: EmbedMode::Embed,
                    rect: Rect::new(0, 0, 480, 360),
                    focused: false,
                    is_pure: true,
                    tick_count: 1,
                    last_active_at: num,
                    escalated: false,
                })
                .unwrap();
            assert_eq!(sess2.session_id, "sess-live-2");
            path
        };

        let tamper_meta = |path: &Path, key: &'static str, new_val: Option<u64>| {
            let raw_db = Database::open(path).unwrap();
            let wtxn = raw_db.begin_write().unwrap();
            {
                let mut meta = wtxn.open_table(DH_META).unwrap();
                if let Some(v) = new_val {
                    write_meta_u64(&mut meta, key, v).unwrap();
                } else {
                    meta.remove(key).unwrap();
                }
            }
            wtxn.commit().unwrap();
        };

        let make_stream = |id: String| StreamEntry {
            id,
            kind: "chat".to_owned(),
            author: "tester".to_owned(),
            body: "should fail".to_owned(),
            reply_to: None,
            app_id: None,
            result_kind: None,
            outcome: None,
            app_result: None,
        };
        let make_sess = |num: u64| SessionDescriptor {
            session_id: format!("sess-live-{num}"),
            app_id: "chess".to_owned(),
            slot_id: Some(format!("slot-{num}")),
            page_id: "workspace".to_owned(),
            status: SessionStatus::Foreground,
            mode: EmbedMode::Embed,
            rect: Rect::new(0, 0, 480, 360),
            focused: false,
            is_pure: true,
            tick_count: 1,
            last_active_at: num,
            escalated: false,
        };

        // 1. Missing next_stream_id -> both load_or_seed and append_stream_entry fail closed.
        let p1 = make_populated("missing_next_stream.redb");
        tamper_meta(&p1, META_NEXT_STREAM_ID, None);
        {
            let store = DefaultHomeStore::open(&p1, None).unwrap();
            assert!(matches!(
                store.load_or_seed(sample_seed()).unwrap_err(),
                DefaultHomeStoreError::CorruptMeta("missing next_stream_id")
            ));
            assert!(matches!(
                store.append_stream_entry(make_stream).unwrap_err(),
                DefaultHomeStoreError::CorruptMeta("missing next_stream_id")
            ));
        }

        // 2. Downgraded next_stream_id (2 and boundary 5 when st-5 exists) -> fails closed.
        let p2 = make_populated("downgraded_next_stream.redb");
        for bad_next in [2u64, 5u64] {
            tamper_meta(&p2, META_NEXT_STREAM_ID, Some(bad_next));
            let store = DefaultHomeStore::open(&p2, None).unwrap();
            assert!(matches!(
                store.load_or_seed(sample_seed()).unwrap_err(),
                DefaultHomeStoreError::CorruptMeta("next_stream_id below existing stream entry id")
            ));
            assert!(matches!(
                store.append_stream_entry(make_stream).unwrap_err(),
                DefaultHomeStoreError::CorruptMeta("next_stream_id below existing stream entry id")
            ));
        }

        // 3. Missing & downgraded next_session_num -> fails closed on load and upsert_session.
        let p3 = make_populated("missing_next_session.redb");
        tamper_meta(&p3, META_NEXT_SESSION_NUM, None);
        {
            let store = DefaultHomeStore::open(&p3, None).unwrap();
            assert!(matches!(
                store.load_or_seed(sample_seed()).unwrap_err(),
                DefaultHomeStoreError::CorruptMeta("missing next_session_num")
            ));
            assert!(matches!(
                store.upsert_session(make_sess).unwrap_err(),
                DefaultHomeStoreError::CorruptMeta("missing next_session_num")
            ));
        }
        for bad_next in [1u64, 2u64] {
            tamper_meta(&p3, META_NEXT_SESSION_NUM, Some(bad_next));
            let store = DefaultHomeStore::open(&p3, None).unwrap();
            assert!(matches!(
                store.load_or_seed(sample_seed()).unwrap_err(),
                DefaultHomeStoreError::CorruptMeta("next_session_num below existing session id")
            ));
            assert!(matches!(
                store.upsert_session(make_sess).unwrap_err(),
                DefaultHomeStoreError::CorruptMeta("next_session_num below existing session id")
            ));
        }

        // 4. Missing & downgraded qotd_seq -> fails closed on load and add_qotd.
        let p4 = make_populated("bad_qotd_seq.redb");
        tamper_meta(&p4, META_QOTD_SEQ, None);
        {
            let store = DefaultHomeStore::open(&p4, None).unwrap();
            assert!(matches!(
                store.load_or_seed(sample_seed()).unwrap_err(),
                DefaultHomeStoreError::CorruptMeta("missing qotd_seq")
            ));
            assert!(matches!(
                store.add_qotd("a".to_owned(), "b".to_owned()).unwrap_err(),
                DefaultHomeStoreError::CorruptMeta("missing qotd_seq")
            ));
        }
        tamper_meta(&p4, META_QOTD_SEQ, Some(4));
        {
            let store = DefaultHomeStore::open(&p4, None).unwrap();
            assert!(matches!(
                store.load_or_seed(sample_seed()).unwrap_err(),
                DefaultHomeStoreError::CorruptMeta("qotd_seq below existing qotd entry")
            ));
            assert!(matches!(
                store.add_qotd("a".to_owned(), "b".to_owned()).unwrap_err(),
                DefaultHomeStoreError::CorruptMeta("qotd_seq below existing qotd entry")
            ));
        }

        // 5. Missing & downgraded stream_seq -> fails closed on load and append_stream_entry.
        let p5 = make_populated("bad_stream_seq.redb");
        tamper_meta(&p5, META_STREAM_SEQ, None);
        {
            let store = DefaultHomeStore::open(&p5, None).unwrap();
            assert!(matches!(
                store.load_or_seed(sample_seed()).unwrap_err(),
                DefaultHomeStoreError::CorruptMeta("missing stream_seq")
            ));
            assert!(matches!(
                store.append_stream_entry(make_stream).unwrap_err(),
                DefaultHomeStoreError::CorruptMeta("missing stream_seq")
            ));
        }
        tamper_meta(&p5, META_STREAM_SEQ, Some(4));
        {
            let store = DefaultHomeStore::open(&p5, None).unwrap();
            assert!(matches!(
                store.load_or_seed(sample_seed()).unwrap_err(),
                DefaultHomeStoreError::CorruptMeta("stream_seq below existing stream row")
            ));
            assert!(matches!(
                store.append_stream_entry(make_stream).unwrap_err(),
                DefaultHomeStoreError::CorruptMeta("stream_seq below existing stream row")
            ));
        }

        // 6. Missing & downgraded session_seq -> fails closed on load and upsert_session.
        let p6 = make_populated("bad_session_seq.redb");
        tamper_meta(&p6, META_SESSION_SEQ, None);
        {
            let store = DefaultHomeStore::open(&p6, None).unwrap();
            assert!(matches!(
                store.load_or_seed(sample_seed()).unwrap_err(),
                DefaultHomeStoreError::CorruptMeta("missing session_seq")
            ));
            assert!(matches!(
                store.upsert_session(make_sess).unwrap_err(),
                DefaultHomeStoreError::CorruptMeta("missing session_seq")
            ));
        }
        tamper_meta(&p6, META_SESSION_SEQ, Some(1));
        {
            let store = DefaultHomeStore::open(&p6, None).unwrap();
            assert!(matches!(
                store.load_or_seed(sample_seed()).unwrap_err(),
                DefaultHomeStoreError::CorruptMeta("session_seq below existing session row")
            ));
            assert!(matches!(
                store.upsert_session(make_sess).unwrap_err(),
                DefaultHomeStoreError::CorruptMeta("session_seq below existing session row")
            ));
        }
    }

    #[test]
    fn concurrent_first_open_never_split_brains_and_uses_0600_mode() {
        use std::sync::{Arc, Barrier};

        let dir = tempfile::tempdir().unwrap();

        for round in 0..5u32 {
            let round_dir = dir.path().join(format!("round-{round}"));
            let fresh_path = round_dir.join(DEFAULT_HOME_STORE_FILE_NAME);
            let start_barrier = Arc::new(Barrier::new(2));
            let done_barrier = Arc::new(Barrier::new(2));

            let mut handles = Vec::with_capacity(2);
            for _ in 0..2 {
                let p = fresh_path.clone();
                let start = Arc::clone(&start_barrier);
                let done = Arc::clone(&done_barrier);
                handles.push(std::thread::spawn(move || {
                    start.wait();
                    let res = DefaultHomeStore::open(&p, None);
                    // Hold any winning store open until BOTH threads finish open(),
                    // ensuring the loser cannot simply open after the winner dropped.
                    done.wait();
                    res
                }));
            }

            let mut winners = Vec::new();
            let mut losers = Vec::new();
            for handle in handles {
                match handle.join().unwrap() {
                    Ok(store) => winners.push(store),
                    Err(err) => losers.push(err),
                }
            }

            assert_eq!(
                winners.len(),
                1,
                "round {round}: expected exactly 1 winner (zero split-brain), got {} winners and {} losers",
                winners.len(),
                losers.len()
            );
            assert_eq!(losers.len(), 1);

            // Zero leftover .creating.* temp files in directory.
            for entry in std::fs::read_dir(&round_dir).unwrap() {
                let name = entry.unwrap().file_name().to_string_lossy().into_owned();
                assert!(
                    !name.contains(".creating."),
                    "round {round}: leaked temp file {name}"
                );
            }

            // Owner-only 0o600 permissions on Unix (protects raw Ed25519 carrier_signing_key).
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                let mode = std::fs::metadata(&fresh_path).unwrap().permissions().mode() & 0o777;
                assert_eq!(
                    mode, 0o600,
                    "round {round}: expected 0600 file mode, got {mode:04o}"
                );
            }

            // Commit a write via winner, drop, reopen, and verify durability.
            let winner = winners.pop().unwrap();
            winner.load_or_seed(sample_seed()).unwrap();
            let marker_text = format!("winner-round-{round}");
            let q5 = winner
                .add_qotd("Winner".to_owned(), marker_text.clone())
                .unwrap();
            assert_eq!(q5.id, "q-5");
            drop(winner);

            let reopened = DefaultHomeStore::open(&fresh_path, None).unwrap();
            let snap = reopened.load_or_seed(sample_seed()).unwrap();
            assert_eq!(snap.qotd_quotes.len(), 5);
            assert_eq!(snap.qotd_quotes[4].text, marker_text);
            assert_eq!(reopened.verify_journal().unwrap(), 2);
        }
    }

    #[test]
    fn u64_max_counters_and_plus_sign_ids_never_brick_store_or_duplicate() {
        let dir = tempfile::tempdir().unwrap();

        let make_session_desc = |session_id: String, num: u64| SessionDescriptor {
            session_id,
            app_id: "decks".to_owned(),
            slot_id: Some(format!("slot-{num}")),
            page_id: "workspace".to_owned(),
            status: SessionStatus::Foreground,
            mode: EmbedMode::Embed,
            rect: Rect::new(0, 0, 480, 360),
            focused: false,
            is_pure: true,
            tick_count: 1,
            last_active_at: num,
            escalated: false,
        };
        let make_stream_entry = |id: String| StreamEntry {
            id,
            kind: "chat".to_owned(),
            author: "tester".to_owned(),
            body: "boundary check".to_owned(),
            reply_to: None,
            app_id: None,
            result_kind: None,
            outcome: None,
            app_result: None,
        };

        // 1. upsert_session("sess-live-u64::MAX") fails cleanly without bricking store.
        let p_sess_max = dir.path().join("sess_max.redb");
        {
            let store = DefaultHomeStore::open(&p_sess_max, None).unwrap();
            store.load_or_seed(sample_seed()).unwrap();
            let err = store
                .upsert_session(|num| make_session_desc(format!("sess-live-{}", u64::MAX), num))
                .unwrap_err();
            assert!(matches!(
                err,
                DefaultHomeStoreError::CorruptMeta("next_session_num overflow")
            ));
            let (ok_sess, count) = store
                .upsert_session(|num| make_session_desc(format!("sess-live-{num}"), num))
                .unwrap();
            assert_eq!(ok_sess.session_id, "sess-live-2");
            assert_eq!(count, 2);
        }
        {
            let reopened = DefaultHomeStore::open(&p_sess_max, None).unwrap();
            let snap = reopened.load_or_seed(sample_seed()).unwrap();
            assert_eq!(snap.next_session_num, 3);
            assert_eq!(reopened.verify_journal().unwrap(), 2);
        }

        // 2. Two-step sess-live-(u64::MAX - 1) then auto-alloc: second fails, reopen succeeds.
        let p_two_step = dir.path().join("sess_two_step.redb");
        {
            let store = DefaultHomeStore::open(&p_two_step, None).unwrap();
            store.load_or_seed(sample_seed()).unwrap();
            let (s1, count1) = store
                .upsert_session(|num| make_session_desc(format!("sess-live-{}", u64::MAX - 1), num))
                .unwrap();
            assert_eq!(s1.session_id, format!("sess-live-{}", u64::MAX - 1));
            assert_eq!(count1, 2);

            let err = store
                .upsert_session(|num| make_session_desc(format!("sess-live-{num}"), num))
                .unwrap_err();
            assert!(matches!(
                err,
                DefaultHomeStoreError::CorruptMeta("next_session_num overflow")
            ));
        }
        {
            let reopened = DefaultHomeStore::open(&p_two_step, None).unwrap();
            let snap = reopened.load_or_seed(sample_seed()).unwrap();
            assert_eq!(snap.next_session_num, u64::MAX);
            assert_eq!(snap.sessions.len(), 2);
            assert_eq!(reopened.verify_journal().unwrap(), 2);
        }

        // 3. Plus-sign ID ("sess-live-+18446744073709551615") must NOT advance next_session_num.
        let p_plus = dir.path().join("sess_plus.redb");
        {
            let store = DefaultHomeStore::open(&p_plus, None).unwrap();
            store.load_or_seed(sample_seed()).unwrap();
            let (plus_sess, count) = store
                .upsert_session(|num| make_session_desc(format!("sess-live-+{}", u64::MAX), num))
                .unwrap();
            assert_eq!(plus_sess.session_id, format!("sess-live-+{}", u64::MAX));
            assert_eq!(count, 2);

            let (auto_sess, _) = store
                .upsert_session(|num| make_session_desc(format!("sess-live-{num}"), num))
                .unwrap();
            assert_eq!(auto_sess.session_id, "sess-live-2");
        }
        {
            let reopened = DefaultHomeStore::open(&p_plus, None).unwrap();
            let snap = reopened.load_or_seed(sample_seed()).unwrap();
            assert_eq!(snap.next_session_num, 3);
            assert_eq!(reopened.verify_journal().unwrap(), 3);
        }

        // 4. append_stream_entry("st-u64::MAX") fails cleanly and reopen succeeds.
        let p_stream_max = dir.path().join("stream_max.redb");
        {
            let store = DefaultHomeStore::open(&p_stream_max, None).unwrap();
            store.load_or_seed(sample_seed()).unwrap();
            let err = store
                .append_stream_entry(|_| make_stream_entry(format!("st-{}", u64::MAX)))
                .unwrap_err();
            assert!(matches!(
                err,
                DefaultHomeStoreError::CorruptMeta("next_stream_id overflow")
            ));
            let st5 = store.append_stream_entry(make_stream_entry).unwrap();
            assert_eq!(st5.id, "st-5");
        }
        {
            let reopened = DefaultHomeStore::open(&p_stream_max, None).unwrap();
            let snap = reopened.load_or_seed(sample_seed()).unwrap();
            assert_eq!(snap.next_stream_id, 6);
            assert_eq!(reopened.verify_journal().unwrap(), 2);
        }

        // 5. seed with st-{u64::MAX} fails cleanly and leaves store pristine.
        let p_seed_stream = dir.path().join("seed_stream_max.redb");
        {
            let store = DefaultHomeStore::open(&p_seed_stream, None).unwrap();
            let mut bad_seed = sample_seed();
            bad_seed
                .stream_entries
                .push(make_stream_entry(format!("st-{}", u64::MAX)));
            let err = store.load_or_seed(bad_seed).unwrap_err();
            assert!(matches!(
                err,
                DefaultHomeStoreError::CorruptMeta("next_stream_id overflow")
            ));
            // Store stayed pristine so a valid seed now succeeds.
            let snap = store.load_or_seed(sample_seed()).unwrap();
            assert_eq!(snap.next_stream_id, 5);
            assert_eq!(store.verify_journal().unwrap(), 1);
        }

        // 6. seed with sess-live-{u64::MAX} fails cleanly and leaves store pristine.
        let p_seed_sess = dir.path().join("seed_sess_max.redb");
        {
            let store = DefaultHomeStore::open(&p_seed_sess, None).unwrap();
            let mut bad_seed = sample_seed();
            bad_seed
                .sessions
                .push(make_session_desc(format!("sess-live-{}", u64::MAX), 1));
            let err = store.load_or_seed(bad_seed).unwrap_err();
            assert!(matches!(
                err,
                DefaultHomeStoreError::CorruptMeta("next_session_num overflow")
            ));
            // Store stayed pristine so a valid seed now succeeds.
            let snap = store.load_or_seed(sample_seed()).unwrap();
            assert_eq!(snap.next_session_num, 2);
            assert_eq!(store.verify_journal().unwrap(), 1);
        }

        // 7. seed with q-{u64::MAX} loads cleanly, and add_qotd returns Err without duplicating.
        let p_qotd_max = dir.path().join("qotd_max.redb");
        {
            let store = DefaultHomeStore::open(&p_qotd_max, None).unwrap();
            let mut qotd_seed = sample_seed();
            qotd_seed.qotd_quotes.push(QotdQuote {
                id: format!("q-{}", u64::MAX),
                author: "Boundary".to_owned(),
                text: "At u64::MAX".to_owned(),
            });
            let snap = store.load_or_seed(qotd_seed).unwrap();
            assert_eq!(snap.qotd_quotes.len(), 5);

            let err = store
                .add_qotd("Dup".to_owned(), "Must not collide".to_owned())
                .unwrap_err();
            assert!(matches!(
                err,
                DefaultHomeStoreError::CorruptMeta("qotd_seq overflow")
            ));
        }
        {
            let reopened = DefaultHomeStore::open(&p_qotd_max, None).unwrap();
            let snap = reopened.load_or_seed(sample_seed()).unwrap();
            assert_eq!(snap.qotd_quotes.len(), 5);
            assert_eq!(snap.qotd_quotes[4].id, format!("q-{}", u64::MAX));
            assert_eq!(reopened.verify_journal().unwrap(), 1);
        }
    }

    #[test]
    fn tampered_journal_meta_fails_closed_on_direct_mutators_without_overwriting_tail() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("tampered_journal_meta.redb");

        // Populate store to journal_seq == 7 (seed + 6 mutations).
        let original_head_hash: [u8; 32];
        {
            let store = DefaultHomeStore::open(&db_path, None).unwrap();
            store.load_or_seed(sample_seed()).unwrap();
            store
                .add_qotd("Author".to_owned(), "Quote 5".to_owned())
                .unwrap();
            store
                .append_stream_entry(|id| StreamEntry {
                    id,
                    kind: "chat".to_owned(),
                    author: "alice".to_owned(),
                    body: "msg 5".to_owned(),
                    reply_to: None,
                    app_id: None,
                    result_kind: None,
                    outcome: None,
                    app_result: None,
                })
                .unwrap();
            store
                .upsert_session(|num| SessionDescriptor {
                    session_id: format!("sess-live-{num}"),
                    app_id: "chess".to_owned(),
                    slot_id: Some(format!("slot-{num}")),
                    page_id: "workspace".to_owned(),
                    status: SessionStatus::Foreground,
                    mode: EmbedMode::Embed,
                    rect: Rect::new(0, 0, 480, 360),
                    focused: false,
                    is_pure: true,
                    tick_count: 1,
                    last_active_at: num,
                    escalated: false,
                })
                .unwrap();
            store
                .put_scoped_hash("scope-a", "a.txt", "payload-a")
                .unwrap();
            store.pin_tofu("orig.example:1965", "SHA256:orig").unwrap();
            store.revoke_cap("cap-orig").unwrap();
            assert_eq!(store.verify_journal().unwrap(), 7);
        }

        // Snapshot original journal[3] bytes and original META_JOURNAL_HEAD_HASH.
        let orig_seq3_bytes: Vec<u8>;
        {
            let raw_db = Database::open(&db_path).unwrap();
            let rtxn = raw_db.begin_read().unwrap();
            let journal = rtxn.open_table(DH_JOURNAL).unwrap();
            orig_seq3_bytes = journal.get(3).unwrap().unwrap().value().to_vec();
            let meta = rtxn.open_table(DH_META).unwrap();
            original_head_hash = read_meta_bytes32(&meta, META_JOURNAL_HEAD_HASH)
                .unwrap()
                .unwrap();
        }

        // 1. Downgrade META_JOURNAL_SEQ (7 -> 2) + direct pin_tofu -> Err & journal[3] untouched.
        {
            let raw_db = Database::open(&db_path).unwrap();
            let wtxn = raw_db.begin_write().unwrap();
            {
                let mut meta = wtxn.open_table(DH_META).unwrap();
                write_meta_u64(&mut meta, META_JOURNAL_SEQ, 2).unwrap();
            }
            wtxn.commit().unwrap();
        }
        {
            let store = DefaultHomeStore::open(&db_path, None).unwrap();
            let err = store
                .pin_tofu("attacker.example:1965", "SHA256:evil")
                .unwrap_err();
            assert!(matches!(
                err,
                DefaultHomeStoreError::CorruptMeta("journal metadata disagrees with journal tail")
            ));
        }
        {
            let raw_db = Database::open(&db_path).unwrap();
            let rtxn = raw_db.begin_read().unwrap();
            let journal = rtxn.open_table(DH_JOURNAL).unwrap();
            assert_eq!(journal.len().unwrap(), 7);
            assert_eq!(
                journal.get(3).unwrap().unwrap().value(),
                orig_seq3_bytes.as_slice()
            );
            let pins = rtxn.open_table(DH_TOFU_PINS).unwrap();
            assert!(pins.get("attacker.example:1965").unwrap().is_none());
        }

        // 2. Restore META_JOURNAL_SEQ=7, flip META_JOURNAL_HEAD_HASH + direct revoke_cap -> Err.
        {
            let raw_db = Database::open(&db_path).unwrap();
            let wtxn = raw_db.begin_write().unwrap();
            {
                let mut meta = wtxn.open_table(DH_META).unwrap();
                write_meta_u64(&mut meta, META_JOURNAL_SEQ, 7).unwrap();
                let mut bad_head = original_head_hash;
                bad_head[0] ^= 0xFF;
                meta.insert(META_JOURNAL_HEAD_HASH, bad_head.as_slice())
                    .unwrap();
            }
            wtxn.commit().unwrap();
        }
        {
            let store = DefaultHomeStore::open(&db_path, None).unwrap();
            let err = store.revoke_cap("cap-forged").unwrap_err();
            assert!(matches!(
                err,
                DefaultHomeStoreError::CorruptMeta("journal metadata disagrees with journal tail")
            ));
        }
        {
            let raw_db = Database::open(&db_path).unwrap();
            let rtxn = raw_db.begin_read().unwrap();
            let journal = rtxn.open_table(DH_JOURNAL).unwrap();
            assert_eq!(journal.len().unwrap(), 7);
            let revoked = rtxn.open_table(DH_REVOKED_CAPS).unwrap();
            assert!(revoked.get("cap-forged").unwrap().is_none());
        }

        // 3. Restore head hash, upgrade META_JOURNAL_SEQ (7 -> 10) + direct add_qotd -> Err (no gap!).
        {
            let raw_db = Database::open(&db_path).unwrap();
            let wtxn = raw_db.begin_write().unwrap();
            {
                let mut meta = wtxn.open_table(DH_META).unwrap();
                write_meta_u64(&mut meta, META_JOURNAL_SEQ, 10).unwrap();
                meta.insert(META_JOURNAL_HEAD_HASH, original_head_hash.as_slice())
                    .unwrap();
            }
            wtxn.commit().unwrap();
        }
        {
            let store = DefaultHomeStore::open(&db_path, None).unwrap();
            let err = store
                .add_qotd("Gap".to_owned(), "Must not create seq 11 gap".to_owned())
                .unwrap_err();
            assert!(matches!(
                err,
                DefaultHomeStoreError::CorruptMeta("journal metadata disagrees with journal tail")
            ));
        }
        {
            let raw_db = Database::open(&db_path).unwrap();
            let rtxn = raw_db.begin_read().unwrap();
            let journal = rtxn.open_table(DH_JOURNAL).unwrap();
            assert_eq!(journal.len().unwrap(), 7);
            assert!(journal.get(11).unwrap().is_none());
        }
    }

    #[test]
    fn scoped_alias_overwrite_supersedes_prior_hash_in_both_lexicographic_orders_across_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join(DEFAULT_HOME_STORE_FILE_NAME);

        let h_v1: String;
        let h_v2: String;
        {
            let store = DefaultHomeStore::open(&db_path, None).unwrap();
            store.load_or_seed(sample_seed()).unwrap();

            // Write version-one in both ov and sibling scope-keep to verify cross-scope isolation.
            let (first, _) = store
                .put_scoped_hash("ov", "same.txt", "version-one")
                .unwrap();
            let (keep, _) = store
                .put_scoped_hash("scope-keep", "same.txt", "version-one")
                .unwrap();
            assert_eq!(first, keep);

            // Overwrite same.txt with version-two where h1 < h2 (regression for stale BTreeMap order).
            let (second, _) = store
                .put_scoped_hash("ov", "same.txt", "version-two")
                .unwrap();
            assert!(
                first < second,
                "expected h1 < h2 for regression test ({first} vs {second})"
            );
            h_v1 = first;
            h_v2 = second;

            // Also verify reverse order h1 > h2 (version-two overwritten by version-one).
            let (rev1, _) = store
                .put_scoped_hash("ov-rev", "same.txt", "version-two")
                .unwrap();
            let (rev2, _) = store
                .put_scoped_hash("ov-rev", "same.txt", "version-one")
                .unwrap();
            assert!(
                rev1 > rev2,
                "expected h1 > h2 for reverse-order test ({rev1} vs {rev2})"
            );

            // Idempotent re-write of identical content must retain the entry cleanly.
            let (idem, _) = store
                .put_scoped_hash("ov", "same.txt", "version-two")
                .unwrap();
            assert_eq!(idem, h_v2);

            // Distinct alias in the same scope must remain intact.
            store
                .put_scoped_hash("ov", "other.txt", "unrelated-content")
                .unwrap();
        }

        // Reopen from disk and verify durable state, journal integrity, and blob retention.
        let reopened = DefaultHomeStore::open(&db_path, None).unwrap();
        assert_eq!(reopened.verify_journal().unwrap(), 8);
        let snap = reopened.load_or_seed(sample_seed()).unwrap();

        let ov = &snap.scoped_hashes["ov"];
        let same_entries: Vec<_> = ov.values().filter(|r| r.alias == "same.txt").collect();
        assert_eq!(same_entries.len(), 1);
        assert_eq!(same_entries[0].content, "version-two");
        assert!(!ov.contains_key(&h_v1));
        assert_eq!(ov[&h_v2].content, "version-two");
        assert!(
            ov.values()
                .any(|r| r.alias == "other.txt" && r.content == "unrelated-content")
        );

        let ov_rev = &snap.scoped_hashes["ov-rev"];
        let rev_entries: Vec<_> = ov_rev.values().filter(|r| r.alias == "same.txt").collect();
        assert_eq!(rev_entries.len(), 1);
        assert_eq!(rev_entries[0].content, "version-one");
        assert!(!ov_rev.contains_key(&h_v2));
        assert_eq!(ov_rev[&h_v1].content, "version-one");

        // Sibling scope still retains version-one untouched (#176 isolation).
        let keep = &snap.scoped_hashes["scope-keep"];
        assert_eq!(keep[&h_v1].alias, "same.txt");
        assert_eq!(keep[&h_v1].content, "version-one");
    }

    #[test]
    fn recommendation_edges_persist_across_reopen_and_verify_journal() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join(DEFAULT_HOME_STORE_FILE_NAME);

        {
            let store = DefaultHomeStore::open(&db_path, None).unwrap();
            let initial = store.load_or_seed(sample_seed()).unwrap();
            assert_eq!(initial.recommendation_edges, Vec::new());

            let e1 = store
                .add_recommendation_edge(|version| RecommendationEdge {
                    version,
                    subject_id: Some("doc-root".to_owned()),
                    object_id: "doc-neighbor-1".to_owned(),
                    title: "Neighbor Note".to_owned(),
                    reason: "Co-edited with doc-root".to_owned(),
                    rule_id: "cooccur-v1".to_owned(),
                    signal: "cooccur".to_owned(),
                    author: Some("alice".to_owned()),
                    readable_by: Some(vec!["alice".to_owned(), "bob".to_owned()]),
                    is_public: false,
                    captured_at: "2026-12-02T12:00:00Z".to_owned(),
                    inputs_ref: "inputs:blake3:0123456789abcdef".to_owned(),
                    age_hours: 1,
                    expires_at_ms: None,
                    cohort_k: 12,
                    top1_pct: false,
                    score_millis: 850,
                })
                .unwrap();
            assert_eq!(e1.version, 1);

            let e2 = store
                .add_recommendation_edge(|version| RecommendationEdge {
                    version,
                    subject_id: None,
                    object_id: "doc-public-2".to_owned(),
                    title: "Public Guide".to_owned(),
                    reason: "Referenced in stream".to_owned(),
                    rule_id: "content-v1".to_owned(),
                    signal: "content".to_owned(),
                    author: None,
                    readable_by: None,
                    is_public: true,
                    captured_at: "2026-12-02T12:05:00Z".to_owned(),
                    inputs_ref: "inputs:blake3:fedcba9876543210".to_owned(),
                    age_hours: 0,
                    expires_at_ms: None,
                    cohort_k: 20,
                    top1_pct: false,
                    score_millis: 720,
                })
                .unwrap();
            assert_eq!(e2.version, 2);
        }

        let reopened = DefaultHomeStore::open(&db_path, None).unwrap();
        assert_eq!(reopened.verify_journal().unwrap(), 3);
        let snap = reopened.load_or_seed(sample_seed()).unwrap();
        assert_eq!(snap.recommendation_edges.len(), 2);
        assert_eq!(snap.recommendation_edges[0].version, 1);
        assert_eq!(snap.recommendation_edges[0].object_id, "doc-neighbor-1");
        assert_eq!(snap.recommendation_edges[1].version, 2);
        assert_eq!(snap.recommendation_edges[1].object_id, "doc-public-2");
    }

    #[test]
    fn route_state_save_load_delete_persists_across_reopen_and_verifies_journal() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join(DEFAULT_HOME_STORE_FILE_NAME);

        {
            let store = DefaultHomeStore::open(&db_path, None).unwrap();
            let initial = store.load_or_seed(sample_seed()).unwrap();
            assert!(initial.route_states.is_empty());

            store.save_route_state("knowledge", br#"{"v":1}"#).unwrap();
            store.save_route_state("knowledge", br#"{"v":2}"#).unwrap();
            store
                .save_route_state("layout_caps", br#"{"presets":{"a":"b"}}"#)
                .unwrap();
            assert!(store.delete_route_state("layout_caps").unwrap());
            // Deleting a missing namespace must be a no-op without mutating the journal.
            assert!(!store.delete_route_state("missing_ns").unwrap());
            assert_eq!(store.verify_journal().unwrap(), 5);
        }

        let reopened = DefaultHomeStore::open(&db_path, None).unwrap();
        assert_eq!(
            reopened.load_route_state("knowledge").unwrap(),
            Some(br#"{"v":2}"#.to_vec())
        );
        assert_eq!(reopened.load_route_state("layout_caps").unwrap(), None);
        let all = reopened.load_all_route_states().unwrap();
        let snap = reopened.load_or_seed(sample_seed()).unwrap();
        assert_eq!(all, snap.route_states);
        assert_eq!(snap.route_states.len(), 1);
        assert_eq!(reopened.verify_journal().unwrap(), 5);
    }

    #[test]
    fn route_state_tampered_bytes_fail_closed_with_corrupt_blob() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join(DEFAULT_HOME_STORE_FILE_NAME);

        {
            let store = DefaultHomeStore::open(&db_path, None).unwrap();
            let _ = store.load_or_seed(sample_seed()).unwrap();
            store
                .save_route_state("talk_collab", br#"{"ok":true}"#)
                .unwrap();
        }

        // Tamper 1 payload byte directly via raw redb.
        {
            let raw_db = Database::open(&db_path).unwrap();
            let wtxn = raw_db.begin_write().unwrap();
            {
                let mut table = wtxn.open_table(DH_ROUTE_STATE).unwrap();
                let mut tampered = table.get("talk_collab").unwrap().unwrap().value().to_vec();
                let last = tampered.len() - 1;
                tampered[last] ^= 0xFF;
                table.insert("talk_collab", tampered.as_slice()).unwrap();
            }
            wtxn.commit().unwrap();
        }

        let reopened = DefaultHomeStore::open(&db_path, None).unwrap();
        let load_err = reopened.load_route_state("talk_collab").unwrap_err();
        assert!(
            matches!(load_err, DefaultHomeStoreError::CorruptBlob { .. }),
            "expected CorruptBlob from load_route_state, got {load_err:?}"
        );
        let snap_err = reopened.load_or_seed(sample_seed()).unwrap_err();
        assert!(
            matches!(snap_err, DefaultHomeStoreError::CorruptBlob { .. }),
            "expected CorruptBlob from load_or_seed, got {snap_err:?}"
        );
    }

    #[test]
    fn route_state_in_memory_and_empty_namespace_rejection() {
        let store = DefaultHomeStore::in_memory(None).unwrap();
        let _ = store.load_or_seed(sample_seed()).unwrap();
        let err = store.save_route_state("   ", b"{}").unwrap_err();
        assert!(matches!(err, DefaultHomeStoreError::CorruptMeta(_)));
        let del_err = store.delete_route_state("").unwrap_err();
        assert!(matches!(del_err, DefaultHomeStoreError::CorruptMeta(_)));

        store
            .save_route_state("d5_graph", br#"{"objects":[]}"#)
            .unwrap();
        assert_eq!(
            store.load_route_state("d5_graph").unwrap(),
            Some(br#"{"objects":[]}"#.to_vec())
        );
        assert!(store.delete_route_state("d5_graph").unwrap());
        assert_eq!(store.load_route_state("d5_graph").unwrap(), None);
        assert_eq!(store.verify_journal().unwrap(), 3);
    }

    #[test]
    fn route_state_legacy_db_upgrades_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join(DEFAULT_HOME_STORE_FILE_NAME);

        // 1. Create a real schema-v1 database with seeded QOTD, stream, and journal rows.
        let expected_qotd_len;
        let expected_stream_len;
        let expected_journal_seq;
        {
            let store = DefaultHomeStore::open(&db_path, None).unwrap();
            let initial = store.load_or_seed(sample_seed()).unwrap();
            let q = store
                .add_qotd(
                    "Legacy Author".to_owned(),
                    "Pre-C5-R2 persisted quote.".to_owned(),
                )
                .unwrap();
            assert_eq!(q.author, "Legacy Author");
            let entry = store
                .append_stream_entry(|id| StreamEntry {
                    id,
                    kind: "chat".to_owned(),
                    author: "legacy-user".to_owned(),
                    body: "Pre-C5-R2 stream entry".to_owned(),
                    reply_to: None,
                    app_id: None,
                    result_kind: None,
                    outcome: None,
                    app_result: None,
                })
                .unwrap();
            assert_eq!(entry.author, "legacy-user");
            expected_qotd_len = initial.qotd_quotes.len() + 1;
            expected_stream_len = initial.stream_entries.len() + 1;
            expected_journal_seq = store.verify_journal().unwrap();
            assert_eq!(expected_journal_seq, 3);
        }

        // 2. Remove `dh_route_state_v1` via raw redb so the file on disk matches a genuine
        //    pre-C5-R2 schema-v1 `.default-home.redb` containing ONLY the 10 prior v1 tables.
        {
            let raw_db = Database::open(&db_path).unwrap();
            let wtxn = raw_db.begin_write().unwrap();
            assert!(wtxn.delete_table(DH_ROUTE_STATE).unwrap());
            wtxn.commit().unwrap();

            let rtxn = raw_db.begin_read().unwrap();
            assert!(matches!(
                rtxn.open_table(DH_ROUTE_STATE),
                Err(redb::TableError::TableDoesNotExist(_))
            ));
            assert!(rtxn.open_table(DH_META).is_ok());
            assert!(rtxn.open_table(DH_RECO_EDGES).is_ok());
        }

        // 3. Open the legacy DB with `DefaultHomeStore::open`: must perform additive upgrade
        //    without mutating `dh_journal_v1`, preserve all prior rows, and accept route-state writes.
        {
            let upgraded = DefaultHomeStore::open(&db_path, None).unwrap();
            assert_eq!(upgraded.verify_journal().unwrap(), expected_journal_seq);
            let snap = upgraded.load_or_seed(sample_seed()).unwrap();
            assert_eq!(snap.qotd_quotes.len(), expected_qotd_len);
            assert_eq!(
                snap.qotd_quotes.last().map(|q| q.author.as_str()),
                Some("Legacy Author")
            );
            assert_eq!(snap.stream_entries.len(), expected_stream_len);
            assert_eq!(
                snap.stream_entries.last().map(|e| e.body.as_str()),
                Some("Pre-C5-R2 stream entry")
            );
            assert!(snap.route_states.is_empty());
            assert!(upgraded.load_all_route_states().unwrap().is_empty());

            upgraded
                .save_route_state("knowledge", br#"{"upgraded":true,"count":42}"#)
                .unwrap();
            assert_eq!(upgraded.verify_journal().unwrap(), expected_journal_seq + 1);
        }

        // 4. Reopen and confirm upgraded route-state + pre-existing rows + journal all verify cleanly.
        let reopened = DefaultHomeStore::open(&db_path, None).unwrap();
        assert_eq!(reopened.verify_journal().unwrap(), expected_journal_seq + 1);
        assert_eq!(
            reopened.load_route_state("knowledge").unwrap(),
            Some(br#"{"upgraded":true,"count":42}"#.to_vec())
        );
        let snap = reopened.load_or_seed(sample_seed()).unwrap();
        assert_eq!(snap.qotd_quotes.len(), expected_qotd_len);
        assert_eq!(snap.stream_entries.len(), expected_stream_len);
        assert_eq!(snap.route_states.len(), 1);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use super::*;
    use proptest::prelude::*;
    use tempfile::tempdir;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn route_state_envelope_round_trips_and_detects_truncation_or_tamper(
            payload in prop::collection::vec(any::<u8>(), 0..=2048),
            short_len in 0_usize..32_usize,
            flip_idx in any::<usize>(),
        ) {
            let (_digest, encoded) = encode_route_state_envelope(&payload);
            let decoded = decode_verified_route_state_envelope(&encoded).unwrap();
            prop_assert_eq!(decoded, payload.clone());

            let truncated = &encoded[..short_len.min(encoded.len())];
            prop_assert!(matches!(
                decode_verified_route_state_envelope(truncated),
                Err(DefaultHomeStoreError::CorruptMeta(_))
            ));

            let mut tampered = encoded;
            let idx = flip_idx % tampered.len();
            tampered[idx] ^= 0x01;
            prop_assert!(
                matches!(
                    decode_verified_route_state_envelope(&tampered),
                    Err(DefaultHomeStoreError::CorruptBlob { .. })
                ),
                "expected CorruptBlob"
            );
        }

        #[test]
        fn route_state_persists_across_reopen_and_verifies_journal(
            route in "[a-z][a-z0-9_-]{0,24}",
            payload in prop::collection::vec(any::<u8>(), 0..=1024),
        ) {
            let dir = tempdir().unwrap();
            let db_path = dir.path().join("dh-proptest.redb");
            let expected_seq = {
                let store = DefaultHomeStore::open(&db_path, None).unwrap();
                store
                    .load_or_seed(DefaultHomeSnapshot {
                        qotd_quotes: Vec::new(),
                        stream_entries: Vec::new(),
                        next_stream_id: 1,
                        sessions: Vec::new(),
                        next_session_num: 1,
                        scoped_hashes: BTreeMap::new(),
                        carrier_signing_key_bytes: [0; 32],
                        tofu_pins: BTreeMap::new(),
                        revoked_caps: BTreeSet::new(),
                        recommendation_edges: Vec::new(),
                        route_states: BTreeMap::new(),
                        journal_seq: 0,
                        journal_head_hash: [0; 32],
                    })
                    .unwrap();
                store.save_route_state(&route, &payload).unwrap();
                prop_assert_eq!(store.load_route_state(&route).unwrap(), Some(payload.clone()));
                store.verify_journal().unwrap()
            };
            let reopened = DefaultHomeStore::open(&db_path, None).unwrap();
            prop_assert_eq!(reopened.load_route_state(&route).unwrap(), Some(payload));
            prop_assert_eq!(reopened.verify_journal().unwrap(), expected_seq);
        }
    }
}
