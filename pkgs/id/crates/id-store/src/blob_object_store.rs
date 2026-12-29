//! Persistent `redb` store for `id.blob/v1` graph objects, typed lineage,
//! verified payload deduplication, and GC reachability root export (`IDEA-0450`).
//!
//! Supports metadata-only version traversal ([`BlobObjectStore::put_metadata`],
//! [`BlobObjectStore::heads_of`]) without ever ingesting binary payload bytes,
//! as well as verified BLAKE3 payload storage ([`BlobObjectStore::put_with_bytes`],
//! [`BlobObjectStore::get_verified_bytes`]) and an async bridge to
//! [`ContentStore::ingest`].

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::ops::Bound;
use std::path::Path;

use id_core::content_id::raw_content_id;
use id_core::graph::blob_object::{
    BlobLineageEdge, BlobLineageGraph, BlobLineageKind, BlobObjectError, LogicalBlobId,
    OpenedBlobObject, open_blob_object,
};
use id_core::graph::version::HeadView;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use id_core::signed_envelope::{Envelope, EnvelopeError, EnvelopeId};
use id_core::tuple::{TupleEncoder, TupleValue, decode as decode_tuple};
use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};
use thiserror::Error;

use crate::blob_migration::{
    BlobMigrationStore, decode_active_migration_pin_for_gc, source_pin_reason, target_pin_reason,
};
use crate::content_store::{BlobBackend, ContentStore, ContentStoreError};
use crate::graph_gc::{
    BlobGcDeletionOutcome, BlobGcError, BlobGcInventoryEntry, BlobGcPin, BlobGcStorage,
    BlobGcSweepPlan, BlobGcSweepReport, BlobObjectId, PartitionGcBarrier, PinHoldReason,
    execute_blob_gc_sweep, execute_planned_blob_gc_sweep, plan_blob_gc_sweep,
};

/// Schema version stored in `blob_meta_v1`.
pub const BLOB_STORE_SCHEMA_VERSION: u64 = 1;

const BLOB_META: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("blob_meta_v1");
pub(crate) const BLOB_OBJECTS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("blob_objects_v1");
pub(crate) const BLOB_BY_CONTENT: TableDefinition<'static, &'static [u8], ()> =
    TableDefinition::new("blob_by_content_v1");
pub(crate) const BLOB_BY_LOGICAL: TableDefinition<'static, &'static [u8], ()> =
    TableDefinition::new("blob_by_logical_v1");
pub(crate) const BLOB_LINEAGE: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("blob_lineage_v1");
pub(crate) const BLOB_PAYLOADS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("blob_payloads_v1");
pub(crate) const BLOB_PINS: TableDefinition<'static, &'static [u8], &'static str> =
    TableDefinition::new("blob_pins_v1");
pub(crate) const BLOB_MIGRATIONS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("blob_migrations_v1");
pub(crate) const BLOB_MIGRATION_STAGED: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("blob_migration_staged_v1");
pub(crate) const BLOB_MIGRATION_PINS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("blob_migration_pins_v1");

const META_SCHEMA_KEY: &str = "schema_version";

/// Outcome of inserting a signed blob metadata envelope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PutOutcome {
    /// Envelope was newly persisted.
    Inserted,
    /// Identical envelope was already present (idempotent).
    AlreadyPresent,
}

/// Outcome of storing both metadata and verified payload bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PutBlobOutcome {
    /// Whether the metadata envelope was newly inserted or already present.
    pub metadata: PutOutcome,
    /// True iff the payload bytes were newly written (false on deduplication hit).
    pub newly_stored_bytes: bool,
}

/// Metadata summary of a persisted `id.blob/v1` object returned by [`BlobObjectStore::list_objects`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoredBlobEntry {
    /// Signed envelope identifier.
    pub envelope_id: EnvelopeId,
    /// Logical blob identifier.
    pub logical_id: LogicalBlobId,
    /// External payload `raw-blake3-256` content identifier.
    pub content_id: ContentId,
    /// Declared payload byte length.
    pub byte_len: u64,
    /// Whether the payload bytes are currently persisted in `blob_payloads_v1`.
    pub has_payload: bool,
}

/// One persisted content pin row returned by [`BlobObjectStore::list_pins`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredContentPin {
    /// Pinned `raw-blake3-256` content identifier.
    pub content_id: ContentId,
    /// Retention pin reason label.
    pub reason: String,
}

/// Outcome of atomically deleting an unpinned blob via [`BlobObjectStore::delete_unpinned_blob`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeleteBlobOutcome {
    /// Whether the blob envelope existed and was removed.
    pub object_removed: bool,
    /// Whether the underlying payload bytes were removed (false when shared by another blob).
    pub payload_removed: bool,
    /// Exact payload bytes reclaimed from `blob_payloads_v1`.
    pub reclaimed_payload_bytes: u64,
    /// Number of touching `blob_lineage_v1` edges removed to keep graph consistency.
    pub lineage_edges_removed: usize,
}

/// Error returned by [`BlobObjectStore`].
#[derive(Debug, Error)]
pub enum BlobObjectStoreError {
    /// Underlying `redb` storage error.
    #[error("blob object store storage error: {0}")]
    Storage(String),
    /// Blob contract validation or lineage rule failed.
    #[error("blob object error: {0}")]
    Blob(#[from] BlobObjectError),
    /// Signed envelope decode/verification error.
    #[error("blob envelope error: {0}")]
    Envelope(#[from] EnvelopeError),
    /// Stored `redb` payload bytes failed BLAKE3 verification on read.
    #[error("corrupt payload bytes for content_id {content_id:?}")]
    CorruptPayload {
        /// Content ID whose stored bytes failed verification.
        content_id: ContentId,
    },
    /// Conflicting envelope bytes already stored under the same ID.
    #[error("conflicting envelope bytes stored for {0:?}")]
    Conflict(EnvelopeId),
    /// Unsupported on-disk schema version.
    #[error("unsupported blob object store schema version {0}")]
    UnsupportedSchema(u64),
    /// Invalid, empty, or reserved-prefix pin reason.
    #[error("pin reason must be 1..=256 non-blank bytes and not start with `migration:`")]
    InvalidPinReason,
    /// Refused to delete a blob protected by an active explicit or migration pin.
    #[error("blob {envelope_id:?} (content {content_id:?}) is pinned: {reason}")]
    BlobPinned {
        /// Protected blob envelope ID.
        envelope_id: EnvelopeId,
        /// Protected payload content ID.
        content_id: ContentId,
        /// Reason holding the pin.
        reason: String,
    },
    /// Refused to delete an orphan payload protected by an active pin.
    #[error("content {content_id:?} is pinned: {reason}")]
    ContentPinned {
        /// Protected content ID.
        content_id: ContentId,
        /// Reason holding the pin.
        reason: String,
    },
    /// On-disk migration pin table contained corrupt canonical CBOR.
    #[error("corrupt migration state in blob store: {0}")]
    CorruptMigrationState(String),
    /// Downstream `ContentStore` error during async ingest.
    #[error("content store ingest error: {0}")]
    ContentStore(#[from] ContentStoreError),
}

fn storage_err(err: impl fmt::Display) -> BlobObjectStoreError {
    BlobObjectStoreError::Storage(err.to_string())
}

/// Persistent `redb`-backed store for `id.blob/v1` objects, lineage edges,
/// verified deduplicated payloads, and GC retention pins.
pub struct BlobObjectStore {
    db: Database,
}

impl fmt::Debug for BlobObjectStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BlobObjectStore").finish_non_exhaustive()
    }
}

impl BlobObjectStore {
    /// Open or create a [`BlobObjectStore`] at `path`, initializing tables and
    /// verifying schema version compatibility.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, BlobObjectStoreError> {
        let db = Database::create(path).map_err(storage_err)?;
        let txn = db.begin_write().map_err(storage_err)?;
        {
            let mut meta = txn.open_table(BLOB_META).map_err(storage_err)?;
            let existing = meta
                .get(META_SCHEMA_KEY)
                .map_err(storage_err)?
                .map(|g| g.value().to_vec());
            match existing {
                None => {
                    meta.insert(
                        META_SCHEMA_KEY,
                        BLOB_STORE_SCHEMA_VERSION.to_be_bytes().as_slice(),
                    )
                    .map_err(storage_err)?;
                }
                Some(bytes) => {
                    let arr = <[u8; 8]>::try_from(bytes.as_slice())
                        .map_err(|_err| BlobObjectStoreError::UnsupportedSchema(0))?;
                    let version = u64::from_be_bytes(arr);
                    if version != BLOB_STORE_SCHEMA_VERSION {
                        return Err(BlobObjectStoreError::UnsupportedSchema(version));
                    }
                }
            }
            let _ = txn.open_table(BLOB_OBJECTS).map_err(storage_err)?;
            let _ = txn.open_table(BLOB_BY_CONTENT).map_err(storage_err)?;
            let _ = txn.open_table(BLOB_BY_LOGICAL).map_err(storage_err)?;
            let _ = txn.open_table(BLOB_LINEAGE).map_err(storage_err)?;
            let _ = txn.open_table(BLOB_PAYLOADS).map_err(storage_err)?;
            let _ = txn.open_table(BLOB_PINS).map_err(storage_err)?;
            let _ = txn.open_table(BLOB_MIGRATIONS).map_err(storage_err)?;
            let _ = txn.open_table(BLOB_MIGRATION_STAGED).map_err(storage_err)?;
            let _ = txn.open_table(BLOB_MIGRATION_PINS).map_err(storage_err)?;
        }
        txn.commit().map_err(storage_err)?;
        Ok(Self { db })
    }

