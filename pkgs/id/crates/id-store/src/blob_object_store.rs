//! Persistent `redb` store for `id.blob/v1` graph objects, typed lineage,
//! verified payload deduplication, and GC reachability root export (`IDEA-0450`).
//!
//! Supports metadata-only version traversal ([`BlobObjectStore::put_metadata`],
//! [`BlobObjectStore::heads_of`]) without ever ingesting binary payload bytes,
//! as well as verified BLAKE3 payload storage ([`BlobObjectStore::put_with_bytes`],
//! [`BlobObjectStore::get_verified_bytes`]) and an async bridge to
//! [`ContentStore::ingest`].

use std::collections::BTreeSet;
use std::fmt;
use std::ops::Bound;
use std::path::Path;

use id_core::content_id::raw_content_id;
use id_core::graph::blob_object::{
    BlobLineageEdge, BlobLineageGraph, BlobObjectError, LogicalBlobId, OpenedBlobObject,
    open_blob_object,
};
use id_core::graph::version::HeadView;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use id_core::signed_envelope::{Envelope, EnvelopeError, EnvelopeId};
use id_core::tuple::{TupleEncoder, TupleValue, decode as decode_tuple};
use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};
use thiserror::Error;

use crate::content_store::{BlobBackend, ContentStore, ContentStoreError};

/// Schema version stored in `blob_meta_v1`.
pub const BLOB_STORE_SCHEMA_VERSION: u64 = 1;

const BLOB_META: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("blob_meta_v1");
const BLOB_OBJECTS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("blob_objects_v1");
const BLOB_BY_CONTENT: TableDefinition<'static, &'static [u8], ()> =
    TableDefinition::new("blob_by_content_v1");
const BLOB_BY_LOGICAL: TableDefinition<'static, &'static [u8], ()> =
    TableDefinition::new("blob_by_logical_v1");
const BLOB_LINEAGE: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("blob_lineage_v1");
const BLOB_PAYLOADS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("blob_payloads_v1");
const BLOB_PINS: TableDefinition<'static, &'static [u8], &'static str> =
    TableDefinition::new("blob_pins_v1");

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
    /// Invalid or empty pin reason.
    #[error("pin reason must be 1..=256 non-blank bytes")]
    InvalidPinReason,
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
        }
        txn.commit().map_err(storage_err)?;
        Ok(Self { db })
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
    pub fn pin_content(
        &self,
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
    pub fn unpin_content(
        &self,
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
        Ok(roots)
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
}