    /// Access the ACID [`BlobMigrationStore`] sharing this `redb::Database`.
    #[must_use]
    pub const fn migrations(&self) -> BlobMigrationStore<'_> {
        BlobMigrationStore::new(self)
    }

    /// Persist a verified [`OpenedBlobObject`] metadata envelope without
    /// requiring or ingesting payload bytes.
    pub fn put_metadata(
        &self,
        opened: &OpenedBlobObject,
    ) -> Result<PutOutcome, BlobObjectStoreError> {
        // Re-verify canonical envelope bytes before persisting.
        let env_bytes = opened.envelope.canonical_bytes()?;
        let verified =
            open_blob_object(Envelope::decode(&env_bytes)?, &ProfileDispatch::default())?;
        if verified.id != opened.id {
            return Err(BlobObjectStoreError::Conflict(opened.id));
        }

        let id_bytes = verified.id.content_id().digest();
        let content_bytes = verified.blob.content_id.digest();
        let logical_bytes = verified.blob.logical_id.as_bytes();

        let txn = self.db.begin_write().map_err(storage_err)?;
        let outcome = {
            let mut objects = txn.open_table(BLOB_OBJECTS).map_err(storage_err)?;
            if let Some(existing) = objects.get(id_bytes.as_slice()).map_err(storage_err)? {
                if existing.value() != env_bytes.as_slice() {
                    return Err(BlobObjectStoreError::Conflict(verified.id));
                }
                PutOutcome::AlreadyPresent
            } else {
                objects
                    .insert(id_bytes.as_slice(), env_bytes.as_slice())
                    .map_err(storage_err)?;
                let mut by_content = txn.open_table(BLOB_BY_CONTENT).map_err(storage_err)?;
                let ck = TupleEncoder::new()
                    .bytes(content_bytes)
                    .bytes(id_bytes)
                    .build();
                by_content.insert(ck.as_slice(), ()).map_err(storage_err)?;

                let mut by_logical = txn.open_table(BLOB_BY_LOGICAL).map_err(storage_err)?;
                let lk = TupleEncoder::new()
                    .bytes(logical_bytes)
                    .bytes(id_bytes)
                    .build();
                by_logical.insert(lk.as_slice(), ()).map_err(storage_err)?;
                PutOutcome::Inserted
            }
        };
        txn.commit().map_err(storage_err)?;
        Ok(outcome)
    }

    /// Persist a verified [`OpenedBlobObject`] alongside its raw payload bytes
    /// after verifying exact `byte_len` and `raw-blake3-256` digest.
    ///
    /// Deduplicates identical payload bytes in `blob_payloads_v1`, reporting
    /// `newly_stored_bytes = false` when those bytes were already stored.
    pub fn put_with_bytes(
        &self,
        opened: &OpenedBlobObject,
        bytes: &[u8],
    ) -> Result<PutBlobOutcome, BlobObjectStoreError> {
        opened.blob.verify_bytes(bytes)?;
        let env_bytes = opened.envelope.canonical_bytes()?;
        let verified =
            open_blob_object(Envelope::decode(&env_bytes)?, &ProfileDispatch::default())?;
        if verified.id != opened.id {
            return Err(BlobObjectStoreError::Conflict(opened.id));
        }

        let id_bytes = verified.id.content_id().digest();
        let content_bytes = verified.blob.content_id.digest();
        let logical_bytes = verified.blob.logical_id.as_bytes();

        let txn = self.db.begin_write().map_err(storage_err)?;
        let (metadata, newly_stored_bytes) = {
            let mut objects = txn.open_table(BLOB_OBJECTS).map_err(storage_err)?;
            let meta_outcome =
                if let Some(existing) = objects.get(id_bytes.as_slice()).map_err(storage_err)? {
                    if existing.value() != env_bytes.as_slice() {
                        return Err(BlobObjectStoreError::Conflict(verified.id));
                    }
                    PutOutcome::AlreadyPresent
                } else {
                    objects
                        .insert(id_bytes.as_slice(), env_bytes.as_slice())
                        .map_err(storage_err)?;
                    let mut by_content = txn.open_table(BLOB_BY_CONTENT).map_err(storage_err)?;
                    let ck = TupleEncoder::new()
                        .bytes(content_bytes)
                        .bytes(id_bytes)
                        .build();
                    by_content.insert(ck.as_slice(), ()).map_err(storage_err)?;

                    let mut by_logical = txn.open_table(BLOB_BY_LOGICAL).map_err(storage_err)?;
                    let lk = TupleEncoder::new()
                        .bytes(logical_bytes)
                        .bytes(id_bytes)
                        .build();
                    by_logical.insert(lk.as_slice(), ()).map_err(storage_err)?;
                    PutOutcome::Inserted
                };

            let mut payloads = txn.open_table(BLOB_PAYLOADS).map_err(storage_err)?;
            let newly_stored = if payloads
                .get(content_bytes.as_slice())
                .map_err(storage_err)?
                .is_some()
            {
                false
            } else {
                payloads
                    .insert(content_bytes.as_slice(), bytes)
                    .map_err(storage_err)?;
                true
            };
            (meta_outcome, newly_stored)
        };
        txn.commit().map_err(storage_err)?;
        Ok(PutBlobOutcome {
            metadata,
            newly_stored_bytes,
        })
    }

    /// Retrieve and re-verify a stored [`OpenedBlobObject`] by its [`EnvelopeId`].
    pub fn get_object(
        &self,
        id: &EnvelopeId,
    ) -> Result<Option<OpenedBlobObject>, BlobObjectStoreError> {
        let read = self.db.begin_read().map_err(storage_err)?;
        let objects = read.open_table(BLOB_OBJECTS).map_err(storage_err)?;
        let Some(guard) = objects
            .get(id.content_id().digest().as_slice())
            .map_err(storage_err)?
        else {
            return Ok(None);
        };
        let env = Envelope::decode(guard.value())?;
        let opened = open_blob_object(env, &ProfileDispatch::default())?;
        if opened.id != *id {
            return Err(BlobObjectStoreError::Conflict(*id));
        }
        Ok(Some(opened))
    }

    /// Retrieve stored payload bytes for `content_id`, re-verifying the
    /// `raw-blake3-256` digest on every read and failing closed with
    /// [`BlobObjectStoreError::CorruptPayload`] if tampered.
    pub fn get_verified_bytes(
        &self,
        content_id: &ContentId,
    ) -> Result<Option<Vec<u8>>, BlobObjectStoreError> {
        if content_id.profile() != HashProfile::RawBlake3_256 {
            return Err(BlobObjectError::UnsupportedHashProfile(content_id.profile()).into());
        }
        let read = self.db.begin_read().map_err(storage_err)?;
        let payloads = read.open_table(BLOB_PAYLOADS).map_err(storage_err)?;
        let Some(guard) = payloads
            .get(content_id.digest().as_slice())
            .map_err(storage_err)?
        else {
            return Ok(None);
        };
        let bytes = guard.value().to_vec();
        if raw_content_id(&bytes) != *content_id {
            return Err(BlobObjectStoreError::CorruptPayload {
                content_id: *content_id,
            });
        }
        Ok(Some(bytes))
    }

    /// Validate and atomically persist a typed [`BlobLineageEdge`].
    ///
    /// Reconstructs the current [`BlobLineageGraph`] to enforce acyclicity,
    /// `logical_id`/media compatibility, and `id/thumbnail-of` ceiling and
    /// inherited-authority invariants before committing.
    pub fn add_lineage(&self, edge: BlobLineageEdge) -> Result<(), BlobObjectStoreError> {
        let edge_bytes = edge.to_cbor_bytes()?;
        let edge_hash = *blake3::hash(&edge_bytes).as_bytes();
        let txn = self.db.begin_write().map_err(storage_err)?;
        {
            let mut graph = Self::load_graph_from_write(&txn)?;
            graph.add_edge(edge)?;
            let mut lineage = txn.open_table(BLOB_LINEAGE).map_err(storage_err)?;
            lineage
                .insert(edge_hash.as_slice(), edge_bytes.as_slice())
                .map_err(storage_err)?;
        }
        txn.commit().map_err(storage_err)?;
        Ok(())
    }

    /// List all persisted version envelope IDs for `logical_id` in deterministic order.
    pub fn versions_of(
        &self,
        logical_id: &LogicalBlobId,
    ) -> Result<Vec<EnvelopeId>, BlobObjectStoreError> {
        let read = self.db.begin_read().map_err(storage_err)?;
        let by_logical = read.open_table(BLOB_BY_LOGICAL).map_err(storage_err)?;
        let prefix = TupleEncoder::new().bytes(logical_id.as_bytes()).build();
        let mut out = Vec::new();
        for entry in by_logical
            .range((Bound::Included(prefix.as_slice()), Bound::Unbounded))
            .map_err(storage_err)?
        {
            let (k, _) = entry.map_err(storage_err)?;
            let key_bytes = k.value();
            if !key_bytes.starts_with(&prefix) {
                break;
            }
            let decoded = decode_tuple(key_bytes).map_err(storage_err)?;
            if let Some(TupleValue::Bytes(id_bytes)) = decoded.get(1)
                && let Ok(digest) = <[u8; DIGEST_BYTES]>::try_from(id_bytes.as_slice())
            {
                out.push(EnvelopeId::from_content_id(ContentId::new(
                    HashProfile::RawBlake3_256,
                    digest,
                )));
            }
        }
        Ok(out)
    }

    /// Compute the [`HeadView`] of `logical_id` from persisted `id/succeeds` edges.
    pub fn heads_of(
        &self,
        logical_id: &LogicalBlobId,
        owner_selection: Option<&EnvelopeId>,
    ) -> Result<HeadView, BlobObjectStoreError> {
        let graph = self.load_graph()?;
        Ok(graph.head_view(*logical_id, owner_selection))
    }

    /// Return all `id/derives-from` edges targeting `source`.
    pub fn derivatives_of(
        &self,
        source: &EnvelopeId,
    ) -> Result<Vec<BlobLineageEdge>, BlobObjectStoreError> {
        Ok(self.load_graph()?.derivatives_of(source))
    }

    /// Return all `id/thumbnail-of` edges targeting `source`.
    pub fn thumbnails_of(
        &self,
        source: &EnvelopeId,
    ) -> Result<Vec<BlobLineageEdge>, BlobObjectStoreError> {
        Ok(self.load_graph()?.thumbnails_of(source))
    }

    /// Return all `id/caption-for` edges targeting `source`.
    pub fn captions_of(
        &self,
        source: &EnvelopeId,
    ) -> Result<Vec<BlobLineageEdge>, BlobObjectStoreError> {
        Ok(self.load_graph()?.captions_of(source))
    }

    /// Pin a `content_id` with a retention reason (e.g. active upload intent
    /// or retention lease) so it is exported in [`Self::reachable_content_ids`].
    ///
    /// The `migration:` reason prefix is reserved for internal
    /// [`BlobMigrationStore`] pins and is rejected with
    /// [`BlobObjectStoreError::InvalidPinReason`].
    pub fn pin_content(
        &self,
        content_id: &ContentId,
        reason: &str,
    ) -> Result<(), BlobObjectStoreError> {
        if content_id.profile() != HashProfile::RawBlake3_256 {
            return Err(BlobObjectError::UnsupportedHashProfile(content_id.profile()).into());
        }
        if reason.trim().is_empty() || reason.len() > 256 || reason.starts_with("migration:") {
            return Err(BlobObjectStoreError::InvalidPinReason);
        }
        let key = TupleEncoder::new()
            .bytes(content_id.digest())
            .string(reason)
            .build();
        let txn = self.db.begin_write().map_err(storage_err)?;
        {
            let mut pins = txn.open_table(BLOB_PINS).map_err(storage_err)?;
            pins.insert(key.as_slice(), reason).map_err(storage_err)?;
        }
        txn.commit().map_err(storage_err)?;
        Ok(())
    }

    /// Remove a retention pin `(content_id, reason)`. Returns `true` if the pin
    /// existed and was removed.
    ///
    /// Rejects reserved `migration:` reasons with
    /// [`BlobObjectStoreError::InvalidPinReason`].
    pub fn unpin_content(
        &self,
        content_id: &ContentId,
        reason: &str,
    ) -> Result<bool, BlobObjectStoreError> {
        if content_id.profile() != HashProfile::RawBlake3_256 {
            return Err(BlobObjectError::UnsupportedHashProfile(content_id.profile()).into());
        }
        if reason.starts_with("migration:") {
            return Err(BlobObjectStoreError::InvalidPinReason);
        }
        let key = TupleEncoder::new()
            .bytes(content_id.digest())
            .string(reason)
            .build();
        let txn = self.db.begin_write().map_err(storage_err)?;
        let removed = {
            let mut pins = txn.open_table(BLOB_PINS).map_err(storage_err)?;
            pins.remove(key.as_slice()).map_err(storage_err)?.is_some()
        };
        txn.commit().map_err(storage_err)?;
        Ok(removed)
    }

    /// Export the complete GC reachability root set of 32-byte `raw-blake3-256`
    /// content digests referenced by live `BlobObjectV1` records or active pins.
    pub fn reachable_content_ids(
        &self,
    ) -> Result<BTreeSet<[u8; DIGEST_BYTES]>, BlobObjectStoreError> {
        let read = self.db.begin_read().map_err(storage_err)?;
        let mut roots = BTreeSet::new();

        let by_content = read.open_table(BLOB_BY_CONTENT).map_err(storage_err)?;
        for entry in by_content.iter().map_err(storage_err)? {
            let (k, _) = entry.map_err(storage_err)?;
            let decoded = decode_tuple(k.value()).map_err(storage_err)?;
            if let Some(TupleValue::Bytes(c)) = decoded.first()
                && let Ok(digest) = <[u8; DIGEST_BYTES]>::try_from(c.as_slice())
            {
                roots.insert(digest);
            }
        }

        let pins = read.open_table(BLOB_PINS).map_err(storage_err)?;
        for entry in pins.iter().map_err(storage_err)? {
            let (k, _) = entry.map_err(storage_err)?;
            let decoded = decode_tuple(k.value()).map_err(storage_err)?;
            if let Some(TupleValue::Bytes(c)) = decoded.first()
                && let Ok(digest) = <[u8; DIGEST_BYTES]>::try_from(c.as_slice())
            {
                roots.insert(digest);
            }
        }

        let mig_pins = read.open_table(BLOB_MIGRATION_PINS).map_err(storage_err)?;
        for entry in mig_pins.iter().map_err(storage_err)? {
            let (k, v) = entry.map_err(storage_err)?;
            let pin = decode_active_migration_pin_for_gc(k.value(), v.value())?;
            roots.insert(*pin.source_content_id.digest());
            if let Some(tcid) = pin.target_content_id {
                roots.insert(*tcid.digest());
            }
        }
        Ok(roots)
    }

    /// Snapshot all stored `id.blob/v1` metadata envelopes in canonical
    /// `EnvelopeId` digest order alongside payload presence.
    pub fn list_objects(&self) -> Result<Vec<StoredBlobEntry>, BlobObjectStoreError> {
        let read = self.db.begin_read().map_err(storage_err)?;
        let objects = read.open_table(BLOB_OBJECTS).map_err(storage_err)?;
        let payloads = read.open_table(BLOB_PAYLOADS).map_err(storage_err)?;
        let dispatch = ProfileDispatch::default();
        let mut out = Vec::new();
        for entry in objects.iter().map_err(storage_err)? {
            let (_, v) = entry.map_err(storage_err)?;
            let opened = open_blob_object(Envelope::decode(v.value())?, &dispatch)?;
            let has_payload = payloads
                .get(opened.blob.content_id.digest().as_slice())
                .map_err(storage_err)?
                .is_some();
            out.push(StoredBlobEntry {
                envelope_id: opened.id,
                logical_id: opened.blob.logical_id,
                content_id: opened.blob.content_id,
                byte_len: opened.blob.byte_len,
                has_payload,
            });
        }
        Ok(out)
    }

    /// List all stored `(ContentId, byte_len)` rows in `blob_payloads_v1`.
    pub fn list_payload_entries(&self) -> Result<Vec<(ContentId, u64)>, BlobObjectStoreError> {
        let read = self.db.begin_read().map_err(storage_err)?;
        let payloads = read.open_table(BLOB_PAYLOADS).map_err(storage_err)?;
        let mut out = Vec::new();
        for entry in payloads.iter().map_err(storage_err)? {
            let (k, v) = entry.map_err(storage_err)?;
            if let Ok(digest) = <[u8; DIGEST_BYTES]>::try_from(k.value()) {
                out.push((
                    ContentId::new(HashProfile::RawBlake3_256, digest),
                    v.value().len() as u64,
                ));
            }
        }
        Ok(out)
    }

    /// Return `true` iff an envelope with identifier `id` exists in storage.
    pub fn has_object(&self, id: &EnvelopeId) -> Result<bool, BlobObjectStoreError> {
        if id.content_id().profile() != HashProfile::RawBlake3_256 {
            return Err(BlobObjectError::UnsupportedHashProfile(id.content_id().profile()).into());
        }
        let read = self.db.begin_read().map_err(storage_err)?;
        let objects = read.open_table(BLOB_OBJECTS).map_err(storage_err)?;
        Ok(objects
            .get(id.content_id().digest().as_slice())
            .map_err(storage_err)?
            .is_some())
    }

    /// Return `true` iff payload bytes for `content_id` exist in `blob_payloads_v1`.
    pub fn has_payload(&self, content_id: &ContentId) -> Result<bool, BlobObjectStoreError> {
        if content_id.profile() != HashProfile::RawBlake3_256 {
            return Err(BlobObjectError::UnsupportedHashProfile(content_id.profile()).into());
        }
        let read = self.db.begin_read().map_err(storage_err)?;
        let payloads = read.open_table(BLOB_PAYLOADS).map_err(storage_err)?;
        Ok(payloads
            .get(content_id.digest().as_slice())
            .map_err(storage_err)?
            .is_some())
    }

    /// Return all persisted [`BlobLineageEdge`] records in canonical sorted order.
    pub fn list_lineage_edges(&self) -> Result<Vec<BlobLineageEdge>, BlobObjectStoreError> {
        let read = self.db.begin_read().map_err(storage_err)?;
        let lineage = read.open_table(BLOB_LINEAGE).map_err(storage_err)?;
        let mut edges = Vec::new();
        for entry in lineage.iter().map_err(storage_err)? {
            let (_, v) = entry.map_err(storage_err)?;
            edges.push(BlobLineageEdge::from_cbor_bytes(v.value())?);
        }
        edges.sort();
        Ok(edges)
    }

    /// Return all persisted `id/succeeds` lineage edges in canonical sorted order.
    pub fn succeeds_edges(&self) -> Result<Vec<BlobLineageEdge>, BlobObjectStoreError> {
        Ok(self
            .list_lineage_edges()?
            .into_iter()
            .filter(|edge| edge.kind == BlobLineageKind::Succeeds)
            .collect())
    }

    /// List all persisted `(content_id, reason)` retention pins in `blob_pins_v1`.
    pub fn list_pins(&self) -> Result<Vec<StoredContentPin>, BlobObjectStoreError> {
        let read = self.db.begin_read().map_err(storage_err)?;
        let pins = read.open_table(BLOB_PINS).map_err(storage_err)?;
        let mut out = Vec::new();
        for entry in pins.iter().map_err(storage_err)? {
            let (k, v) = entry.map_err(storage_err)?;
            let decoded = decode_tuple(k.value()).map_err(storage_err)?;
            if let Some(TupleValue::Bytes(c)) = decoded.first()
                && let Ok(digest) = <[u8; DIGEST_BYTES]>::try_from(c.as_slice())
            {
                out.push(StoredContentPin {
                    content_id: ContentId::new(HashProfile::RawBlake3_256, digest),
                    reason: v.value().to_owned(),
                });
            }
        }
        Ok(out)
    }

    /// List all persisted retention pin reasons for `content_id`.
    pub fn list_pins_for_content(
        &self,
        content_id: &ContentId,
    ) -> Result<Vec<String>, BlobObjectStoreError> {
        if content_id.profile() != HashProfile::RawBlake3_256 {
            return Err(BlobObjectError::UnsupportedHashProfile(content_id.profile()).into());
        }
        let read = self.db.begin_read().map_err(storage_err)?;
        let pins = read.open_table(BLOB_PINS).map_err(storage_err)?;
        let prefix = TupleEncoder::new().bytes(content_id.digest()).build();
        let mut out = Vec::new();
        for entry in pins
            .range((Bound::Included(prefix.as_slice()), Bound::Unbounded))
            .map_err(storage_err)?
        {
            let (k, v) = entry.map_err(storage_err)?;
            if !k.value().starts_with(&prefix) {
                break;
            }
            out.push(v.value().to_owned());
        }
        Ok(out)
    }

    /// Atomically delete an unpinned blob envelope, its secondary indexes, and
    /// touching `blob_lineage_v1` edges inside one `redb::WriteTransaction`.
    ///
    /// Fails closed with [`BlobObjectStoreError::BlobPinned`] if any active
    /// `blob_migration_pins_v1` row pins `id` (as source or target) or any
    /// explicit non-migration `blob_pins_v1` row protects its `content_id`.
    /// Deletes `blob_payloads_v1[content_id]` ONLY when zero remaining
    /// `blob_by_content_v1` rows reference `content_id` AND zero content-level
    /// pins (explicit or active migration) protect `content_id`.
    pub fn delete_unpinned_blob(
        &self,
        id: &EnvelopeId,
    ) -> Result<DeleteBlobOutcome, BlobObjectStoreError> {
        if id.content_id().profile() != HashProfile::RawBlake3_256 {
            return Err(BlobObjectError::UnsupportedHashProfile(id.content_id().profile()).into());
        }
        let txn = self.db.begin_write().map_err(storage_err)?;
        let outcome = {
            let Some(opened) = Self::get_object_in_txn(&txn, id)? else {
                return Ok(DeleteBlobOutcome {
                    object_removed: false,
                    payload_removed: false,
                    reclaimed_payload_bytes: 0,
                    lineage_edges_removed: 0,
                });
            };
            let content_id = opened.blob.content_id;
            Self::ensure_blob_unpinned_in_txn(&txn, *id, content_id)?;

            let id_bytes = id.content_id().digest();
            let content_bytes = content_id.digest();
            let logical_bytes = opened.blob.logical_id.as_bytes();

            let mut objects = txn.open_table(BLOB_OBJECTS).map_err(storage_err)?;
            let _ = objects.remove(id_bytes.as_slice()).map_err(storage_err)?;
            drop(objects);

            let mut by_content = txn.open_table(BLOB_BY_CONTENT).map_err(storage_err)?;
            let ck = TupleEncoder::new()
                .bytes(content_bytes)
                .bytes(id_bytes)
                .build();
            let _ = by_content.remove(ck.as_slice()).map_err(storage_err)?;

            let c_prefix = TupleEncoder::new().bytes(content_bytes).build();
            let still_referenced = Self::has_prefix_entry(&by_content, &c_prefix)?;
            drop(by_content);

            let mut by_logical = txn.open_table(BLOB_BY_LOGICAL).map_err(storage_err)?;
            let lk = TupleEncoder::new()
                .bytes(logical_bytes)
                .bytes(id_bytes)
                .build();
            let _ = by_logical.remove(lk.as_slice()).map_err(storage_err)?;
            drop(by_logical);

            let lineage_edges_removed = Self::remove_touching_lineage_in_txn(&txn, &[*id])?;

            let (payload_removed, reclaimed_payload_bytes) = if still_referenced
                || Self::ensure_content_unpinned_in_txn(&txn, content_id).is_err()
            {
                (false, 0)
            } else {
                let mut payloads = txn.open_table(BLOB_PAYLOADS).map_err(storage_err)?;
                let removed = payloads
                    .remove(content_bytes.as_slice())
                    .map_err(storage_err)?
                    .map(|g| g.value().len() as u64);
                match removed {
                    Some(bytes) => (true, bytes),
                    None => (false, 0),
                }
            };

            DeleteBlobOutcome {
                object_removed: true,
                payload_removed,
                reclaimed_payload_bytes,
                lineage_edges_removed,
            }
        };
        txn.commit().map_err(storage_err)?;
        Ok(outcome)
    }

    /// Atomically delete an unreferenced, unpinned orphan payload from
    /// `blob_payloads_v1`, returning reclaimed byte length if deleted.
    pub fn delete_unpinned_orphan_payload(
        &self,
        content_id: &ContentId,
    ) -> Result<Option<u64>, BlobObjectStoreError> {
        if content_id.profile() != HashProfile::RawBlake3_256 {
            return Err(BlobObjectError::UnsupportedHashProfile(content_id.profile()).into());
        }
        let txn = self.db.begin_write().map_err(storage_err)?;
        let reclaimed = {
            Self::ensure_content_unpinned_in_txn(&txn, *content_id)?;
            let by_content = txn.open_table(BLOB_BY_CONTENT).map_err(storage_err)?;
            let c_prefix = TupleEncoder::new().bytes(content_id.digest()).build();
            if Self::has_prefix_entry(&by_content, &c_prefix)? {
                return Ok(None);
            }
            drop(by_content);

            let mut payloads = txn.open_table(BLOB_PAYLOADS).map_err(storage_err)?;
            payloads
                .remove(content_id.digest().as_slice())
                .map_err(storage_err)?
                .map(|g| g.value().len() as u64)
        };
        txn.commit().map_err(storage_err)?;
        Ok(reclaimed)
    }

    /// Plan a partition-safe blob GC sweep against `barrier` at `now_mono_ms`.
    pub fn plan_gc_sweep(
        &self,
        barrier: &PartitionGcBarrier,
        now_mono_ms: u64,
    ) -> Result<BlobGcSweepPlan, BlobGcError<BlobObjectStoreError>> {
        plan_blob_gc_sweep(self, barrier, now_mono_ms)
    }

    /// Plan and execute a partition-safe blob GC sweep against `barrier` at `now_mono_ms`.
    pub fn execute_gc_sweep(
        &self,
        barrier: &mut PartitionGcBarrier,
        now_mono_ms: u64,
    ) -> Result<BlobGcSweepReport, BlobGcError<BlobObjectStoreError>> {
        execute_blob_gc_sweep(self, barrier, now_mono_ms)
    }

    /// Execute a previously planned [`BlobGcSweepPlan`] against `barrier`.
    pub fn execute_planned_gc_sweep(
        &self,
        barrier: &mut PartitionGcBarrier,
        plan: &BlobGcSweepPlan,
    ) -> Result<BlobGcSweepReport, BlobGcError<BlobObjectStoreError>> {
        execute_planned_blob_gc_sweep(self, barrier, plan)
    }

    /// Async bridge that verifies `bytes` against `opened.blob`, persists the
    /// metadata envelope into `self`, and streams `bytes` into `content_store`.
    pub async fn ingest_into_content_store<B: BlobBackend + Sync>(
        &self,
        content_store: &ContentStore<B>,
        opened: &OpenedBlobObject,
        bytes: &[u8],
    ) -> Result<PutOutcome, BlobObjectStoreError> {
        opened.blob.verify_bytes(bytes)?;
        let _ = content_store
            .ingest(&opened.blob.content_id, opened.blob.byte_len, bytes)
            .await?;
        self.put_metadata(opened)
    }

    pub(crate) fn begin_write(&self) -> Result<redb::WriteTransaction, BlobObjectStoreError> {
        self.db.begin_write().map_err(storage_err)
    }

    pub(crate) fn begin_read(&self) -> Result<redb::ReadTransaction, BlobObjectStoreError> {
        self.db.begin_read().map_err(storage_err)
    }

    pub(crate) fn get_object_in_txn(
        txn: &redb::WriteTransaction,
        id: &EnvelopeId,
    ) -> Result<Option<OpenedBlobObject>, BlobObjectStoreError> {
        if id.content_id().profile() != HashProfile::RawBlake3_256 {
            return Err(BlobObjectError::UnsupportedHashProfile(id.content_id().profile()).into());
        }
        let objects = txn.open_table(BLOB_OBJECTS).map_err(storage_err)?;
        let Some(guard) = objects
            .get(id.content_id().digest().as_slice())
            .map_err(storage_err)?
        else {
            return Ok(None);
        };
        let env = Envelope::decode(guard.value())?;
        let opened = open_blob_object(env, &ProfileDispatch::default())?;
        if opened.id != *id {
            return Err(BlobObjectStoreError::Conflict(*id));
        }
        Ok(Some(opened))
    }

    pub(crate) fn put_object_in_txn(
        txn: &redb::WriteTransaction,
        opened: &OpenedBlobObject,
        env_bytes: &[u8],
    ) -> Result<PutOutcome, BlobObjectStoreError> {
        let id_bytes = opened.id.content_id().digest();
        let content_bytes = opened.blob.content_id.digest();
        let logical_bytes = opened.blob.logical_id.as_bytes();

        let mut objects = txn.open_table(BLOB_OBJECTS).map_err(storage_err)?;
        if let Some(existing) = objects.get(id_bytes.as_slice()).map_err(storage_err)? {
            if existing.value() != env_bytes {
                return Err(BlobObjectStoreError::Conflict(opened.id));
            }
            return Ok(PutOutcome::AlreadyPresent);
        }
        objects
            .insert(id_bytes.as_slice(), env_bytes)
            .map_err(storage_err)?;
        let mut by_content = txn.open_table(BLOB_BY_CONTENT).map_err(storage_err)?;
        let ck = TupleEncoder::new()
            .bytes(content_bytes)
            .bytes(id_bytes)
            .build();
        by_content.insert(ck.as_slice(), ()).map_err(storage_err)?;

        let mut by_logical = txn.open_table(BLOB_BY_LOGICAL).map_err(storage_err)?;
        let lk = TupleEncoder::new()
            .bytes(logical_bytes)
            .bytes(id_bytes)
            .build();
        by_logical.insert(lk.as_slice(), ()).map_err(storage_err)?;
        Ok(PutOutcome::Inserted)
    }

    pub(crate) fn put_payload_in_txn(
        txn: &redb::WriteTransaction,
        content_id: &ContentId,
        bytes: &[u8],
    ) -> Result<bool, BlobObjectStoreError> {
        if content_id.profile() != HashProfile::RawBlake3_256 {
            return Err(BlobObjectError::UnsupportedHashProfile(content_id.profile()).into());
        }
        let mut payloads = txn.open_table(BLOB_PAYLOADS).map_err(storage_err)?;
        if payloads
            .get(content_id.digest().as_slice())
            .map_err(storage_err)?
            .is_some()
        {
            Ok(false)
        } else {
            payloads
                .insert(content_id.digest().as_slice(), bytes)
                .map_err(storage_err)?;
            Ok(true)
        }
    }

    pub(crate) fn add_lineage_in_txn(
        txn: &redb::WriteTransaction,
        edge: BlobLineageEdge,
    ) -> Result<(), BlobObjectStoreError> {
        let edge_bytes = edge.to_cbor_bytes()?;
        let edge_hash = *blake3::hash(&edge_bytes).as_bytes();
        let mut graph = Self::load_graph_from_write(txn)?;
        graph.add_edge(edge)?;
        let mut lineage = txn.open_table(BLOB_LINEAGE).map_err(storage_err)?;
        lineage
            .insert(edge_hash.as_slice(), edge_bytes.as_slice())
            .map_err(storage_err)?;
        Ok(())
    }

    pub(crate) fn pin_content_in_txn(
        txn: &redb::WriteTransaction,
        content_id: &ContentId,
        reason: &str,
    ) -> Result<(), BlobObjectStoreError> {
        if content_id.profile() != HashProfile::RawBlake3_256 {
            return Err(BlobObjectError::UnsupportedHashProfile(content_id.profile()).into());
        }
        if reason.trim().is_empty() || reason.len() > 256 {
            return Err(BlobObjectStoreError::InvalidPinReason);
        }
        let key = TupleEncoder::new()
            .bytes(content_id.digest())
            .string(reason)
            .build();
        let mut pins = txn.open_table(BLOB_PINS).map_err(storage_err)?;
        pins.insert(key.as_slice(), reason).map_err(storage_err)?;
        Ok(())
    }

    pub(crate) fn unpin_content_in_txn(
        txn: &redb::WriteTransaction,
        content_id: &ContentId,
        reason: &str,
    ) -> Result<bool, BlobObjectStoreError> {
        if content_id.profile() != HashProfile::RawBlake3_256 {
            return Err(BlobObjectError::UnsupportedHashProfile(content_id.profile()).into());
        }
        let key = TupleEncoder::new()
            .bytes(content_id.digest())
            .string(reason)
            .build();
        let mut pins = txn.open_table(BLOB_PINS).map_err(storage_err)?;
        Ok(pins.remove(key.as_slice()).map_err(storage_err)?.is_some())
    }

    fn has_prefix_entry<V: redb::Value + 'static>(
        table: &impl ReadableTable<&'static [u8], V>,
        prefix: &[u8],
    ) -> Result<bool, BlobObjectStoreError> {
        let mut range = table
            .range((Bound::Included(prefix), Bound::Unbounded))
            .map_err(storage_err)?;
        if let Some(first) = range.next() {
            let (k, _) = first.map_err(storage_err)?;
            Ok(k.value().starts_with(prefix))
        } else {
            Ok(false)
        }
    }

    fn ensure_content_unpinned_in_txn(
        txn: &redb::WriteTransaction,
        content_id: ContentId,
    ) -> Result<(), BlobObjectStoreError> {
        let mig_pins = txn.open_table(BLOB_MIGRATION_PINS).map_err(storage_err)?;
        for entry in mig_pins.iter().map_err(storage_err)? {
            let (k, v) = entry.map_err(storage_err)?;
            let pin = decode_active_migration_pin_for_gc(k.value(), v.value())?;
            if pin.source_content_id == content_id || pin.target_content_id == Some(content_id) {
                return Err(BlobObjectStoreError::ContentPinned {
                    content_id,
                    reason: format!("active migration {}", pin.plan_id.to_hex()),
                });
            }
        }
        drop(mig_pins);

        let pins = txn.open_table(BLOB_PINS).map_err(storage_err)?;
        let prefix = TupleEncoder::new().bytes(content_id.digest()).build();
        let mut range = pins
            .range((Bound::Included(prefix.as_slice()), Bound::Unbounded))
            .map_err(storage_err)?;
        if let Some(first) = range.next() {
            let (k, v) = first.map_err(storage_err)?;
            if k.value().starts_with(&prefix) {
                return Err(BlobObjectStoreError::ContentPinned {
                    content_id,
                    reason: v.value().to_owned(),
                });
            }
        }
        Ok(())
    }

    fn ensure_blob_unpinned_in_txn(
        txn: &redb::WriteTransaction,
        envelope_id: EnvelopeId,
        content_id: ContentId,
    ) -> Result<(), BlobObjectStoreError> {
        let mut mirrored_migration_keys: BTreeSet<([u8; DIGEST_BYTES], String)> = BTreeSet::new();
        let mig_pins = txn.open_table(BLOB_MIGRATION_PINS).map_err(storage_err)?;
        for entry in mig_pins.iter().map_err(storage_err)? {
            let (k, v) = entry.map_err(storage_err)?;
            let pin = decode_active_migration_pin_for_gc(k.value(), v.value())?;
            if pin.source_blob_id == envelope_id || pin.target_blob_id == Some(envelope_id) {
                return Err(BlobObjectStoreError::BlobPinned {
                    envelope_id,
                    content_id,
                    reason: format!("active migration {}", pin.plan_id.to_hex()),
                });
            }
            mirrored_migration_keys.insert((
                *pin.source_content_id.digest(),
                source_pin_reason(&pin.plan_id),
            ));
            if let Some(tcid) = pin.target_content_id {
                mirrored_migration_keys.insert((*tcid.digest(), target_pin_reason(&pin.plan_id)));
            }
        }
        drop(mig_pins);

        let pins = txn.open_table(BLOB_PINS).map_err(storage_err)?;
        let prefix = TupleEncoder::new().bytes(content_id.digest()).build();
        for entry in pins
            .range((Bound::Included(prefix.as_slice()), Bound::Unbounded))
            .map_err(storage_err)?
        {
            let (k, v) = entry.map_err(storage_err)?;
            if !k.value().starts_with(&prefix) {
                break;
            }
            let reason = v.value();
            if mirrored_migration_keys.contains(&(*content_id.digest(), reason.to_owned())) {
                continue;
            }
            return Err(BlobObjectStoreError::BlobPinned {
                envelope_id,
                content_id,
                reason: reason.to_owned(),
            });
        }
        Ok(())
    }

    fn remove_touching_lineage_in_txn(
        txn: &redb::WriteTransaction,
        removed_ids: &[EnvelopeId],
    ) -> Result<usize, BlobObjectStoreError> {
        let mut lineage = txn.open_table(BLOB_LINEAGE).map_err(storage_err)?;
        let mut keys_to_remove = Vec::new();
        for entry in lineage.iter().map_err(storage_err)? {
            let (k, v) = entry.map_err(storage_err)?;
            let edge = BlobLineageEdge::from_cbor_bytes(v.value())?;
            if removed_ids.contains(&edge.from) || removed_ids.contains(&edge.to) {
                keys_to_remove.push(k.value().to_vec());
            }
        }
        let removed_count = keys_to_remove.len();
        for key in keys_to_remove {
            let _ = lineage.remove(key.as_slice()).map_err(storage_err)?;
        }
        Ok(removed_count)
    }

    fn load_graph(&self) -> Result<BlobLineageGraph, BlobObjectStoreError> {
        let read = self.db.begin_read().map_err(storage_err)?;
        let objects = read.open_table(BLOB_OBJECTS).map_err(storage_err)?;
        let lineage = read.open_table(BLOB_LINEAGE).map_err(storage_err)?;
        let mut graph = BlobLineageGraph::new();
        let dispatch = ProfileDispatch::default();

        for entry in objects.iter().map_err(storage_err)? {
            let (_, v) = entry.map_err(storage_err)?;
            let opened = open_blob_object(Envelope::decode(v.value())?, &dispatch)?;
            graph.register(&opened)?;
        }
        for entry in lineage.iter().map_err(storage_err)? {
            let (_, v) = entry.map_err(storage_err)?;
            let edge = BlobLineageEdge::from_cbor_bytes(v.value())?;
            graph.add_edge(edge)?;
        }
        Ok(graph)
    }

    fn load_graph_from_write(
        txn: &redb::WriteTransaction,
    ) -> Result<BlobLineageGraph, BlobObjectStoreError> {
        let objects = txn.open_table(BLOB_OBJECTS).map_err(storage_err)?;
        let lineage = txn.open_table(BLOB_LINEAGE).map_err(storage_err)?;
        let mut graph = BlobLineageGraph::new();
        let dispatch = ProfileDispatch::default();

        for entry in objects.iter().map_err(storage_err)? {
            let (_, v) = entry.map_err(storage_err)?;
            let opened = open_blob_object(Envelope::decode(v.value())?, &dispatch)?;
            graph.register(&opened)?;
        }
        for entry in lineage.iter().map_err(storage_err)? {
            let (_, v) = entry.map_err(storage_err)?;
            let edge = BlobLineageEdge::from_cbor_bytes(v.value())?;
            graph.add_edge(edge)?;
        }
        Ok(graph)
    }
}

impl BlobGcStorage for BlobObjectStore {
    type Error = BlobObjectStoreError;

    fn gc_inventory(&self) -> Result<Vec<BlobGcInventoryEntry>, Self::Error> {
        let read = self.db.begin_read().map_err(storage_err)?;
        let objects = read.open_table(BLOB_OBJECTS).map_err(storage_err)?;
        let payloads = read.open_table(BLOB_PAYLOADS).map_err(storage_err)?;
        let dispatch = ProfileDispatch::default();
        let mut out = Vec::new();
        for entry in objects.iter().map_err(storage_err)? {
            let (_, v) = entry.map_err(storage_err)?;
            let opened = open_blob_object(Envelope::decode(v.value())?, &dispatch)?;
            let payload = payloads
                .get(opened.blob.content_id.digest().as_slice())
                .map_err(storage_err)?;
            let (has_payload, payload_bytes) = match payload {
                Some(guard) => (true, guard.value().len() as u64),
                None => (false, 0),
            };
            out.push(BlobGcInventoryEntry {
                blob_id: BlobObjectId::from_bytes(*opened.id.content_id().digest()),
                content_id: *opened.blob.content_id.digest(),
                payload_bytes,
                has_payload,
            });
        }
        Ok(out)
    }

    fn gc_store_pins(&self) -> Result<Vec<BlobGcPin>, Self::Error> {
        let read = self.db.begin_read().map_err(storage_err)?;
        let objects = read.open_table(BLOB_OBJECTS).map_err(storage_err)?;
        let by_content = read.open_table(BLOB_BY_CONTENT).map_err(storage_err)?;
        let pins = read.open_table(BLOB_PINS).map_err(storage_err)?;
        let mig_pins = read.open_table(BLOB_MIGRATION_PINS).map_err(storage_err)?;

        let mut content_to_blobs: BTreeMap<[u8; DIGEST_BYTES], Vec<BlobObjectId>> = BTreeMap::new();
        for entry in by_content.iter().map_err(storage_err)? {
            let (k, _) = entry.map_err(storage_err)?;
            let decoded = decode_tuple(k.value()).map_err(storage_err)?;
            if let (Some(TupleValue::Bytes(c)), Some(TupleValue::Bytes(e))) =
                (decoded.first(), decoded.get(1))
                && let (Ok(cid), Ok(eid)) = (
                    <[u8; DIGEST_BYTES]>::try_from(c.as_slice()),
                    <[u8; DIGEST_BYTES]>::try_from(e.as_slice()),
                )
            {
                content_to_blobs
                    .entry(cid)
                    .or_default()
                    .push(BlobObjectId::from_bytes(eid));
            }
        }

        let mut out = Vec::new();
        let mut mirrored_migration_keys: BTreeSet<([u8; DIGEST_BYTES], String)> = BTreeSet::new();

        for entry in mig_pins.iter().map_err(storage_err)? {
            let (k, v) = entry.map_err(storage_err)?;
            let pin = decode_active_migration_pin_for_gc(k.value(), v.value())?;
            let src_reason = source_pin_reason(&pin.plan_id);
            let dst_reason = target_pin_reason(&pin.plan_id);
            mirrored_migration_keys.insert((*pin.source_content_id.digest(), src_reason.clone()));
            if let Some(tcid) = pin.target_content_id {
                mirrored_migration_keys.insert((*tcid.digest(), dst_reason.clone()));
            }

            let src_digest = *pin.source_blob_id.content_id().digest();
            if objects
                .get(src_digest.as_slice())
                .map_err(storage_err)?
                .is_some()
            {
                let blob_id = BlobObjectId::from_bytes(src_digest);
                out.push(BlobGcPin {
                    blob_id,
                    reason: PinHoldReason::ActiveMigration,
                    holder: src_reason.clone(),
                    required_epoch: None,
                    hold_until_mono_ms: None,
                });
                out.push(BlobGcPin {
                    blob_id,
                    reason: PinHoldReason::LineageSuccessorPending,
                    holder: src_reason,
                    required_epoch: None,
                    hold_until_mono_ms: None,
                });
            }
            if let Some(tid) = pin.target_blob_id {
                let dst_digest = *tid.content_id().digest();
                if objects
                    .get(dst_digest.as_slice())
                    .map_err(storage_err)?
                    .is_some()
                {
                    let blob_id = BlobObjectId::from_bytes(dst_digest);
                    out.push(BlobGcPin {
                        blob_id,
                        reason: PinHoldReason::ActiveMigration,
                        holder: dst_reason.clone(),
                        required_epoch: None,
                        hold_until_mono_ms: None,
                    });
                    out.push(BlobGcPin {
                        blob_id,
                        reason: PinHoldReason::LineageSuccessorPending,
                        holder: dst_reason,
                        required_epoch: None,
                        hold_until_mono_ms: None,
                    });
                }
            }
        }

        for entry in pins.iter().map_err(storage_err)? {
            let (k, v) = entry.map_err(storage_err)?;
            let decoded = decode_tuple(k.value()).map_err(storage_err)?;
            if let Some(TupleValue::Bytes(c)) = decoded.first()
                && let Ok(cid) = <[u8; DIGEST_BYTES]>::try_from(c.as_slice())
            {
                let reason = v.value().to_owned();
                if mirrored_migration_keys.contains(&(cid, reason.clone())) {
                    continue;
                }
                if let Some(blobs) = content_to_blobs.get(&cid) {
                    for blob_id in blobs {
                        out.push(BlobGcPin {
                            blob_id: *blob_id,
                            reason: PinHoldReason::ExplicitPin,
                            holder: reason.clone(),
                            required_epoch: None,
                            hold_until_mono_ms: None,
                        });
                    }
                }
            }
        }
        Ok(out)
    }

    fn gc_pinned_contents(&self) -> Result<BTreeSet<[u8; 32]>, Self::Error> {
        let read = self.db.begin_read().map_err(storage_err)?;
        let mut pinned = BTreeSet::new();
        let pins = read.open_table(BLOB_PINS).map_err(storage_err)?;
        for entry in pins.iter().map_err(storage_err)? {
            let (k, _) = entry.map_err(storage_err)?;
            let decoded = decode_tuple(k.value()).map_err(storage_err)?;
            if let Some(TupleValue::Bytes(c)) = decoded.first()
                && let Ok(digest) = <[u8; DIGEST_BYTES]>::try_from(c.as_slice())
            {
                pinned.insert(digest);
            }
        }
        let mig_pins = read.open_table(BLOB_MIGRATION_PINS).map_err(storage_err)?;
        for entry in mig_pins.iter().map_err(storage_err)? {
            let (k, v) = entry.map_err(storage_err)?;
            let pin = decode_active_migration_pin_for_gc(k.value(), v.value())?;
            pinned.insert(*pin.source_content_id.digest());
            if let Some(tcid) = pin.target_content_id {
                pinned.insert(*tcid.digest());
            }
        }
        Ok(pinned)
    }

    fn gc_delete_blobs(
        &self,
        collectible: &[BlobObjectId],
        protected_blobs: &BTreeSet<BlobObjectId>,
        protected_contents: &BTreeSet<[u8; 32]>,
    ) -> Result<BlobGcDeletionOutcome, Self::Error> {
        let txn = self.db.begin_write().map_err(storage_err)?;
        let outcome = {
            let mut to_delete: Vec<OpenedBlobObject> = Vec::new();
            let mut seen = BTreeSet::new();
            for blob_id in collectible {
                if !seen.insert(*blob_id) {
                    continue;
                }
                let env_id = blob_id.to_envelope_id();
                if protected_blobs.contains(blob_id) {
                    return Err(BlobObjectStoreError::BlobPinned {
                        envelope_id: env_id,
                        content_id: ContentId::new(HashProfile::RawBlake3_256, [0u8; 32]),
                        reason: "protected by GC sweep barrier".to_owned(),
                    });
                }
                if let Some(opened) = Self::get_object_in_txn(&txn, &env_id)? {
                    Self::ensure_blob_unpinned_in_txn(&txn, opened.id, opened.blob.content_id)?;
                    to_delete.push(opened);
                }
            }

            let mut collected_blobs = Vec::with_capacity(to_delete.len());
            let mut removed_env_ids = Vec::with_capacity(to_delete.len());
            let mut affected_contents: BTreeSet<[u8; DIGEST_BYTES]> = BTreeSet::new();

            {
                let mut objects = txn.open_table(BLOB_OBJECTS).map_err(storage_err)?;
                let mut by_content = txn.open_table(BLOB_BY_CONTENT).map_err(storage_err)?;
                let mut by_logical = txn.open_table(BLOB_BY_LOGICAL).map_err(storage_err)?;
                for opened in &to_delete {
                    let id_bytes = opened.id.content_id().digest();
                    let content_bytes = opened.blob.content_id.digest();
                    let logical_bytes = opened.blob.logical_id.as_bytes();

                    let _ = objects.remove(id_bytes.as_slice()).map_err(storage_err)?;
                    let ck = TupleEncoder::new()
                        .bytes(content_bytes)
                        .bytes(id_bytes)
                        .build();
                    let _ = by_content.remove(ck.as_slice()).map_err(storage_err)?;
                    let lk = TupleEncoder::new()
                        .bytes(logical_bytes)
                        .bytes(id_bytes)
                        .build();
                    let _ = by_logical.remove(lk.as_slice()).map_err(storage_err)?;

                    collected_blobs.push(BlobObjectId::from_bytes(*id_bytes));
                    removed_env_ids.push(opened.id);
                    affected_contents.insert(*content_bytes);
                }
            }

            if !removed_env_ids.is_empty() {
                let _ = Self::remove_touching_lineage_in_txn(&txn, &removed_env_ids)?;
            }

            let mut payloads_deleted = 0usize;
            let mut bytes_collected = 0u64;
            for cid_bytes in affected_contents {
                if protected_contents.contains(&cid_bytes) {
                    continue;
                }
                let cid = ContentId::new(HashProfile::RawBlake3_256, cid_bytes);
                if Self::ensure_content_unpinned_in_txn(&txn, cid).is_err() {
                    continue;
                }
                let by_content = txn.open_table(BLOB_BY_CONTENT).map_err(storage_err)?;
                let c_prefix = TupleEncoder::new().bytes(&cid_bytes).build();
                let still_referenced = Self::has_prefix_entry(&by_content, &c_prefix)?;
                drop(by_content);
                if !still_referenced {
                    let mut payloads = txn.open_table(BLOB_PAYLOADS).map_err(storage_err)?;
                    if let Some(removed) =
                        payloads.remove(cid_bytes.as_slice()).map_err(storage_err)?
                    {
                        payloads_deleted += 1;
                        bytes_collected =
                            bytes_collected.saturating_add(removed.value().len() as u64);
                    }
                }
            }

            collected_blobs.sort();
            BlobGcDeletionOutcome {
                collected_blobs,
                payloads_deleted,
                bytes_collected,
            }
        };
        txn.commit().map_err(storage_err)?;
        Ok(outcome)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;
    use id_core::graph::blob_object::{
        BlobEncryptionProfile, BlobLineageKind, BlobObjectV1, BlobResidencyScope,
        DEFAULT_BAO_CHUNK_LOG,
    };
    use id_core::signed_envelope::LogicalGraphId;
    use tempfile::tempdir;

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn make_signed(
        logical: u8,
        bytes: &[u8],
        media_type: &str,
        signing_key: &SigningKey,
    ) -> OpenedBlobObject {
        BlobObjectV1 {
            logical_id: LogicalBlobId::new([logical; 32]),
            content_id: raw_content_id(bytes),
            bao_chunk_log: DEFAULT_BAO_CHUNK_LOG,
            byte_len: bytes.len() as u64,
            media_type: media_type.to_owned(),
            encryption: BlobEncryptionProfile::Plaintext,
            residency_scope: BlobResidencyScope::Unscoped,
            metadata: None,
        }
        .sign(LogicalGraphId::new([1u8; 32]), "test", "alice", signing_key)
        .unwrap()
    }

    #[test]
    fn metadata_only_version_traversal_without_ingesting_bytes() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("blobs.redb");
        let store = BlobObjectStore::open(&path).unwrap();
        let k = key(1);

        let v1 = make_signed(5, b"version 1 payload never ingested", "image/png", &k);
        let v2 = make_signed(5, b"version 2 payload never ingested", "image/png", &k);

        assert_eq!(store.put_metadata(&v1).unwrap(), PutOutcome::Inserted);
        assert_eq!(store.put_metadata(&v1).unwrap(), PutOutcome::AlreadyPresent);
        assert_eq!(store.put_metadata(&v2).unwrap(), PutOutcome::Inserted);
        store
            .add_lineage(BlobLineageEdge {
                from: v1.id,
                to: v2.id,
                kind: BlobLineageKind::Succeeds,
            })
            .unwrap();

        assert_eq!(
            store
                .versions_of(&LogicalBlobId::new([5; 32]))
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            store.heads_of(&LogicalBlobId::new([5; 32]), None).unwrap(),
            HeadView::Single(id_core::graph::term::ObjectRef::Envelope(v2.id))
        );
        // Payload bytes were never ingested -> Ok(None).
        assert_eq!(store.get_verified_bytes(&v2.blob.content_id).unwrap(), None);
    }

    #[test]
    fn put_with_bytes_deduplicates_detects_tamper_and_survives_restart() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("blobs.redb");
        let k = key(2);
        let bytes = b"shared immutable payload content";
        let obj_a = make_signed(10, bytes, "text/plain", &k);
        let obj_b = make_signed(11, bytes, "text/plain", &k);

        {
            let store = BlobObjectStore::open(&path).unwrap();
            let first = store.put_with_bytes(&obj_a, bytes).unwrap();
            assert_eq!(first.metadata, PutOutcome::Inserted);
            assert!(first.newly_stored_bytes);

            let second = store.put_with_bytes(&obj_b, bytes).unwrap();
            assert_eq!(second.metadata, PutOutcome::Inserted);
            assert!(!second.newly_stored_bytes);

            // Tampered input bytes rejected on put.
            let mut bad = bytes.to_vec();
            bad[0] ^= 0xff;
            assert!(matches!(
                store.put_with_bytes(&obj_a, &bad),
                Err(BlobObjectStoreError::Blob(BlobObjectError::DigestMismatch))
            ));

            // Retention pin + GC reachability export.
            let orphan_cid = raw_content_id(b"pinned-upload-intent");
            store.pin_content(&orphan_cid, "upload-lease-1").unwrap();
            let roots = store.reachable_content_ids().unwrap();
            assert!(roots.contains(obj_a.blob.content_id.digest()));
            assert!(roots.contains(orphan_cid.digest()));
            assert!(store.unpin_content(&orphan_cid, "upload-lease-1").unwrap());
            assert!(
                !store
                    .reachable_content_ids()
                    .unwrap()
                    .contains(orphan_cid.digest())
            );
        }

        // Re-open from disk and verify durability + detect on-disk corruption.
        let reopened = BlobObjectStore::open(&path).unwrap();
        assert_eq!(reopened.get_object(&obj_a.id).unwrap(), Some(obj_a.clone()));
        assert_eq!(
            reopened
                .get_verified_bytes(&obj_a.blob.content_id)
                .unwrap()
                .as_deref(),
            Some(bytes.as_slice())
        );

        // Corrupt the stored payload bytes directly in redb -> CorruptPayload on read!
        {
            let txn = reopened.db.begin_write().unwrap();
            {
                let mut payloads = txn.open_table(BLOB_PAYLOADS).unwrap();
                payloads
                    .insert(
                        obj_a.blob.content_id.digest().as_slice(),
                        b"corrupted bytes!".as_slice(),
                    )
                    .unwrap();
            }
            txn.commit().unwrap();
        }
        assert!(matches!(
            reopened.get_verified_bytes(&obj_a.blob.content_id),
            Err(BlobObjectStoreError::CorruptPayload { .. })
        ));
    }

    #[test]
    fn persisted_lineage_enforces_cycles_thumbnails_derivatives_and_captions() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("lineage.redb");
        let store = BlobObjectStore::open(&path).unwrap();
        let k = key(3);

        let src = make_signed(
            1,
            b"original high resolution video bytes here",
            "video/mp4",
            &k,
        );
        let deriv = make_signed(2, b"transcoded audio track", "audio/opus", &k);
        let thumb = make_signed(3, b"small preview", "image/webp", &k);
        let caption = make_signed(4, b"WEBVTT\n\n00:00.000 --> 00:02.000\nHi", "text/vtt", &k);

        for obj in [&src, &deriv, &thumb, &caption] {
            store.put_metadata(obj).unwrap();
        }

        store
            .add_lineage(BlobLineageEdge {
                from: deriv.id,
                to: src.id,
                kind: BlobLineageKind::DerivesFrom {
                    transform_recipe_id: "extract-audio".to_owned(),
                    transform_version: 1,
                    producer_revision: "rev-1".to_owned(),
                },
            })
            .unwrap();
        store
            .add_lineage(BlobLineageEdge {
                from: thumb.id,
                to: src.id,
                kind: BlobLineageKind::ThumbnailOf {
                    max_decode_bytes: 64,
                },
            })
            .unwrap();
        store
            .add_lineage(BlobLineageEdge {
                from: caption.id,
                to: src.id,
                kind: BlobLineageKind::CaptionFor {
                    language: "en".to_owned(),
                },
            })
            .unwrap();

        // Cycle in derives-from rejected.
        assert!(matches!(
            store.add_lineage(BlobLineageEdge {
                from: src.id,
                to: deriv.id,
                kind: BlobLineageKind::DerivesFrom {
                    transform_recipe_id: "cycle".to_owned(),
                    transform_version: 1,
                    producer_revision: "rev-2".to_owned(),
                },
            }),
            Err(BlobObjectStoreError::Blob(BlobObjectError::LineageCycle))
        ));

        assert_eq!(store.derivatives_of(&src.id).unwrap().len(), 1);
        assert_eq!(store.thumbnails_of(&src.id).unwrap().len(), 1);
        assert_eq!(store.captions_of(&src.id).unwrap().len(), 1);
    }

    #[test]
    fn pin_and_unpin_reject_non_raw_blake3_content_id() {
        let dir = tempdir().unwrap();
        let store = BlobObjectStore::open(dir.path().join("pin-prof.redb")).unwrap();
        let bad_cid = ContentId::new(HashProfile::AtlasChunkSha256Utf8, [0xAB; 32]);

        assert!(matches!(
            store.pin_content(&bad_cid, "lease"),
            Err(BlobObjectStoreError::Blob(
                BlobObjectError::UnsupportedHashProfile(HashProfile::AtlasChunkSha256Utf8)
            ))
        ));
        assert!(matches!(
            store.unpin_content(&bad_cid, "lease"),
            Err(BlobObjectStoreError::Blob(
                BlobObjectError::UnsupportedHashProfile(HashProfile::AtlasChunkSha256Utf8)
            ))
        ));
    }

    #[test]
    fn gc_sweep_and_direct_gc_delete_blobs_preserve_shared_dedup_payloads() {
        let dir = tempdir().unwrap();
        let k = key(4);
        let shared_bytes = b"shared deduplicated payload protected by refcount";
        let shared_cid = raw_content_id(shared_bytes);

        // 1. Direct <BlobObjectStore as BlobGcStorage>::gc_delete_blobs with EMPTY protected sets
        //    must STILL preserve BLOB_PAYLOADS[shared] via transactional BLOB_BY_CONTENT check (kills M12b).
        let store1 = BlobObjectStore::open(dir.path().join("direct_dedup.redb")).unwrap();
        let obj_a = make_signed(20, shared_bytes, "application/octet-stream", &k);
        let obj_b = make_signed(21, shared_bytes, "application/octet-stream", &k);
        store1.put_with_bytes(&obj_a, shared_bytes).unwrap();
        store1.put_with_bytes(&obj_b, shared_bytes).unwrap();
        let id_a = BlobObjectId::from_envelope_id(obj_a.id).unwrap();

        let direct = <BlobObjectStore as BlobGcStorage>::gc_delete_blobs(
            &store1,
            &[id_a],
            &BTreeSet::new(),
            &BTreeSet::new(),
        )
        .unwrap();
        assert_eq!(direct.collected_blobs, vec![id_a]);
        assert_eq!(direct.payloads_deleted, 0);
        assert_eq!(direct.bytes_collected, 0);
        assert!(!store1.has_object(&obj_a.id).unwrap());
        assert!(store1.has_object(&obj_b.id).unwrap());
        assert_eq!(
            store1.get_verified_bytes(&shared_cid).unwrap().as_deref(),
            Some(shared_bytes.as_slice())
        );

        // 2. BlobObjectStore::execute_gc_sweep on two deduplicated siblings collects first with
        //    0 payload bytes reclaimed, and second with 1 payload + exact byte_len reclaimed (kills M12c).
        let store2 = BlobObjectStore::open(dir.path().join("sweep_dedup.redb")).unwrap();
        let sib_a = make_signed(22, shared_bytes, "application/octet-stream", &k);
        let sib_b = make_signed(23, shared_bytes, "application/octet-stream", &k);
        store2.put_with_bytes(&sib_a, shared_bytes).unwrap();
        store2.put_with_bytes(&sib_b, shared_bytes).unwrap();
        let gc_a = BlobObjectId::from_envelope_id(sib_a.id).unwrap();
        let gc_b = BlobObjectId::from_envelope_id(sib_b.id).unwrap();

        let mut barrier = PartitionGcBarrier::solo(0);
        barrier.add_live_reference(gc_b, "live-sib-b").unwrap();
        barrier.tombstone_blob(gc_a, 10, 1).unwrap();

        let rep1 = store2.execute_gc_sweep(&mut barrier, 100).unwrap();
        assert_eq!(rep1.collected_blobs, vec![gc_a]);
        assert_eq!(rep1.objects_collected, 1);
        assert_eq!(rep1.payloads_deleted, 0);
        assert_eq!(rep1.bytes_collected, 0);
        assert_eq!(
            store2.get_verified_bytes(&shared_cid).unwrap().as_deref(),
            Some(shared_bytes.as_slice())
        );

        assert!(barrier.remove_live_reference(gc_b, "live-sib-b"));
        barrier.tombstone_blob(gc_b, 200, 2).unwrap();
        let rep2 = store2.execute_gc_sweep(&mut barrier, 300).unwrap();
        assert_eq!(rep2.collected_blobs, vec![gc_b]);
        assert_eq!(rep2.objects_collected, 1);
        assert_eq!(rep2.payloads_deleted, 1);
        assert_eq!(rep2.bytes_collected, shared_bytes.len() as u64);
        assert!(!store2.has_payload(&shared_cid).unwrap());
    }

    #[test]
    fn explicit_content_pin_blocks_gc_sweep_delete_and_rejects_migration_prefix() {
        let dir = tempdir().unwrap();
        let store = BlobObjectStore::open(dir.path().join("explicit_pin.redb")).unwrap();
        let k = key(5);
        let bytes = b"explicitly pinned content payload";
        let obj = make_signed(30, bytes, "text/plain", &k);
        let cid = obj.blob.content_id;
        store.put_with_bytes(&obj, bytes).unwrap();

        // Reserved "migration:" prefix rejected on public pin_content & unpin_content APIs.
        assert!(matches!(
            store.pin_content(&cid, "migration:foo"),
            Err(BlobObjectStoreError::InvalidPinReason)
        ));
        assert!(matches!(
            store.unpin_content(&cid, "migration:foo"),
            Err(BlobObjectStoreError::InvalidPinReason)
        ));

        store.pin_content(&cid, "explicit-hold").unwrap();

        // Direct delete_unpinned_blob on explicit-pin-only blob fails closed (kills M14b).
        assert!(matches!(
            store.delete_unpinned_blob(&obj.id),
            Err(BlobObjectStoreError::BlobPinned { ref reason, .. }) if reason == "explicit-hold"
        ));

        // plan_gc_sweep and execute_gc_sweep retain explicit-pinned blob with ExplicitPin (kills M14a).
        let gc_id = BlobObjectId::from_envelope_id(obj.id).unwrap();
        let mut barrier = PartitionGcBarrier::solo(0);
        barrier.tombstone_blob(gc_id, 10, 1).unwrap();

        let plan = store.plan_gc_sweep(&barrier, 1_000).unwrap();
        assert_eq!(plan.collectible.len(), 0);
        assert_eq!(plan.retained.len(), 1);
        assert!(
            plan.retained[0]
                .reasons
                .contains(&PinHoldReason::ExplicitPin)
        );

        let rep_held = store.execute_gc_sweep(&mut barrier, 1_000).unwrap();
        assert_eq!(rep_held.objects_collected, 0);
        assert!(store.has_object(&obj.id).unwrap());

        // Unpinning allows clean collection.
        assert!(store.unpin_content(&cid, "explicit-hold").unwrap());
        let rep_done = store.execute_gc_sweep(&mut barrier, 1_000).unwrap();
        assert_eq!(rep_done.collected_blobs, vec![gc_id]);
        assert_eq!(rep_done.objects_collected, 1);
        assert_eq!(rep_done.payloads_deleted, 1);
        assert_eq!(rep_done.bytes_collected, bytes.len() as u64);
    }

    #[test]
    fn delete_unpinned_blob_preserves_shared_payload_for_unpinned_sibling() {
        let dir = tempdir().unwrap();
        let store = BlobObjectStore::open(dir.path().join("unpinned_shared.redb")).unwrap();
        let k = key(6);
        let shared_bytes = b"shared payload protected solely by unpinned sibling refcount";
        let shared_cid = raw_content_id(shared_bytes);

        let a = make_signed(40, shared_bytes, "application/octet-stream", &k);
        let b = make_signed(41, shared_bytes, "application/octet-stream", &k);
        store.put_with_bytes(&a, shared_bytes).unwrap();
        store.put_with_bytes(&b, shared_bytes).unwrap();
        assert_eq!(store.list_pins().unwrap(), Vec::new());

        // Deleting `a` with ZERO pins and ZERO migrations must preserve `BLOB_PAYLOADS[shared_cid]`
        // strictly via `BLOB_BY_CONTENT` sibling refcount (`still_referenced`, kills M12a).
        let del_a = store.delete_unpinned_blob(&a.id).unwrap();
        assert!(del_a.object_removed);
        assert!(!del_a.payload_removed);
        assert_eq!(del_a.reclaimed_payload_bytes, 0);
        assert_eq!(del_a.lineage_edges_removed, 0);
        assert_eq!(store.get_object(&a.id).unwrap(), None);
        assert_eq!(store.get_object(&b.id).unwrap(), Some(b.clone()));
        assert!(store.has_payload(&shared_cid).unwrap());
        assert_eq!(
            store.get_verified_bytes(&shared_cid).unwrap().as_deref(),
            Some(shared_bytes.as_slice())
        );

        // Deleting final unpinned sibling `b` reclaims the now-unreferenced payload cleanly.
        let del_b = store.delete_unpinned_blob(&b.id).unwrap();
        assert!(del_b.object_removed);
        assert!(del_b.payload_removed);
        assert_eq!(del_b.reclaimed_payload_bytes, shared_bytes.len() as u64);
        assert_eq!(del_b.lineage_edges_removed, 0);
        assert_eq!(store.get_object(&b.id).unwrap(), None);
        assert!(!store.has_payload(&shared_cid).unwrap());
        assert_eq!(store.get_verified_bytes(&shared_cid).unwrap(), None);

        // Repeating delete on an already-absent ID is a clean no-op.
        let del_again = store.delete_unpinned_blob(&a.id).unwrap();
        assert!(!del_again.object_removed);
        assert!(!del_again.payload_removed);
        assert_eq!(del_again.reclaimed_payload_bytes, 0);
        assert_eq!(del_again.lineage_edges_removed, 0);
    }

    #[test]
    fn gc_delete_blobs_deduplicates_sorts_and_ignores_missing_ids() {
        let dir = tempdir().unwrap();
        let store = BlobObjectStore::open(dir.path().join("gc_delete_dedup.redb")).unwrap();
        let k = key(7);

        // 1. Direct duplicate ID on a single stored blob counts the physical removal once (BUG-B).
        let dup_bytes = b"dup-bytes";
        let dup_obj = make_signed(50, dup_bytes, "application/octet-stream", &k);
        let dup_id = BlobObjectId::from_envelope_id(dup_obj.id).unwrap();
        store.put_with_bytes(&dup_obj, dup_bytes).unwrap();

        let dup_out = <BlobObjectStore as BlobGcStorage>::gc_delete_blobs(
            &store,
            &[dup_id, dup_id],
            &BTreeSet::new(),
            &BTreeSet::new(),
        )
        .unwrap();
        assert_eq!(dup_out.collected_blobs, vec![dup_id]);
        assert_eq!(dup_out.payloads_deleted, 1);
        assert_eq!(dup_out.bytes_collected, dup_bytes.len() as u64);
        assert!(!store.has_object(&dup_obj.id).unwrap());
        assert!(!store.has_payload(&dup_obj.blob.content_id).unwrap());

        // 2. Mixed out-of-order valid IDs, duplicates, and non-existent ID return canonical
        //    sorted deduplicated `collected_blobs == vec![min_id, max_id]` and exact totals.
        let bytes_1 = b"first-unique-payload";
        let bytes_2 = b"second-unique-payload-bytes";
        let obj_1 = make_signed(51, bytes_1, "text/plain", &k);
        let obj_2 = make_signed(52, bytes_2, "text/plain", &k);
        store.put_with_bytes(&obj_1, bytes_1).unwrap();
        store.put_with_bytes(&obj_2, bytes_2).unwrap();
        let id_1 = BlobObjectId::from_envelope_id(obj_1.id).unwrap();
        let id_2 = BlobObjectId::from_envelope_id(obj_2.id).unwrap();
        let (min_id, max_id) = if id_1 < id_2 {
            (id_1, id_2)
        } else {
            (id_2, id_1)
        };
        let missing_id = BlobObjectId::from_bytes([0xEE; 32]);

        let mixed_out = <BlobObjectStore as BlobGcStorage>::gc_delete_blobs(
            &store,
            &[max_id, missing_id, min_id, max_id, missing_id],
            &BTreeSet::new(),
            &BTreeSet::new(),
        )
        .unwrap();
        assert_eq!(mixed_out.collected_blobs, vec![min_id, max_id]);
        assert_eq!(mixed_out.payloads_deleted, 2);
        assert_eq!(
            mixed_out.bytes_collected,
            (bytes_1.len() + bytes_2.len()) as u64
        );
        assert!(!store.has_object(&obj_1.id).unwrap());
        assert!(!store.has_object(&obj_2.id).unwrap());
        assert!(!store.has_payload(&obj_1.blob.content_id).unwrap());
        assert!(!store.has_payload(&obj_2.blob.content_id).unwrap());

        // 3. Duplicate protected ID still fails closed atomically with zero deletions.
        let prot_bytes = b"protected-dup-payload";
        let prot_obj = make_signed(53, prot_bytes, "text/plain", &k);
        let prot_id = BlobObjectId::from_envelope_id(prot_obj.id).unwrap();
        store.put_with_bytes(&prot_obj, prot_bytes).unwrap();
        let protected = BTreeSet::from([prot_id]);

        assert!(matches!(
            <BlobObjectStore as BlobGcStorage>::gc_delete_blobs(
                &store,
                &[prot_id, prot_id],
                &protected,
                &BTreeSet::new(),
            ),
            Err(BlobObjectStoreError::BlobPinned { .. })
        ));
        assert!(store.has_object(&prot_obj.id).unwrap());
        assert!(store.has_payload(&prot_obj.blob.content_id).unwrap());
    }
}
