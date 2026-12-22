//! Persistent `redb` store for `id.journal/v1` graph-native journals with
//! anti-spam composite indexing, checkpoint fast-resume, rollback pins, and
//! $O(\log N)$ `skip_prev` bisection (`IDEA-0449`).
//!
//! ## Anti-Spam Index (`gj_by_writer_prev_v1`)
//!
//! Under an accept-all graph store, arbitrary unauthorized peers may ingest
//! thousands of signed entries claiming `prev = [X]`. Every ingested entry is
//! indexed under the composite [`TupleEncoder`] key:
//!
//! `(journal_id, signer_key, prev_id, seq, entry_id)`
//!
//! [`GraphJournalStore::authorized_successors`] and [`GraphJournalStore::open_journal`]
//! scan strictly the prefix `(journal_id, w, prev_id)` for each `w` in the
//! journal's authorized writer set, guaranteeing $O(|\text{WriterSet}|)$ lookup
//! work with zero scan amplification from unauthorized spam.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::ops::Bound;
use std::path::Path;

use id_core::graph::journal::{
    CheckpointTrustPolicy, JournalEntry, JournalError, JournalHighWater, JournalId, JournalMode,
    JournalReplayResult, OpenedJournalCheckpoint, OpenedJournalEntry, OpenedJournalGenesis,
    fold_causal_dag, fold_strict_chain, open_checkpoint, open_checkpoints_batch,
    open_entries_batch, open_entry, open_genesis, verify_checkpoint_attestations,
    verify_checkpoint_chain,
};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use id_core::signed_envelope::{Envelope, EnvelopeError, EnvelopeId};
use id_core::tuple::{TupleEncoder, TupleValue, decode as decode_tuple};
use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};
use thiserror::Error;

/// Schema version stored in `gj_meta_v1`.
pub const JOURNAL_STORE_SCHEMA_VERSION: u64 = 1;

const GJ_META: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("gj_meta_v1");
pub(crate) const GJ_GENESIS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("gj_genesis_v1");
pub(crate) const GJ_ENTRIES: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("gj_entries_v1");
pub(crate) const GJ_BY_WRITER_PREV: TableDefinition<'static, &'static [u8], ()> =
    TableDefinition::new("gj_by_writer_prev_v1");
pub(crate) const GJ_CHECKPOINTS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("gj_checkpoints_v1");
pub(crate) const GJ_HIGH_WATER: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("gj_high_water_v1");
pub(crate) const GJ_HANDOVERS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("gj_handovers_v1");
pub(crate) const GJ_PRUNE_TOMBSTONES: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("gj_prune_tombstones_v1");
pub(crate) const GJ_RETENTION_PINS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("gj_retention_pins_v1");
pub(crate) const GJ_WRITER_FENCES: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("gj_writer_fences_v1");
pub(crate) const GJ_FORK_RESOLUTIONS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("gj_fork_resolutions_v1");
pub(crate) const GJ_FORK_ARCHIVE: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("gj_fork_archive_v1");

const META_SCHEMA_KEY: &str = "schema_version";

/// Outcome of ingesting a signed genesis, entry, or checkpoint envelope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IngestOutcome {
    /// Record was newly stored.
    Inserted,
    /// Identical record was already present (idempotent).
    AlreadyPresent,
}

/// Error returned by [`GraphJournalStore`].
#[derive(Debug, Error)]
pub enum GraphJournalStoreError {
    /// Underlying `redb` storage error.
    #[error("graph journal store storage error: {0}")]
    Storage(String),
    /// Journal contract, quorum, fork, or rollback error.
    #[error("journal contract error: {0}")]
    Journal(#[from] JournalError),
    /// Signed envelope decode/verification error.
    #[error("journal envelope error: {0}")]
    Envelope(#[from] EnvelopeError),
    /// Referenced journal genesis is not present in the store.
    #[error("journal genesis not found: {0:?}")]
    GenesisNotFound(JournalId),
    /// Conflicting bytes already stored under the same envelope ID.
    #[error("conflicting record bytes stored for {0:?}")]
    Conflict(EnvelopeId),
    /// Unsupported on-disk schema version.
    #[error("unsupported graph journal store schema version {0}")]
    UnsupportedSchema(u64),
    /// Entry author key has been durably fenced by a signed fork resolution (`IDEA-0656`).
    #[error("writer key is durably fenced for journal {journal_id:?}")]
    WriterKeyFenced {
        /// Journal where the writer is fenced.
        journal_id: JournalId,
        /// Fenced Ed25519 verifying key bytes.
        signer: [u8; 32],
    },
    /// Entry sequence number lies inside an already-pruned historical prefix (`IDEA-0655`).
    #[error(
        "entry seq {seq} lies inside pruned prefix <= {pruned_through_seq} for journal {journal_id:?}"
    )]
    EntryAlreadyPruned {
        /// Journal whose prefix has been pruned.
        journal_id: JournalId,
        /// Rejected entry sequence number.
        seq: u64,
        /// Highest pruned sequence number.
        pruned_through_seq: u64,
    },
    /// Requested full-chain audit or historical target is unavailable because the prefix was pruned.
    #[error("journal {journal_id:?} prefix has been pruned through seq {pruned_through_seq}")]
    PrefixPruned {
        /// Journal whose prefix has been pruned.
        journal_id: JournalId,
        /// Highest pruned sequence number.
        pruned_through_seq: u64,
    },
    /// On-disk maintenance state failed verification or tamper checks.
    #[error("corrupt graph journal maintenance state: {0}")]
    CorruptMaintenanceState(String),
}

pub(crate) fn storage_err(err: impl fmt::Display) -> GraphJournalStoreError {
    GraphJournalStoreError::Storage(err.to_string())
}

pub(crate) fn verify_stored_envelope_digest(
    env: &Envelope,
    expected_digest: [u8; DIGEST_BYTES],
) -> Result<EnvelopeId, GraphJournalStoreError> {
    let id = env.id(HashProfile::RawBlake3_256)?;
    if *id.content_id().digest() != expected_digest {
        return Err(GraphJournalStoreError::Conflict(
            EnvelopeId::from_content_id(ContentId::new(
                HashProfile::RawBlake3_256,
                expected_digest,
            )),
        ));
    }
    Ok(id)
}

/// Persistent `redb` store for `id.journal/v1` journals.
pub struct GraphJournalStore {
    db: Database,
}

impl fmt::Debug for GraphJournalStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GraphJournalStore").finish_non_exhaustive()
    }
}

impl GraphJournalStore {
    /// Open or create a [`GraphJournalStore`] at `path`, initializing all tables
    /// and verifying schema version compatibility.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, GraphJournalStoreError> {
        let db = Database::create(path).map_err(storage_err)?;
        let txn = db.begin_write().map_err(storage_err)?;
        {
            let mut meta = txn.open_table(GJ_META).map_err(storage_err)?;
            let existing = meta
                .get(META_SCHEMA_KEY)
                .map_err(storage_err)?
                .map(|g| g.value().to_vec());
            match existing {
                None => {
                    meta.insert(
                        META_SCHEMA_KEY,
                        JOURNAL_STORE_SCHEMA_VERSION.to_be_bytes().as_slice(),
                    )
                    .map_err(storage_err)?;
                }
                Some(bytes) => {
                    let arr = <[u8; 8]>::try_from(bytes.as_slice())
                        .map_err(|_err| GraphJournalStoreError::UnsupportedSchema(0))?;
                    let version = u64::from_be_bytes(arr);
                    if version != JOURNAL_STORE_SCHEMA_VERSION {
                        return Err(GraphJournalStoreError::UnsupportedSchema(version));
                    }
                }
            }
            let _ = txn.open_table(GJ_GENESIS).map_err(storage_err)?;
            let _ = txn.open_table(GJ_ENTRIES).map_err(storage_err)?;
            let _ = txn.open_table(GJ_BY_WRITER_PREV).map_err(storage_err)?;
            let _ = txn.open_table(GJ_CHECKPOINTS).map_err(storage_err)?;
            let _ = txn.open_table(GJ_HIGH_WATER).map_err(storage_err)?;
            let _ = txn.open_table(GJ_HANDOVERS).map_err(storage_err)?;
            let _ = txn.open_table(GJ_PRUNE_TOMBSTONES).map_err(storage_err)?;
            let _ = txn.open_table(GJ_RETENTION_PINS).map_err(storage_err)?;
            let _ = txn.open_table(GJ_WRITER_FENCES).map_err(storage_err)?;
            let _ = txn.open_table(GJ_FORK_RESOLUTIONS).map_err(storage_err)?;
            let _ = txn.open_table(GJ_FORK_ARCHIVE).map_err(storage_err)?;
        }
        txn.commit().map_err(storage_err)?;
        Ok(Self { db })
    }

    /// Borrow the lifecycle maintenance facade for witness handovers, prefix
    /// pruning, retention pins, and fork reconciliation (`IDEA-0655`, `IDEA-0656`).
    #[must_use]
    pub const fn maintenance(
        &self,
    ) -> crate::graph_journal_maintenance::GraphJournalMaintenanceStore<'_> {
        crate::graph_journal_maintenance::GraphJournalMaintenanceStore::new(self)
    }

    /// Verify both maintenance table integrity (handovers, prune tombstones,
    /// retention pins, writer fences, fork resolutions, archived envelopes) and
    /// full journal replay under `trust_policy`.
    pub fn verify_integrity(
        &self,
        starting_id: &JournalId,
        trust_policy: CheckpointTrustPolicy,
    ) -> Result<JournalReplayResult, GraphJournalStoreError> {
        crate::graph_journal_maintenance::verify_journal_integrity_impl(
            self,
            starting_id,
            trust_policy,
        )
    }

    pub(crate) fn begin_write(&self) -> Result<redb::WriteTransaction, GraphJournalStoreError> {
        self.db.begin_write().map_err(storage_err)
    }

    pub(crate) fn begin_read(&self) -> Result<redb::ReadTransaction, GraphJournalStoreError> {
        self.db.begin_read().map_err(storage_err)
    }

    /// Persist a verified [`OpenedJournalGenesis`] (idempotent on exact match,
    /// rejects conflicting genesis bytes under the same ID).
    pub fn put_genesis(
        &self,
        genesis: &OpenedJournalGenesis,
    ) -> Result<IngestOutcome, GraphJournalStoreError> {
        let env_bytes = genesis.envelope.canonical_bytes()?;
        let verified = open_genesis(Envelope::decode(&env_bytes)?, &ProfileDispatch::default())?;
        if verified.id != genesis.id {
            return Err(GraphJournalStoreError::Conflict(genesis.id));
        }

        let id_bytes = verified.id.content_id().digest();
        let txn = self.db.begin_write().map_err(storage_err)?;
        let outcome = {
            let mut table = txn.open_table(GJ_GENESIS).map_err(storage_err)?;
            if let Some(existing) = table.get(id_bytes.as_slice()).map_err(storage_err)? {
                if existing.value() != env_bytes.as_slice() {
                    return Err(GraphJournalStoreError::Conflict(verified.id));
                }
                IngestOutcome::AlreadyPresent
            } else {
                table
                    .insert(id_bytes.as_slice(), env_bytes.as_slice())
                    .map_err(storage_err)?;
                IngestOutcome::Inserted
            }
        };
        txn.commit().map_err(storage_err)?;
        Ok(outcome)
    }

    /// Retrieve and re-verify a stored [`OpenedJournalGenesis`].
    pub fn get_genesis(
        &self,
        journal_id: &JournalId,
    ) -> Result<Option<OpenedJournalGenesis>, GraphJournalStoreError> {
        let read = self.db.begin_read().map_err(storage_err)?;
        let table = read.open_table(GJ_GENESIS).map_err(storage_err)?;
        let Some(guard) = table
            .get(journal_id.content_id().digest().as_slice())
            .map_err(storage_err)?
        else {
            return Ok(None);
        };
        let opened = open_genesis(
            Envelope::decode(guard.value())?,
            &ProfileDispatch::default(),
        )?;
        if opened.id != *journal_id {
            return Err(GraphJournalStoreError::Conflict(*journal_id));
        }
        Ok(Some(opened))
    }

    /// Accept-all ingestion of a cryptographically valid [`OpenedJournalEntry`].
    ///
    /// Indexes every `prev_id` under `(journal_id, signer_key, prev_id, seq, entry_id)`
    /// in `gj_by_writer_prev_v1` so unauthorized entries never slow down
    /// [`Self::authorized_successors`] or [`Self::open_journal`].
    pub fn ingest_entry(
        &self,
        entry: &OpenedJournalEntry,
    ) -> Result<IngestOutcome, GraphJournalStoreError> {
        let env_bytes = entry.envelope.canonical_bytes()?;
        let verified = open_entry(Envelope::decode(&env_bytes)?, &ProfileDispatch::default())?;
        if verified.id != entry.id {
            return Err(GraphJournalStoreError::Conflict(entry.id));
        }

        let entry_id_bytes = verified.id.content_id().digest();
        let journal_id_bytes = verified.entry.journal_id.content_id().digest();
        let signer_key = verified.signer_key();
        let seq_i64 = i64::try_from(verified.entry.seq).unwrap_or(i64::MAX);

        let txn = self.db.begin_write().map_err(storage_err)?;
        crate::graph_journal_maintenance::check_ingest_allowed_in_txn(
            &txn,
            &verified.entry.journal_id,
            signer_key,
            verified.entry.seq,
        )?;
        let outcome = {
            let mut entries = txn.open_table(GJ_ENTRIES).map_err(storage_err)?;
            if let Some(existing) = entries
                .get(entry_id_bytes.as_slice())
                .map_err(storage_err)?
            {
                if existing.value() != env_bytes.as_slice() {
                    return Err(GraphJournalStoreError::Conflict(verified.id));
                }
                IngestOutcome::AlreadyPresent
            } else {
                entries
                    .insert(entry_id_bytes.as_slice(), env_bytes.as_slice())
                    .map_err(storage_err)?;
                let mut idx = txn.open_table(GJ_BY_WRITER_PREV).map_err(storage_err)?;
                for prev in &verified.entry.prev {
                    let key = TupleEncoder::new()
                        .bytes(journal_id_bytes)
                        .bytes(signer_key)
                        .bytes(prev.content_id().digest())
                        .int(seq_i64)
                        .bytes(entry_id_bytes)
                        .build();
                    idx.insert(key.as_slice(), ()).map_err(storage_err)?;
                }
                IngestOutcome::Inserted
            }
        };
        txn.commit().map_err(storage_err)?;
        Ok(outcome)
    }

    /// Batch-verify and atomically ingest multiple [`OpenedJournalEntry`] records
    /// in a single `redb` write transaction (`IDEA-0558`).
    ///
    /// Verifies every encoded envelope via [`open_entries_batch`] (weak-key
    /// guard + multi-scalar Ed25519 batch verify + deterministic fallback)
    /// BEFORE opening the write transaction.
    pub fn ingest_entries_batch(
        &self,
        entries: &[OpenedJournalEntry],
    ) -> Result<Vec<IngestOutcome>, GraphJournalStoreError> {
        if entries.is_empty() {
            return Ok(Vec::new());
        }
        let mut encoded_bytes = Vec::with_capacity(entries.len());
        let mut decoded_envelopes = Vec::with_capacity(entries.len());
        for entry in entries {
            let env_bytes = entry.envelope.canonical_bytes()?;
            decoded_envelopes.push(Envelope::decode(&env_bytes)?);
            encoded_bytes.push(env_bytes);
        }

        let verified = open_entries_batch(decoded_envelopes, &ProfileDispatch::default())?;
        for (expected, opened) in entries.iter().zip(verified.iter()) {
            if opened.id != expected.id {
                return Err(GraphJournalStoreError::Conflict(expected.id));
            }
        }

        let txn = self.db.begin_write().map_err(storage_err)?;
        for opened in &verified {
            crate::graph_journal_maintenance::check_ingest_allowed_in_txn(
                &txn,
                &opened.entry.journal_id,
                opened.signer_key(),
                opened.entry.seq,
            )?;
        }
        let mut outcomes = Vec::with_capacity(verified.len());
        {
            let mut entries_tbl = txn.open_table(GJ_ENTRIES).map_err(storage_err)?;
            let mut idx_tbl = txn.open_table(GJ_BY_WRITER_PREV).map_err(storage_err)?;
            for (opened, env_bytes) in verified.iter().zip(encoded_bytes.iter()) {
                let entry_id_bytes = opened.id.content_id().digest();
                let outcome = if let Some(existing) = entries_tbl
                    .get(entry_id_bytes.as_slice())
                    .map_err(storage_err)?
                {
                    if existing.value() != env_bytes.as_slice() {
                        return Err(GraphJournalStoreError::Conflict(opened.id));
                    }
                    IngestOutcome::AlreadyPresent
                } else {
                    entries_tbl
                        .insert(entry_id_bytes.as_slice(), env_bytes.as_slice())
                        .map_err(storage_err)?;
                    let journal_id_bytes = opened.entry.journal_id.content_id().digest();
                    let signer_key = opened.signer_key();
                    let seq_i64 = i64::try_from(opened.entry.seq).unwrap_or(i64::MAX);
                    for prev in &opened.entry.prev {
                        let key = TupleEncoder::new()
                            .bytes(journal_id_bytes)
                            .bytes(signer_key)
                            .bytes(prev.content_id().digest())
                            .int(seq_i64)
                            .bytes(entry_id_bytes)
                            .build();
                        idx_tbl.insert(key.as_slice(), ()).map_err(storage_err)?;
                    }
                    IngestOutcome::Inserted
                };
                outcomes.push(outcome);
            }
        }
        txn.commit().map_err(storage_err)?;
        Ok(outcomes)
    }

    /// Retrieve and re-verify a single stored [`OpenedJournalEntry`] by ID.
    pub fn get_entry(
        &self,
        entry_id: &EnvelopeId,
    ) -> Result<Option<OpenedJournalEntry>, GraphJournalStoreError> {
        let read = self.db.begin_read().map_err(storage_err)?;
        let entries = read.open_table(GJ_ENTRIES).map_err(storage_err)?;
        let Some(guard) = entries
            .get(entry_id.content_id().digest().as_slice())
            .map_err(storage_err)?
        else {
            return Ok(None);
        };
        let opened = open_entry(
            Envelope::decode(guard.value())?,
            &ProfileDispatch::default(),
        )?;
        if opened.id != *entry_id {
            return Err(GraphJournalStoreError::Conflict(*entry_id));
        }
        Ok(Some(opened))
    }

    /// Persist a verified [`OpenedJournalCheckpoint`] indexed under
    /// `(journal_id, checkpoint_seq, checkpoint_id)`.
    pub fn ingest_checkpoint(
        &self,
        checkpoint: &OpenedJournalCheckpoint,
    ) -> Result<IngestOutcome, GraphJournalStoreError> {
        let env_bytes = checkpoint.envelope.canonical_bytes()?;
        let verified = open_checkpoint(Envelope::decode(&env_bytes)?, &ProfileDispatch::default())?;
        if verified.id != checkpoint.id {
            return Err(GraphJournalStoreError::Conflict(checkpoint.id));
        }

        let seq_i64 = i64::try_from(verified.checkpoint.checkpoint_seq).unwrap_or(i64::MAX);
        let key = TupleEncoder::new()
            .bytes(verified.checkpoint.journal_id.content_id().digest())
            .int(seq_i64)
            .bytes(verified.id.content_id().digest())
            .build();

        let txn = self.db.begin_write().map_err(storage_err)?;
        let outcome = {
            let mut table = txn.open_table(GJ_CHECKPOINTS).map_err(storage_err)?;
            if let Some(existing) = table.get(key.as_slice()).map_err(storage_err)? {
                if existing.value() != env_bytes.as_slice() {
                    return Err(GraphJournalStoreError::Conflict(verified.id));
                }
                IngestOutcome::AlreadyPresent
            } else {
                table
                    .insert(key.as_slice(), env_bytes.as_slice())
                    .map_err(storage_err)?;
                IngestOutcome::Inserted
            }
        };
        txn.commit().map_err(storage_err)?;
        Ok(outcome)
    }

    /// List all checkpoints stored for `journal_id` in ascending `(checkpoint_seq, checkpoint_id)` order.
    ///
    /// Batch-verifies all stored checkpoint envelopes via [`open_checkpoints_batch`].
    pub fn list_checkpoints(
        &self,
        journal_id: &JournalId,
    ) -> Result<Vec<OpenedJournalCheckpoint>, GraphJournalStoreError> {
        let read = self.db.begin_read().map_err(storage_err)?;
        let table = read.open_table(GJ_CHECKPOINTS).map_err(storage_err)?;
        let prefix = TupleEncoder::new()
            .bytes(journal_id.content_id().digest())
            .build();
        let dispatch = ProfileDispatch::default();
        let mut raw_envelopes = Vec::new();
        for row in table
            .range((Bound::Included(prefix.as_slice()), Bound::Unbounded))
            .map_err(storage_err)?
        {
            let (k, v) = row.map_err(storage_err)?;
            let key_bytes = k.value();
            if !key_bytes.starts_with(&prefix) {
                break;
            }
            let env = Envelope::decode(v.value())?;
            let decoded = decode_tuple(key_bytes).map_err(storage_err)?;
            if let Some(TupleValue::Bytes(cid)) = decoded.get(2)
                && let Ok(digest) = <[u8; DIGEST_BYTES]>::try_from(cid.as_slice())
            {
                verify_stored_envelope_digest(&env, digest)?;
            }
            raw_envelopes.push(env);
        }
        Ok(open_checkpoints_batch(raw_envelopes, &dispatch)?)
    }

    /// Query direct successors of `prev_id` in `journal_id` authored strictly by
    /// keys in `writers`.
    ///
    /// Scans only the exact composite prefixes `(journal_id, w, prev_id)` in
    /// `gj_by_writer_prev_v1` — $O(|\text{writers}|)$ prefix probes regardless of
    /// how many unauthorized spam entries exist under `prev_id` — and batch-verifies
    /// all matched envelopes via [`open_entries_batch`].
    pub fn authorized_successors(
        &self,
        journal_id: &JournalId,
        writers: &BTreeSet<[u8; 32]>,
        prev_id: &EnvelopeId,
    ) -> Result<Vec<OpenedJournalEntry>, GraphJournalStoreError> {
        let read = self.db.begin_read().map_err(storage_err)?;
        let idx = read.open_table(GJ_BY_WRITER_PREV).map_err(storage_err)?;
        let entries = read.open_table(GJ_ENTRIES).map_err(storage_err)?;
        let dispatch = ProfileDispatch::default();

        let journal_bytes = journal_id.content_id().digest();
        let prev_bytes = prev_id.content_id().digest();
        let mut seen = BTreeSet::new();
        let mut raw_envelopes = Vec::new();

        for writer in writers {
            let prefix = TupleEncoder::new()
                .bytes(journal_bytes)
                .bytes(writer)
                .bytes(prev_bytes)
                .build();
            for row in idx
                .range((Bound::Included(prefix.as_slice()), Bound::Unbounded))
                .map_err(storage_err)?
            {
                let (k, _) = row.map_err(storage_err)?;
                let key_bytes = k.value();
                if !key_bytes.starts_with(&prefix) {
                    break;
                }
                let decoded = decode_tuple(key_bytes).map_err(storage_err)?;
                if let Some(TupleValue::Bytes(eid)) = decoded.get(4)
                    && let Ok(digest) = <[u8; DIGEST_BYTES]>::try_from(eid.as_slice())
                    && seen.insert(digest)
                    && let Some(guard) = entries.get(digest.as_slice()).map_err(storage_err)?
                {
                    let env = Envelope::decode(guard.value())?;
                    verify_stored_envelope_digest(&env, digest)?;
                    raw_envelopes.push(env);
                }
            }
        }
        Ok(open_entries_batch(raw_envelopes, &dispatch)?)
    }

    /// Pin a local monotonic [`JournalHighWater`] for `journal_id`.
    ///
    /// Rejects any rollback (`hw.seq < existing.seq`) or equivocation at the
    /// same sequence (`hw.seq == existing.seq` with differing ID/accumulator).
    pub fn pin_high_water(
        &self,
        journal_id: &JournalId,
        hw: JournalHighWater,
    ) -> Result<(), GraphJournalStoreError> {
        let key = journal_id.content_id().digest();
        let encoded = hw.to_cbor_bytes()?;
        let txn = self.db.begin_write().map_err(storage_err)?;
        {
            let mut table = txn.open_table(GJ_HIGH_WATER).map_err(storage_err)?;
            if let Some(existing_guard) = table.get(key.as_slice()).map_err(storage_err)? {
                let existing = JournalHighWater::from_cbor_bytes(existing_guard.value())?;
                if hw.seq < existing.seq {
                    return Err(JournalError::RollbackDetected {
                        pinned_seq: existing.seq,
                        detail: format!(
                            "cannot lower high-water pin from {} to {}",
                            existing.seq, hw.seq
                        ),
                    }
                    .into());
                }
                if hw.seq == existing.seq && hw != existing {
                    return Err(JournalError::RollbackDetected {
                        pinned_seq: existing.seq,
                        detail: "conflicting entry/accumulator at already-pinned high-water seq"
                            .to_owned(),
                    }
                    .into());
                }
            }
            table
                .insert(key.as_slice(), encoded.as_slice())
                .map_err(storage_err)?;
        }
        txn.commit().map_err(storage_err)?;
        Ok(())
    }

    /// Read the locally pinned [`JournalHighWater`] for `journal_id`, if any.
    pub fn get_high_water(
        &self,
        journal_id: &JournalId,
    ) -> Result<Option<JournalHighWater>, GraphJournalStoreError> {
        let read = self.db.begin_read().map_err(storage_err)?;
        let table = read.open_table(GJ_HIGH_WATER).map_err(storage_err)?;
        let Some(guard) = table
            .get(journal_id.content_id().digest().as_slice())
            .map_err(storage_err)?
        else {
            return Ok(None);
        };
        Ok(Some(JournalHighWater::from_cbor_bytes(guard.value())?))
    }

    /// Open and verify a journal from `starting_id` up to `latest_id` (or tip)
    /// under `trust_policy`.
    ///
    /// - Uses ONLY the anti-spam index `gj_by_writer_prev_v1` to walk authorized
    ///   writers' entries (zero scan amplification from unauthorized spam).
    /// - Under [`CheckpointTrustPolicy::TrustedQuorum`] for `StrictChain`, verifies
    ///   the checkpoint chain and resumes from the newest applicable checkpoint in
    ///   $O(K)$ tail hops instead of walking all $N$ historical entries.
    /// - Enforces local rollback pins ([`Self::pin_high_water`]) and freezes cleanly
    ///   with [`id_core::graph::journal::JournalStatus::Forked`] on equivocation.
    pub fn open_journal(
        &self,
        starting_id: &JournalId,
        latest_id: Option<&EnvelopeId>,
        trust_policy: CheckpointTrustPolicy,
    ) -> Result<JournalReplayResult, GraphJournalStoreError> {
        let genesis = self
            .get_genesis(starting_id)?
            .ok_or(GraphJournalStoreError::GenesisNotFound(*starting_id))?;
        if crate::graph_journal_maintenance::has_maintenance_state(&self.db, starting_id)? {
            return crate::graph_journal_maintenance::open_journal_with_maintenance(
                self,
                &genesis,
                latest_id,
                trust_policy,
            );
        }
        let local_hw = self.get_high_water(starting_id)?;
        let writers = &genesis.genesis.initial_writer_set.writers;

        match genesis.genesis.mode {
            JournalMode::StrictChain => {
                let selected_cp: Option<OpenedJournalCheckpoint> = if trust_policy
                    == CheckpointTrustPolicy::TrustedQuorum
                    && genesis.genesis.checkpoint_policy.quorum_m > 0
                {
                    let attested: Vec<OpenedJournalCheckpoint> = self
                        .list_checkpoints(starting_id)?
                        .into_iter()
                        .filter(|cp| verify_checkpoint_attestations(cp, &genesis).is_ok())
                        .collect();
                    if attested.is_empty() {
                        None
                    } else {
                        verify_checkpoint_chain(&attested, &genesis)?;
                        if let Some(hw) = local_hw.as_ref() {
                            for cp in &attested {
                                if cp.checkpoint.checkpoint_seq == hw.seq
                                    && (cp.checkpoint.entry_id != hw.entry_id
                                        || cp.checkpoint.chain_acc_hash != hw.chain_acc_hash)
                                {
                                    return Err(JournalError::RollbackDetected {
                                            pinned_seq: hw.seq,
                                            detail: "checkpoint at pinned high-water seq disagrees with local pin"
                                                .to_owned(),
                                        }
                                        .into());
                                }
                            }
                        }
                        let target_seq_cap = match latest_id {
                            Some(tid) if *tid == genesis.id => Some(0),
                            Some(tid) => self.get_entry(tid)?.map(|e| e.entry.seq),
                            None => None,
                        };
                        attested.into_iter().rev().find(|cp| {
                            target_seq_cap.is_none_or(|cap| cp.checkpoint.checkpoint_seq <= cap)
                        })
                    }
                } else {
                    None
                };

                // Collect ALL raw envelopes referenced from the anti-spam index
                // in a single read transaction, enforcing storage key-digest
                // integrity + payload digest verification immediately, and
                // batch-verifying EVERY fetched envelope via `open_entries_batch`
                // BEFORE filtering or folding so tampered `entry.seq` or payload
                // bytes can NEVER silently prune or truncate cold replay (IDEA-0558).
                let dispatch = ProfileDispatch::default();
                let expected_epoch = genesis.genesis.initial_writer_set.epoch;
                let anchor = selected_cp
                    .as_ref()
                    .map_or(genesis.id, |cp| cp.checkpoint.entry_id);
                let mut cur = anchor;
                let mut cur_seq = selected_cp
                    .as_ref()
                    .map_or(0u64, |cp| cp.checkpoint.checkpoint_seq);
                let mut visited_ids: BTreeSet<[u8; DIGEST_BYTES]> = BTreeSet::new();
                visited_ids.insert(*anchor.content_id().digest());
                let mut seen_fetched: BTreeSet<[u8; DIGEST_BYTES]> = BTreeSet::new();
                let mut chain_ids: BTreeSet<[u8; DIGEST_BYTES]> = BTreeSet::new();
                let mut raw_envelopes: Vec<Envelope> = Vec::new();

                {
                    let read = self.db.begin_read().map_err(storage_err)?;
                    let idx = read.open_table(GJ_BY_WRITER_PREV).map_err(storage_err)?;
                    let entries = read.open_table(GJ_ENTRIES).map_err(storage_err)?;
                    let journal_bytes = starting_id.content_id().digest();

                    loop {
                        if latest_id.is_some_and(|t| *t == cur) {
                            break;
                        }
                        let prev_bytes = cur.content_id().digest();
                        let mut seen_step = BTreeSet::new();
                        let mut step_candidates: Vec<(EnvelopeId, u64, Envelope)> = Vec::new();
                        let mut step_ignored: Vec<([u8; DIGEST_BYTES], Envelope)> = Vec::new();

                        for writer in writers {
                            let prefix = TupleEncoder::new()
                                .bytes(journal_bytes)
                                .bytes(writer)
                                .bytes(prev_bytes)
                                .build();
                            for row in idx
                                .range((Bound::Included(prefix.as_slice()), Bound::Unbounded))
                                .map_err(storage_err)?
                            {
                                let (k, _) = row.map_err(storage_err)?;
                                let key_bytes = k.value();
                                if !key_bytes.starts_with(&prefix) {
                                    break;
                                }
                                let decoded = decode_tuple(key_bytes).map_err(storage_err)?;
                                if let Some(TupleValue::Bytes(eid)) = decoded.get(4)
                                    && let Ok(digest) =
                                        <[u8; DIGEST_BYTES]>::try_from(eid.as_slice())
                                    && seen_step.insert(digest)
                                    && let Some(guard) =
                                        entries.get(digest.as_slice()).map_err(storage_err)?
                                {
                                    let env = Envelope::decode(guard.value())?;
                                    let id = verify_stored_envelope_digest(&env, digest)?;
                                    env.verify_metadata_and_payload(&dispatch)?;
                                    let entry = JournalEntry::from_payload(&env.payload)?;
                                    if entry.seq == cur_seq.saturating_add(1)
                                        && entry.writer_set_epoch == expected_epoch
                                        && entry.validate_for_mode(JournalMode::StrictChain).is_ok()
                                    {
                                        step_candidates.push((id, entry.seq, env));
                                    } else {
                                        step_ignored.push((digest, env));
                                    }
                                }
                            }
                        }

                        match step_candidates.len() {
                            0 => {
                                for (digest, env) in step_ignored {
                                    if seen_fetched.insert(digest) {
                                        raw_envelopes.push(env);
                                    }
                                }
                                break;
                            }
                            1 => {
                                let Some((only_id, only_seq, only_env)) =
                                    step_candidates.into_iter().next()
                                else {
                                    break;
                                };
                                let only_digest = *only_id.content_id().digest();
                                if !visited_ids.insert(only_digest) {
                                    for (digest, env) in step_ignored {
                                        if seen_fetched.insert(digest) {
                                            raw_envelopes.push(env);
                                        }
                                    }
                                    break;
                                }
                                cur = only_id;
                                cur_seq = only_seq;
                                chain_ids.insert(only_digest);
                                if seen_fetched.insert(only_digest) {
                                    raw_envelopes.push(only_env);
                                }
                                for (digest, env) in step_ignored {
                                    if seen_fetched.insert(digest) {
                                        raw_envelopes.push(env);
                                    }
                                }
                            }
                            _ => {
                                // Equivocation: pass all conflicting envelopes through batch
                                // verification and then to fold_strict_chain for JournalForkProof.
                                for (cand_id, _, env) in step_candidates {
                                    let d = *cand_id.content_id().digest();
                                    chain_ids.insert(d);
                                    if seen_fetched.insert(d) {
                                        raw_envelopes.push(env);
                                    }
                                }
                                for (digest, env) in step_ignored {
                                    if seen_fetched.insert(digest) {
                                        raw_envelopes.push(env);
                                    }
                                }
                                break;
                            }
                        }
                    }
                }

                let verified_all = open_entries_batch(raw_envelopes, &dispatch)?;
                let collected: Vec<OpenedJournalEntry> = verified_all
                    .into_iter()
                    .filter(|opened| chain_ids.contains(opened.id.content_id().digest()))
                    .collect();
                Ok(fold_strict_chain(
                    &genesis,
                    &collected,
                    latest_id,
                    selected_cp.as_ref(),
                    local_hw.as_ref(),
                    trust_policy,
                )?)
            }
            JournalMode::CausalDag => {
                // BFS forward strictly through `gj_by_writer_prev_v1` in a single
                // read transaction, enforcing storage key-digest and payload
                // integrity immediately, then batch-verifying ALL collected
                // envelopes via `open_entries_batch` BEFORE folding (IDEA-0558).
                let dispatch = ProfileDispatch::default();
                let mut visited_nodes: BTreeSet<[u8; DIGEST_BYTES]> = BTreeSet::new();
                let mut queue: VecDeque<EnvelopeId> = VecDeque::new();
                let mut raw_by_id: BTreeMap<[u8; DIGEST_BYTES], Envelope> = BTreeMap::new();

                visited_nodes.insert(*genesis.id.content_id().digest());
                queue.push_back(genesis.id);

                {
                    let read = self.db.begin_read().map_err(storage_err)?;
                    let idx = read.open_table(GJ_BY_WRITER_PREV).map_err(storage_err)?;
                    let entries = read.open_table(GJ_ENTRIES).map_err(storage_err)?;
                    let journal_bytes = starting_id.content_id().digest();

                    while let Some(node_id) = queue.pop_front() {
                        let prev_bytes = node_id.content_id().digest();
                        for writer in writers {
                            let prefix = TupleEncoder::new()
                                .bytes(journal_bytes)
                                .bytes(writer)
                                .bytes(prev_bytes)
                                .build();
                            for row in idx
                                .range((Bound::Included(prefix.as_slice()), Bound::Unbounded))
                                .map_err(storage_err)?
                            {
                                let (k, _) = row.map_err(storage_err)?;
                                let key_bytes = k.value();
                                if !key_bytes.starts_with(&prefix) {
                                    break;
                                }
                                let decoded = decode_tuple(key_bytes).map_err(storage_err)?;
                                if let Some(TupleValue::Bytes(eid)) = decoded.get(4)
                                    && let Ok(digest) =
                                        <[u8; DIGEST_BYTES]>::try_from(eid.as_slice())
                                    && let Some(guard) =
                                        entries.get(digest.as_slice()).map_err(storage_err)?
                                {
                                    let env = Envelope::decode(guard.value())?;
                                    let id = verify_stored_envelope_digest(&env, digest)?;
                                    env.verify_metadata_and_payload(&dispatch)?;
                                    raw_by_id.entry(digest).or_insert(env);
                                    if visited_nodes.insert(digest) {
                                        queue.push_back(id);
                                    }
                                }
                            }
                        }
                    }
                }

                let raw_envelopes: Vec<Envelope> = raw_by_id.into_values().collect();
                let collected = open_entries_batch(raw_envelopes, &dispatch)?;
                Ok(fold_causal_dag(
                    &genesis,
                    &collected,
                    latest_id,
                    local_hw.as_ref(),
                )?)
            }
        }
    }

    /// Locate the entry at `target_seq` starting from `tip_id` in $O(\log N)$
    /// hops using `skip_prev` links (falling back to `prev[0]` when `skip_prev`
    /// would overshoot `target_seq`).
    pub fn bisect_to_seq(
        &self,
        starting_id: &JournalId,
        tip_id: &EnvelopeId,
        target_seq: u64,
    ) -> Result<Option<OpenedJournalEntry>, GraphJournalStoreError> {
        Ok(self
            .bisect_to_seq_with_hops(starting_id, tip_id, target_seq)?
            .map(|(entry, _)| entry))
    }

    /// Like [`Self::bisect_to_seq`], also returning the exact number of link hops
    /// traversed for empirical $O(\log N)$ verification.
    pub fn bisect_to_seq_with_hops(
        &self,
        starting_id: &JournalId,
        tip_id: &EnvelopeId,
        target_seq: u64,
    ) -> Result<Option<(OpenedJournalEntry, usize)>, GraphJournalStoreError> {
        if target_seq == 0 {
            return Ok(None);
        }
        let genesis = self
            .get_genesis(starting_id)?
            .ok_or(GraphJournalStoreError::GenesisNotFound(*starting_id))?;
        if crate::graph_journal_maintenance::has_maintenance_state(&self.db, starting_id)? {
            return crate::graph_journal_maintenance::bisect_to_seq_with_maintenance(
                self, &genesis, tip_id, target_seq,
            );
        }
        let writers = &genesis.genesis.initial_writer_set.writers;
        let expected_epoch = genesis.genesis.initial_writer_set.epoch;

        let Some(mut cur) = self.get_entry(tip_id)? else {
            return Ok(None);
        };
        if cur.entry.journal_id != *starting_id
            || !writers.contains(cur.signer_key())
            || cur.entry.writer_set_epoch != expected_epoch
        {
            return Ok(None);
        }
        if cur.entry.seq < target_seq {
            return Ok(None);
        }

        let mut hops = 0usize;
        while cur.entry.seq > target_seq {
            let next_id = match cur.entry.skip_prev {
                Some((skip_seq, skip_id)) if skip_seq >= target_seq => skip_id,
                _ => {
                    let Some(p) = cur.entry.prev.first().copied() else {
                        return Ok(None);
                    };
                    p
                }
            };
            if next_id == *starting_id {
                return Ok(None);
            }
            let Some(next_entry) = self.get_entry(&next_id)? else {
                return Ok(None);
            };
            if next_entry.entry.journal_id != *starting_id
                || !writers.contains(next_entry.signer_key())
                || next_entry.entry.writer_set_epoch != expected_epoch
                || next_entry.entry.seq >= cur.entry.seq
            {
                return Ok(None);
            }
            cur = next_entry;
            hops = hops.saturating_add(1);
        }

        if cur.entry.seq == target_seq {
            Ok(Some((cur, hops)))
        } else {
            Ok(None)
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;
    use id_core::canonical_cbor::{Value, encode_canonical};
    use id_core::content_id::raw_content_id;
    use id_core::graph::blob_object::{
        BlobEncryptionProfile, BlobObjectV1, BlobResidencyScope, DEFAULT_BAO_CHUNK_LOG,
        LogicalBlobId,
    };
    use id_core::graph::journal::{
        JournalCheckpoint, JournalCheckpointPolicy, JournalEntry, JournalGenesis, JournalPayload,
        JournalScope, JournalStatus, VerificationMode, WitnessAttestation, WriterSetSpec,
        advance_chain_acc, expected_skip_target, genesis_chain_acc,
    };
    use id_core::signed_envelope::LogicalGraphId;
    use tempfile::tempdir;

    use crate::blob_object_store::BlobObjectStore;

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn inline_cbor(n: u64) -> JournalPayload {
        JournalPayload::InlineCbor(encode_canonical(&Value::UInt(n)).unwrap())
    }

    #[test]
    fn anti_spam_1000_unauthorized_entries_ignored_in_o_writer_set() {
        let dir = tempdir().unwrap();
        let store = GraphJournalStore::open(dir.path().join("j.redb")).unwrap();
        let graph = LogicalGraphId::new([1u8; 32]);
        let writer = key(1);

        let genesis = JournalGenesis {
            scope: JournalScope::WorldRun {
                world_id: "w1".to_owned(),
                run_id: "r1".to_owned(),
            },
            mode: JournalMode::StrictChain,
            app_module_hash: raw_content_id(b"mod"),
            initial_writer_set: WriterSetSpec {
                epoch: 0,
                writers: BTreeSet::from([writer.verifying_key().to_bytes()]),
            },
            checkpoint_policy: JournalCheckpointPolicy {
                max_entries: 10,
                quorum_m: 0,
                witness_keys: BTreeSet::new(),
            },
        }
        .sign(graph, "ctx", "writer", &writer)
        .unwrap();
        assert_eq!(
            store.put_genesis(&genesis).unwrap(),
            IngestOutcome::Inserted
        );
        assert_eq!(
            store.put_genesis(&genesis).unwrap(),
            IngestOutcome::AlreadyPresent
        );

        let e1 = JournalEntry {
            journal_id: genesis.id,
            seq: 1,
            prev: vec![genesis.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor(1),
        }
        .sign(graph, "ctx", "writer", &writer)
        .unwrap();
        store.ingest_entry(&e1).unwrap();

        // Flood 1,000 valid signed entries from unauthorized attacker keys all claiming prev = [e1.id]!
        for i in 0..1_000u32 {
            let mut seed = [0u8; 32];
            seed[0..4].copy_from_slice(&(i + 100).to_be_bytes());
            let attacker = SigningKey::from_bytes(&seed);
            let spam = JournalEntry {
                journal_id: genesis.id,
                seq: 2,
                prev: vec![e1.id],
                skip_prev: None,
                writer_set_epoch: 0,
                payload: inline_cbor(u64::from(i)),
            }
            .sign(graph, "ctx", "attacker", &attacker)
            .unwrap();
            store.ingest_entry(&spam).unwrap();
        }

        let e2 = JournalEntry {
            journal_id: genesis.id,
            seq: 2,
            prev: vec![e1.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor(2),
        }
        .sign(graph, "ctx", "writer", &writer)
        .unwrap();
        store.ingest_entry(&e2).unwrap();

        // authorized_successors returns ONLY e2 (zero spam returned!).
        let succs = store
            .authorized_successors(
                &genesis.id,
                &genesis.genesis.initial_writer_set.writers,
                &e1.id,
            )
            .unwrap();
        assert_eq!(succs.len(), 1);
        assert_eq!(succs[0].id, e2.id);

        let replay = store
            .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
            .unwrap();
        assert_eq!(replay.applied_entries.len(), 2);
        assert!(matches!(
            replay.status,
            JournalStatus::Clean { head_seq: 2, .. }
        ));
    }

    #[test]
    fn twenty_entry_chained_checkpoints_fast_resume_vs_cold_audit_and_rollback_pin() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("cp.redb");
        let blob_store = BlobObjectStore::open(dir.path().join("blobs.redb")).unwrap();
        let store = GraphJournalStore::open(&db_path).unwrap();

        let graph = LogicalGraphId::new([2u8; 32]);
        let writer = key(10);
        let w1 = key(21);
        let w2 = key(22);
        let w3 = key(23);

        let genesis = JournalGenesis {
            scope: JournalScope::Composite {
                world_id: "w".to_owned(),
                user_id: "u".to_owned(),
                session_id: "s".to_owned(),
            },
            mode: JournalMode::StrictChain,
            app_module_hash: raw_content_id(b"app-v1"),
            initial_writer_set: WriterSetSpec {
                epoch: 0,
                writers: BTreeSet::from([writer.verifying_key().to_bytes()]),
            },
            checkpoint_policy: JournalCheckpointPolicy {
                max_entries: 5,
                quorum_m: 2,
                witness_keys: BTreeSet::from([
                    w1.verifying_key().to_bytes(),
                    w2.verifying_key().to_bytes(),
                    w3.verifying_key().to_bytes(),
                ]),
            },
        }
        .sign(graph, "ctx", "writer", &writer)
        .unwrap();
        store.put_genesis(&genesis).unwrap();

        // Cross-contract BlobObjectV1 referenced from both JournalPayload::BlobRef and state_snapshot!
        let snap_bytes = b"snapshot-state-at-seq-15";
        let snap_blob = BlobObjectV1 {
            logical_id: LogicalBlobId::new([55u8; 32]),
            content_id: raw_content_id(snap_bytes),
            bao_chunk_log: DEFAULT_BAO_CHUNK_LOG,
            byte_len: snap_bytes.len() as u64,
            media_type: "application/octet-stream".to_owned(),
            encryption: BlobEncryptionProfile::Plaintext,
            residency_scope: BlobResidencyScope::Unscoped,
            metadata: None,
        }
        .sign(graph, "ctx", "writer", &writer)
        .unwrap();
        blob_store.put_with_bytes(&snap_blob, snap_bytes).unwrap();

        let mut prev_id = genesis.id;
        let mut acc = genesis_chain_acc(&genesis.id);
        let mut prev_cp_id: Option<EnvelopeId> = None;
        let mut entries_by_seq: BTreeMap<u64, OpenedJournalEntry> = BTreeMap::new();
        let mut acc_by_seq: BTreeMap<u64, [u8; DIGEST_BYTES]> = BTreeMap::new();

        for seq in 1..=20u64 {
            let skip_prev = expected_skip_target(seq).map(|t| (t, entries_by_seq[&t].id));
            let payload = if seq == 10 {
                JournalPayload::BlobRef(snap_blob.id)
            } else {
                inline_cbor(seq)
            };
            let entry = JournalEntry {
                journal_id: genesis.id,
                seq,
                prev: vec![prev_id],
                skip_prev,
                writer_set_epoch: 0,
                payload,
            }
            .sign(graph, "ctx", "writer", &writer)
            .unwrap();
            store.ingest_entry(&entry).unwrap();
            acc = advance_chain_acc(&acc, &entry.id);
            prev_id = entry.id;
            entries_by_seq.insert(seq, entry.clone());
            acc_by_seq.insert(seq, acc);

            if seq == 5 || seq == 10 || seq == 15 {
                let mut cp = JournalCheckpoint {
                    journal_id: genesis.id,
                    checkpoint_seq: seq,
                    entry_id: entry.id,
                    prev_checkpoint_id: prev_cp_id,
                    chain_acc_hash: acc,
                    state_snapshot: (seq == 15).then_some(snap_blob.id),
                    witness_sigs: vec![],
                };
                let digest = cp.attestation_digest();
                cp.witness_sigs = vec![
                    WitnessAttestation::sign(&w1, &digest),
                    WitnessAttestation::sign(&w2, &digest),
                ];
                let opened_cp = cp.sign(graph, "ctx", "writer", &writer).unwrap();
                store.ingest_checkpoint(&opened_cp).unwrap();
                prev_cp_id = Some(opened_cp.id);
            }
        }

        // Cold FullChainOnly audits all 20 entries; TrustedQuorum resumes from seq 15 validating only 16..=20!
        let cold = store
            .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
            .unwrap();
        let fast = store
            .open_journal(&genesis.id, None, CheckpointTrustPolicy::TrustedQuorum)
            .unwrap();
        assert_eq!(cold.applied_entries.len(), 20);
        assert_eq!(fast.applied_entries.len(), 5);
        assert_eq!(fast.applied_entries[0].entry.seq, 16);

        let (cold_acc, fast_acc) = match (&cold.status, &fast.status) {
            (
                JournalStatus::Clean {
                    head_seq: 20,
                    chain_acc_hash: ca,
                    verified_mode: VerificationMode::FullChainVerified,
                    ..
                },
                JournalStatus::Clean {
                    head_seq: 20,
                    chain_acc_hash: fa,
                    verified_mode:
                        VerificationMode::CheckpointTrusted {
                            checkpoint_seq: 15, ..
                        },
                    ..
                },
            ) => (*ca, *fa),
            other => panic!("unexpected statuses: {other:?}"),
        };
        assert_eq!(cold_acc, fast_acc);

        // Pin local high-water at seq 10, then verify rollback to seq 8 is rejected!
        store
            .pin_high_water(
                &genesis.id,
                JournalHighWater {
                    seq: 10,
                    entry_id: entries_by_seq[&10].id,
                    chain_acc_hash: acc_by_seq[&10],
                },
            )
            .unwrap();
        assert!(matches!(
            store.open_journal(
                &genesis.id,
                Some(&entries_by_seq[&8].id),
                CheckpointTrustPolicy::FullChainOnly,
            ),
            Err(GraphJournalStoreError::Journal(
                JournalError::RollbackDetected { pinned_seq: 10, .. }
            ))
        ));

        // Cross-journal checkpoint splice rejected!
        let genesis_b = JournalGenesis {
            scope: JournalScope::User {
                account_id: "acc-b".to_owned(),
                app_id: "app-b".to_owned(),
            },
            mode: JournalMode::StrictChain,
            app_module_hash: raw_content_id(b"app-b"),
            initial_writer_set: WriterSetSpec {
                epoch: 0,
                writers: BTreeSet::from([writer.verifying_key().to_bytes()]),
            },
            checkpoint_policy: JournalCheckpointPolicy {
                max_entries: 5,
                quorum_m: 1,
                witness_keys: BTreeSet::from([w1.verifying_key().to_bytes()]),
            },
        }
        .sign(graph, "ctx", "writer", &writer)
        .unwrap();
        let bad_cp_for_a = JournalCheckpoint {
            journal_id: genesis_b.id,
            checkpoint_seq: 1,
            entry_id: entries_by_seq[&1].id,
            prev_checkpoint_id: None,
            chain_acc_hash: acc_by_seq[&1],
            state_snapshot: None,
            witness_sigs: vec![],
        }
        .sign(graph, "ctx", "writer", &writer)
        .unwrap();
        assert!(matches!(
            verify_checkpoint_attestations(&bad_cp_for_a, &genesis),
            Err(JournalError::JournalMismatch { .. })
        ));

        // Restart durability: re-open from disk and confirm high-water pin & fast-resume intact.
        drop(store);
        let reopened = GraphJournalStore::open(&db_path).unwrap();
        assert_eq!(
            reopened.get_high_water(&genesis.id).unwrap().unwrap().seq,
            10
        );
        let fast2 = reopened
            .open_journal(&genesis.id, None, CheckpointTrustPolicy::TrustedQuorum)
            .unwrap();
        assert_eq!(fast2.applied_entries.len(), 5);
    }

    #[test]
    fn sixty_four_entry_skip_prev_bisection_achieves_log_n_hops() {
        let dir = tempdir().unwrap();
        let store = GraphJournalStore::open(dir.path().join("bisect.redb")).unwrap();
        let graph = LogicalGraphId::new([9u8; 32]);
        let writer = key(7);

        let genesis = JournalGenesis {
            scope: JournalScope::Session {
                session_id: "bisect-64".to_owned(),
            },
            mode: JournalMode::StrictChain,
            app_module_hash: raw_content_id(b"app-bisect"),
            initial_writer_set: WriterSetSpec {
                epoch: 0,
                writers: BTreeSet::from([writer.verifying_key().to_bytes()]),
            },
            checkpoint_policy: JournalCheckpointPolicy {
                max_entries: 16,
                quorum_m: 0,
                witness_keys: BTreeSet::new(),
            },
        }
        .sign(graph, "ctx", "writer", &writer)
        .unwrap();
        store.put_genesis(&genesis).unwrap();

        let mut by_seq: BTreeMap<u64, OpenedJournalEntry> = BTreeMap::new();
        let mut prev_id = genesis.id;
        for seq in 1..=64u64 {
            let skip_prev = expected_skip_target(seq).map(|t| (t, by_seq[&t].id));
            let entry = JournalEntry {
                journal_id: genesis.id,
                seq,
                prev: vec![prev_id],
                skip_prev,
                writer_set_epoch: 0,
                payload: inline_cbor(seq),
            }
            .sign(graph, "ctx", "writer", &writer)
            .unwrap();
            store.ingest_entry(&entry).unwrap();
            prev_id = entry.id;
            by_seq.insert(seq, entry);
        }

        let tip = by_seq[&64].id;
        // Key logarithmic targets hit in <= 7 hops!
        for target in [1u64, 2, 4, 8, 16, 32, 48, 56, 60, 62, 63, 64] {
            let (found, hops) = store
                .bisect_to_seq_with_hops(&genesis.id, &tip, target)
                .unwrap()
                .unwrap();
            assert_eq!(found.id, by_seq[&target].id);
            assert!(
                hops <= 7,
                "target {target} took {hops} hops (expected <= 7)"
            );
        }
        // Every single seq 1..=64 is reachable in O(log N) <= 10 hops (vs 63 linear).
        for target in 1..=64u64 {
            let (found, hops) = store
                .bisect_to_seq_with_hops(&genesis.id, &tip, target)
                .unwrap()
                .unwrap();
            assert_eq!(found.id, by_seq[&target].id);
            assert!(hops <= 10, "target {target} took {hops} hops");
        }
    }

    #[test]
    fn causal_dag_store_open_journal_and_equivocation_freeze() {
        let dir = tempdir().unwrap();
        let store = GraphJournalStore::open(dir.path().join("dag.redb")).unwrap();
        let graph = LogicalGraphId::new([12u8; 32]);
        let a = key(31);
        let b = key(32);

        let genesis = JournalGenesis {
            scope: JournalScope::User {
                account_id: "team".to_owned(),
                app_id: "notes".to_owned(),
            },
            mode: JournalMode::CausalDag,
            app_module_hash: raw_content_id(b"notes-dag"),
            initial_writer_set: WriterSetSpec {
                epoch: 0,
                writers: BTreeSet::from([
                    a.verifying_key().to_bytes(),
                    b.verifying_key().to_bytes(),
                ]),
            },
            checkpoint_policy: JournalCheckpointPolicy {
                max_entries: 10,
                quorum_m: 0,
                witness_keys: BTreeSet::new(),
            },
        }
        .sign(graph, "ctx", "a", &a)
        .unwrap();
        store.put_genesis(&genesis).unwrap();

        let ea = JournalEntry {
            journal_id: genesis.id,
            seq: 1,
            prev: vec![genesis.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor(100),
        }
        .sign(graph, "ctx", "a", &a)
        .unwrap();
        let eb = JournalEntry {
            journal_id: genesis.id,
            seq: 1,
            prev: vec![genesis.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor(200),
        }
        .sign(graph, "ctx", "b", &b)
        .unwrap();
        let merge = JournalEntry {
            journal_id: genesis.id,
            seq: 2,
            prev: vec![ea.id, eb.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor(300),
        }
        .sign(graph, "ctx", "a", &a)
        .unwrap();

        for e in [&ea, &eb, &merge] {
            store.ingest_entry(e).unwrap();
        }
        let clean = store
            .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
            .unwrap();
        assert_eq!(clean.applied_entries.len(), 3);
        assert!(matches!(
            clean.status,
            JournalStatus::Clean { head_seq: 2, .. }
        ));

        // Now ingest an equivocating entry from author A at seq=1 -> store freezes with Forked!
        let ea_fork = JournalEntry {
            journal_id: genesis.id,
            seq: 1,
            prev: vec![genesis.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor(999),
        }
        .sign(graph, "ctx", "a", &a)
        .unwrap();
        store.ingest_entry(&ea_fork).unwrap();

        let forked = store
            .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
            .unwrap();
        assert!(matches!(
            forked.status,
            JournalStatus::Forked { fork_seq: 1, .. }
        ));
    }

    #[test]
    fn strict_chain_open_journal_ignores_wrong_epoch_and_multi_prev_entries() {
        let dir = tempdir().unwrap();
        let store = GraphJournalStore::open(dir.path().join("trunc.redb")).unwrap();
        let graph = LogicalGraphId::new([14u8; 32]);
        let writer = key(61);

        let genesis = JournalGenesis {
            scope: JournalScope::WorldRun {
                world_id: "w-trunc".to_owned(),
                run_id: "r-trunc".to_owned(),
            },
            mode: JournalMode::StrictChain,
            app_module_hash: raw_content_id(b"mod-trunc"),
            initial_writer_set: WriterSetSpec {
                epoch: 0,
                writers: BTreeSet::from([writer.verifying_key().to_bytes()]),
            },
            checkpoint_policy: JournalCheckpointPolicy {
                max_entries: 10,
                quorum_m: 0,
                witness_keys: BTreeSet::new(),
            },
        }
        .sign(graph, "ctx", "w", &writer)
        .unwrap();
        store.put_genesis(&genesis).unwrap();

        let e1 = JournalEntry {
            journal_id: genesis.id,
            seq: 1,
            prev: vec![genesis.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor(1),
        }
        .sign(graph, "ctx", "w", &writer)
        .unwrap();
        let e2 = JournalEntry {
            journal_id: genesis.id,
            seq: 2,
            prev: vec![e1.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor(2),
        }
        .sign(graph, "ctx", "w", &writer)
        .unwrap();
        let e3 = JournalEntry {
            journal_id: genesis.id,
            seq: 3,
            prev: vec![e2.id],
            skip_prev: Some((1, e1.id)),
            writer_set_epoch: 0,
            payload: inline_cbor(3),
        }
        .sign(graph, "ctx", "w", &writer)
        .unwrap();

        let e1_wrong_epoch = JournalEntry {
            journal_id: genesis.id,
            seq: 1,
            prev: vec![genesis.id],
            skip_prev: None,
            writer_set_epoch: 99,
            payload: inline_cbor(991),
        }
        .sign(graph, "ctx", "w", &writer)
        .unwrap();
        let e2_multi_prev = JournalEntry {
            journal_id: genesis.id,
            seq: 2,
            prev: vec![e1.id, e1_wrong_epoch.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor(992),
        }
        .sign(graph, "ctx", "w", &writer)
        .unwrap();

        for e in [&e1, &e2, &e3, &e1_wrong_epoch, &e2_multi_prev] {
            store.ingest_entry(e).unwrap();
        }

        let res = store
            .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
            .unwrap();
        assert_eq!(res.applied_entries.len(), 3);
        assert!(matches!(
            res.status,
            JournalStatus::Clean {
                head_seq: 3,
                ref heads,
                ..
            } if heads.as_slice() == [e3.id]
        ));
    }

    #[test]
    fn trusted_quorum_rejects_hw_conflict_and_ignores_unattested_checkpoint_dos() {
        let dir = tempdir().unwrap();
        let store = GraphJournalStore::open(dir.path().join("quorum.redb")).unwrap();
        let graph = LogicalGraphId::new([15u8; 32]);
        let writer = key(71);
        let w1 = key(72);
        let w2 = key(73);
        let rogue = key(74);

        let make_genesis = |run_id: &str| {
            JournalGenesis {
                scope: JournalScope::WorldRun {
                    world_id: "w-q".to_owned(),
                    run_id: run_id.to_owned(),
                },
                mode: JournalMode::StrictChain,
                app_module_hash: raw_content_id(b"mod-q"),
                initial_writer_set: WriterSetSpec {
                    epoch: 0,
                    writers: BTreeSet::from([writer.verifying_key().to_bytes()]),
                },
                checkpoint_policy: JournalCheckpointPolicy {
                    max_entries: 5,
                    quorum_m: 2,
                    witness_keys: BTreeSet::from([
                        w1.verifying_key().to_bytes(),
                        w2.verifying_key().to_bytes(),
                    ]),
                },
            }
            .sign(graph, "ctx", "w", &writer)
            .unwrap()
        };

        // Part A: Defect 3 E2E — conflicting quorum checkpoint at hw.seq (and chained cp@2)
        let g_hw = make_genesis("run-hw-conflict");
        store.put_genesis(&g_hw).unwrap();
        let e1_honest = JournalEntry {
            journal_id: g_hw.id,
            seq: 1,
            prev: vec![g_hw.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor(1),
        }
        .sign(graph, "ctx", "w", &writer)
        .unwrap();
        let e1_evil = JournalEntry {
            journal_id: g_hw.id,
            seq: 1,
            prev: vec![g_hw.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor(2),
        }
        .sign(graph, "ctx", "w", &writer)
        .unwrap();
        let e2_evil = JournalEntry {
            journal_id: g_hw.id,
            seq: 2,
            prev: vec![e1_evil.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor(3),
        }
        .sign(graph, "ctx", "w", &writer)
        .unwrap();
        store.ingest_entry(&e1_honest).unwrap();

        let acc0 = genesis_chain_acc(&g_hw.id);
        let acc1_honest = advance_chain_acc(&acc0, &e1_honest.id);
        let acc1_evil = advance_chain_acc(&acc0, &e1_evil.id);
        let acc2_evil = advance_chain_acc(&acc1_evil, &e2_evil.id);
        store
            .pin_high_water(
                &g_hw.id,
                JournalHighWater {
                    seq: 1,
                    entry_id: e1_honest.id,
                    chain_acc_hash: acc1_honest,
                },
            )
            .unwrap();

        let mut cp_evil_1 = JournalCheckpoint {
            journal_id: g_hw.id,
            checkpoint_seq: 1,
            entry_id: e1_evil.id,
            chain_acc_hash: acc1_evil,
            prev_checkpoint_id: None,
            state_snapshot: None,
            witness_sigs: vec![],
        };
        let d_evil_1 = cp_evil_1.attestation_digest();
        cp_evil_1
            .witness_sigs
            .push(WitnessAttestation::sign(&w1, &d_evil_1));
        cp_evil_1
            .witness_sigs
            .push(WitnessAttestation::sign(&w2, &d_evil_1));
        let cp_evil_1 = cp_evil_1.sign(graph, "ctx", "w", &writer).unwrap();
        store.ingest_checkpoint(&cp_evil_1).unwrap();

        assert!(matches!(
            store.open_journal(&g_hw.id, None, CheckpointTrustPolicy::TrustedQuorum),
            Err(GraphJournalStoreError::Journal(
                JournalError::RollbackDetected { pinned_seq: 1, .. }
            ))
        ));

        // Even with a second chained quorum checkpoint at seq=2, store-level cross-check catches seq=1!
        let mut cp_evil_2 = JournalCheckpoint {
            journal_id: g_hw.id,
            checkpoint_seq: 2,
            entry_id: e2_evil.id,
            chain_acc_hash: acc2_evil,
            prev_checkpoint_id: Some(cp_evil_1.id),
            state_snapshot: None,
            witness_sigs: vec![],
        };
        let d_evil_2 = cp_evil_2.attestation_digest();
        cp_evil_2
            .witness_sigs
            .push(WitnessAttestation::sign(&w1, &d_evil_2));
        cp_evil_2
            .witness_sigs
            .push(WitnessAttestation::sign(&w2, &d_evil_2));
        let cp_evil_2 = cp_evil_2.sign(graph, "ctx", "w", &writer).unwrap();
        store.ingest_checkpoint(&cp_evil_2).unwrap();

        assert!(matches!(
            store.open_journal(&g_hw.id, None, CheckpointTrustPolicy::TrustedQuorum),
            Err(GraphJournalStoreError::Journal(
                JournalError::RollbackDetected { pinned_seq: 1, .. }
            ))
        ));

        // Part B: Hardening 1 — unattested/unauthorized/bad-sig checkpoints do NOT DoS TrustedQuorum
        let g_dos = make_genesis("run-dos");
        store.put_genesis(&g_dos).unwrap();
        let mut entries: Vec<OpenedJournalEntry> = Vec::new();
        let mut prev = g_dos.id;
        let mut acc = genesis_chain_acc(&g_dos.id);
        let mut acc_at_5 = acc;
        for seq in 1..=10u64 {
            let skip =
                expected_skip_target(seq).map(|t| (t, entries[usize::try_from(t - 1).unwrap()].id));
            let e = JournalEntry {
                journal_id: g_dos.id,
                seq,
                prev: vec![prev],
                skip_prev: skip,
                writer_set_epoch: 0,
                payload: inline_cbor(seq),
            }
            .sign(graph, "ctx", "w", &writer)
            .unwrap();
            store.ingest_entry(&e).unwrap();
            acc = advance_chain_acc(&acc, &e.id);
            if seq == 5 {
                acc_at_5 = acc;
            }
            prev = e.id;
            entries.push(e);
        }

        // Valid quorum-attested checkpoint at seq=5
        let mut cp5 = JournalCheckpoint {
            journal_id: g_dos.id,
            checkpoint_seq: 5,
            entry_id: entries[4].id,
            chain_acc_hash: acc_at_5,
            prev_checkpoint_id: None,
            state_snapshot: None,
            witness_sigs: vec![],
        };
        let d_cp5 = cp5.attestation_digest();
        cp5.witness_sigs.push(WitnessAttestation::sign(&w1, &d_cp5));
        cp5.witness_sigs.push(WitnessAttestation::sign(&w2, &d_cp5));
        let cp5 = cp5.sign(graph, "ctx", "w", &writer).unwrap();
        store.ingest_checkpoint(&cp5).unwrap();

        // Ingest 3 bogus checkpoints: 0 sigs (seq=3), rogue witness (seq=7), corrupted sig (seq=9)
        let bogus_empty = JournalCheckpoint {
            journal_id: g_dos.id,
            checkpoint_seq: 3,
            entry_id: entries[2].id,
            chain_acc_hash: [0x11; 32],
            prev_checkpoint_id: None,
            state_snapshot: None,
            witness_sigs: vec![],
        }
        .sign(graph, "ctx", "rogue", &rogue)
        .unwrap();
        store.ingest_checkpoint(&bogus_empty).unwrap();

        let mut bogus_rogue = JournalCheckpoint {
            journal_id: g_dos.id,
            checkpoint_seq: 7,
            entry_id: entries[6].id,
            chain_acc_hash: [0x22; 32],
            prev_checkpoint_id: None,
            state_snapshot: None,
            witness_sigs: vec![],
        };
        let d_rogue = bogus_rogue.attestation_digest();
        bogus_rogue
            .witness_sigs
            .push(WitnessAttestation::sign(&rogue, &d_rogue));
        bogus_rogue
            .witness_sigs
            .push(WitnessAttestation::sign(&w1, &d_rogue));
        let bogus_rogue = bogus_rogue.sign(graph, "ctx", "rogue", &rogue).unwrap();
        store.ingest_checkpoint(&bogus_rogue).unwrap();

        let mut bogus_bad_sig = JournalCheckpoint {
            journal_id: g_dos.id,
            checkpoint_seq: 9,
            entry_id: entries[8].id,
            chain_acc_hash: [0x33; 32],
            prev_checkpoint_id: None,
            state_snapshot: None,
            witness_sigs: vec![],
        };
        let d_bad_sig = bogus_bad_sig.attestation_digest();
        let mut att1 = WitnessAttestation::sign(&w1, &d_bad_sig);
        att1.signature[0] ^= 0xff;
        bogus_bad_sig.witness_sigs.push(att1);
        bogus_bad_sig
            .witness_sigs
            .push(WitnessAttestation::sign(&w2, &d_bad_sig));
        let bogus_bad_sig = bogus_bad_sig.sign(graph, "ctx", "rogue", &rogue).unwrap();
        store.ingest_checkpoint(&bogus_bad_sig).unwrap();

        let res_dos = store
            .open_journal(&g_dos.id, None, CheckpointTrustPolicy::TrustedQuorum)
            .unwrap();
        assert_eq!(res_dos.applied_entries.len(), 5);
        assert!(matches!(
            res_dos.status,
            JournalStatus::Clean {
                head_seq: 10,
                verified_mode: VerificationMode::CheckpointTrusted {
                    checkpoint_seq: 5,
                    ..
                },
                ..
            }
        ));

        // Only bogus unattested checkpoint -> falls back cleanly to FullChainVerified
        let g_fallback = make_genesis("run-fallback");
        store.put_genesis(&g_fallback).unwrap();
        let fb_e1 = JournalEntry {
            journal_id: g_fallback.id,
            seq: 1,
            prev: vec![g_fallback.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor(1),
        }
        .sign(graph, "ctx", "w", &writer)
        .unwrap();
        store.ingest_entry(&fb_e1).unwrap();
        let fb_bogus = JournalCheckpoint {
            journal_id: g_fallback.id,
            checkpoint_seq: 1,
            entry_id: fb_e1.id,
            chain_acc_hash: [0x44; 32],
            prev_checkpoint_id: None,
            state_snapshot: None,
            witness_sigs: vec![],
        }
        .sign(graph, "ctx", "rogue", &rogue)
        .unwrap();
        store.ingest_checkpoint(&fb_bogus).unwrap();
        let res_fb = store
            .open_journal(&g_fallback.id, None, CheckpointTrustPolicy::TrustedQuorum)
            .unwrap();
        assert!(matches!(
            res_fb.status,
            JournalStatus::Clean {
                head_seq: 1,
                verified_mode: VerificationMode::FullChainVerified,
                ..
            }
        ));

        // Genuinely quorum-signed broken checkpoint chain still fails closed
        let g_broken = make_genesis("run-broken-chain");
        store.put_genesis(&g_broken).unwrap();
        let mut broken_cp = JournalCheckpoint {
            journal_id: g_broken.id,
            checkpoint_seq: 10,
            entry_id: EnvelopeId::from_content_id(raw_content_id(b"e10")),
            chain_acc_hash: [0x55; 32],
            prev_checkpoint_id: Some(EnvelopeId::from_content_id(raw_content_id(b"missing-cp"))),
            state_snapshot: None,
            witness_sigs: vec![],
        };
        let d_broken = broken_cp.attestation_digest();
        broken_cp
            .witness_sigs
            .push(WitnessAttestation::sign(&w1, &d_broken));
        broken_cp
            .witness_sigs
            .push(WitnessAttestation::sign(&w2, &d_broken));
        let broken_cp = broken_cp.sign(graph, "ctx", "w", &writer).unwrap();
        store.ingest_checkpoint(&broken_cp).unwrap();
        assert!(matches!(
            store.open_journal(&g_broken.id, None, CheckpointTrustPolicy::TrustedQuorum),
            Err(GraphJournalStoreError::Journal(
                JournalError::BrokenCheckpointChain(_)
            ))
        ));
    }

    #[test]
    fn batch_cold_replay_150_entries_strict_and_dag_and_disk_corruption_pinpoint() {
        let dir = tempdir().unwrap();
        let store = GraphJournalStore::open(dir.path().join("batch_replay.redb")).unwrap();
        let graph = LogicalGraphId::new([0x33; 32]);
        let w1 = SigningKey::from_bytes(&[0x41; 32]);
        let w2 = SigningKey::from_bytes(&[0x42; 32]);

        // 1. StrictChain cold replay with 150 entries (> 128 default batch chunk).
        let g_strict = JournalGenesis {
            scope: JournalScope::WorldRun {
                world_id: "world-batch".to_owned(),
                run_id: "strict-150".to_owned(),
            },
            mode: JournalMode::StrictChain,
            app_module_hash: raw_content_id(b"app-strict-150"),
            initial_writer_set: WriterSetSpec {
                epoch: 0,
                writers: BTreeSet::from([w1.verifying_key().to_bytes()]),
            },
            checkpoint_policy: JournalCheckpointPolicy {
                max_entries: 64,
                quorum_m: 0,
                witness_keys: BTreeSet::new(),
            },
        }
        .sign(graph, "ctx", "w1", &w1)
        .unwrap();
        store.put_genesis(&g_strict).unwrap();

        let mut entries = Vec::with_capacity(150);
        let mut prev = g_strict.id;
        for seq in 1..=150u64 {
            let e = JournalEntry {
                journal_id: g_strict.id,
                seq,
                prev: vec![prev],
                skip_prev: None,
                writer_set_epoch: 0,
                payload: inline_cbor(seq),
            }
            .sign(graph, "ctx", "w1", &w1)
            .unwrap();
            prev = e.id;
            entries.push(e);
        }

        // Batch ingest atomically, then confirm idempotent re-ingest.
        let outcomes = store.ingest_entries_batch(&entries).unwrap();
        assert_eq!(outcomes.len(), 150);
        assert!(outcomes.iter().all(|o| *o == IngestOutcome::Inserted));
        let outcomes_dup = store.ingest_entries_batch(&entries).unwrap();
        assert!(
            outcomes_dup
                .iter()
                .all(|o| *o == IngestOutcome::AlreadyPresent)
        );

        let replayed = store
            .open_journal(&g_strict.id, None, CheckpointTrustPolicy::FullChainOnly)
            .unwrap();
        assert!(matches!(
            replayed.status,
            JournalStatus::Clean {
                head_seq: 150,
                verified_mode: VerificationMode::FullChainVerified,
                ..
            }
        ));
        assert_eq!(replayed.applied_entries.len(), 150);

        // 2. CausalDag cold replay with 150 entries across 2 writers (> 128 chunk).
        let g_dag = JournalGenesis {
            scope: JournalScope::WorldRun {
                world_id: "world-batch".to_owned(),
                run_id: "dag-150".to_owned(),
            },
            mode: JournalMode::CausalDag,
            app_module_hash: raw_content_id(b"app-dag-150"),
            initial_writer_set: WriterSetSpec {
                epoch: 0,
                writers: BTreeSet::from([
                    w1.verifying_key().to_bytes(),
                    w2.verifying_key().to_bytes(),
                ]),
            },
            checkpoint_policy: JournalCheckpointPolicy {
                max_entries: 64,
                quorum_m: 0,
                witness_keys: BTreeSet::new(),
            },
        }
        .sign(graph, "ctx", "w1", &w1)
        .unwrap();
        store.put_genesis(&g_dag).unwrap();

        let mut dag_entries = Vec::with_capacity(150);
        let mut p1 = g_dag.id;
        let mut p2 = g_dag.id;
        for seq in 1..=75u64 {
            let e1 = JournalEntry {
                journal_id: g_dag.id,
                seq,
                prev: vec![p1],
                skip_prev: None,
                writer_set_epoch: 0,
                payload: inline_cbor(seq * 2),
            }
            .sign(graph, "ctx", "w1", &w1)
            .unwrap();
            p1 = e1.id;
            dag_entries.push(e1);

            let e2 = JournalEntry {
                journal_id: g_dag.id,
                seq,
                prev: vec![p2],
                skip_prev: None,
                writer_set_epoch: 0,
                payload: inline_cbor(seq * 2 + 1),
            }
            .sign(graph, "ctx", "w2", &w2)
            .unwrap();
            p2 = e2.id;
            dag_entries.push(e2);
        }
        store.ingest_entries_batch(&dag_entries).unwrap();
        let dag_replay = store
            .open_journal(&g_dag.id, None, CheckpointTrustPolicy::FullChainOnly)
            .unwrap();
        assert!(matches!(
            dag_replay.status,
            JournalStatus::Clean { head_seq: 75, .. }
        ));
        assert_eq!(dag_replay.applied_entries.len(), 150);

        // 3. Inject a forged-signature envelope validly indexed under its own
        // content ID at entry #135 (index 134, second chunk!) so storage-key
        // digest and payload-digest checks pass and ONLY open_entries_batch's
        // multi-scalar + bisected verify_strict fallback pinpoints index 134!
        let target_idx = 134usize;
        let target_id = entries[target_idx].id;
        let prev_id = entries[target_idx - 1].id;
        let mut forged_env = entries[target_idx].envelope.clone();
        // Borrow valid signature bytes from entry 0 so R/S pre-checks pass.
        forged_env.signature = entries[0].envelope.signature;
        let forged_id = forged_env.id(HashProfile::RawBlake3_256).unwrap();
        let forged_bytes = forged_env.canonical_bytes().unwrap();
        let old_idx_key = TupleEncoder::new()
            .bytes(g_strict.id.content_id().digest())
            .bytes(entries[target_idx].signer_key())
            .bytes(prev_id.content_id().digest())
            .int(i64::try_from(entries[target_idx].entry.seq).unwrap())
            .bytes(target_id.content_id().digest())
            .build();
        let new_idx_key = TupleEncoder::new()
            .bytes(g_strict.id.content_id().digest())
            .bytes(entries[target_idx].signer_key())
            .bytes(prev_id.content_id().digest())
            .int(i64::try_from(entries[target_idx].entry.seq).unwrap())
            .bytes(forged_id.content_id().digest())
            .build();
        {
            let txn = store.db.begin_write().unwrap();
            {
                let mut tbl = txn.open_table(GJ_ENTRIES).unwrap();
                tbl.insert(
                    forged_id.content_id().digest().as_slice(),
                    forged_bytes.as_slice(),
                )
                .unwrap();
                let mut idx = txn.open_table(GJ_BY_WRITER_PREV).unwrap();
                idx.remove(old_idx_key.as_slice()).unwrap();
                idx.insert(new_idx_key.as_slice(), ()).unwrap();
            }
            txn.commit().unwrap();
        }
        let err = store
            .open_journal(&g_strict.id, None, CheckpointTrustPolicy::FullChainOnly)
            .unwrap_err();
        assert!(
            matches!(
                err,
                GraphJournalStoreError::Journal(JournalError::BatchItemFailed {
                    index: 134,
                    ref source,
                }) if matches!(**source, JournalError::Envelope(EnvelopeError::BadSignature))
            ),
            "expected deterministic BatchItemFailed(134, BadSignature), got {err:?}"
        );

        // 4. In-place GJ_ENTRIES overwrite (digest != key) fails immediately with Conflict!
        let orig_bytes = entries[target_idx].envelope.canonical_bytes().unwrap();
        {
            let txn = store.db.begin_write().unwrap();
            {
                let mut idx = txn.open_table(GJ_BY_WRITER_PREV).unwrap();
                idx.remove(new_idx_key.as_slice()).unwrap();
                idx.insert(old_idx_key.as_slice(), ()).unwrap();
                let mut tbl = txn.open_table(GJ_ENTRIES).unwrap();
                tbl.remove(forged_id.content_id().digest().as_slice())
                    .unwrap();
                tbl.insert(
                    target_id.content_id().digest().as_slice(),
                    forged_bytes.as_slice(),
                )
                .unwrap();
            }
            txn.commit().unwrap();
        }
        let conflict_err = store
            .open_journal(&g_strict.id, None, CheckpointTrustPolicy::FullChainOnly)
            .unwrap_err();
        assert!(
            matches!(conflict_err, GraphJournalStoreError::Conflict(id) if id == target_id),
            "expected Conflict({target_id:?}), got {conflict_err:?}"
        );
        // Restore original bytes and verify clean replay recovers.
        {
            let txn = store.db.begin_write().unwrap();
            {
                let mut tbl = txn.open_table(GJ_ENTRIES).unwrap();
                tbl.insert(
                    target_id.content_id().digest().as_slice(),
                    orig_bytes.as_slice(),
                )
                .unwrap();
            }
            txn.commit().unwrap();
        }
        assert_eq!(
            store
                .open_journal(&g_strict.id, None, CheckpointTrustPolicy::FullChainOnly)
                .unwrap()
                .applied_entries
                .len(),
            150
        );
    }

    #[test]
    fn disk_tamper_sig_payload_and_seq_at_first_mid_last_rejected_in_strict_and_dag() {
        // Probe D3 permanent regression: tampering `signature`, inline `payload`,
        // or `entry.seq` at positions 0, middle, and last under BOTH StrictChain
        // and CausalDag must fail closed (never silently truncate to Empty/Clean!).
        let graph = LogicalGraphId::new([0x61; 32]);
        let writer = SigningKey::from_bytes(&[0x62; 32]);

        for mode in [JournalMode::StrictChain, JournalMode::CausalDag] {
            let dir = tempdir().unwrap();
            let store = GraphJournalStore::open(dir.path().join("probe_d3.redb")).unwrap();
            let genesis = JournalGenesis {
                scope: JournalScope::WorldRun {
                    world_id: "probe-d3".to_owned(),
                    run_id: format!("{mode:?}"),
                },
                mode,
                app_module_hash: raw_content_id(b"probe-d3-mod"),
                initial_writer_set: WriterSetSpec {
                    epoch: 0,
                    writers: BTreeSet::from([writer.verifying_key().to_bytes()]),
                },
                checkpoint_policy: JournalCheckpointPolicy {
                    max_entries: 64,
                    quorum_m: 0,
                    witness_keys: BTreeSet::new(),
                },
            }
            .sign(graph, "ctx", "w", &writer)
            .unwrap();
            store.put_genesis(&genesis).unwrap();

            let count = 15usize;
            let mut entries = Vec::with_capacity(count);
            let mut prev = genesis.id;
            for seq in 1..=(count as u64) {
                let e = JournalEntry {
                    journal_id: genesis.id,
                    seq,
                    prev: vec![prev],
                    skip_prev: None,
                    writer_set_epoch: 0,
                    payload: inline_cbor(seq * 10),
                }
                .sign(graph, "ctx", "w", &writer)
                .unwrap();
                prev = e.id;
                entries.push(e);
            }
            store.ingest_entries_batch(&entries).unwrap();
            assert_eq!(
                store
                    .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
                    .unwrap()
                    .applied_entries
                    .len(),
                count
            );

            for pos in [0usize, count / 2, count - 1] {
                let target_id = entries[pos].id;
                let orig_bytes = entries[pos].envelope.canonical_bytes().unwrap();

                // (a) Tampered signature in-place.
                let mut bad_sig_env = entries[pos].envelope.clone();
                bad_sig_env.signature[0] ^= 0xff;
                let bad_sig_bytes = bad_sig_env.canonical_bytes().unwrap();

                // (b) Tampered inline payload data in-place.
                let mut bad_payload_entry = entries[pos].entry.clone();
                bad_payload_entry.payload = inline_cbor(999_999);
                let mut bad_payload_env = entries[pos].envelope.clone();
                bad_payload_env.payload = bad_payload_entry.payload_bytes().unwrap();
                let bad_payload_bytes = bad_payload_env.canonical_bytes().unwrap();

                // (c) Tampered entry.seq in-place (the exact Probe D3 silent-truncation exploit!).
                let mut bad_seq_entry = entries[pos].entry.clone();
                bad_seq_entry.seq += 1;
                let mut bad_seq_env = entries[pos].envelope.clone();
                bad_seq_env.payload = bad_seq_entry.payload_bytes().unwrap();
                let bad_seq_bytes = bad_seq_env.canonical_bytes().unwrap();

                for (label, tampered_bytes) in [
                    ("signature", bad_sig_bytes),
                    ("inline_payload", bad_payload_bytes),
                    ("entry_seq", bad_seq_bytes),
                ] {
                    {
                        let txn = store.db.begin_write().unwrap();
                        {
                            let mut tbl = txn.open_table(GJ_ENTRIES).unwrap();
                            tbl.insert(
                                target_id.content_id().digest().as_slice(),
                                tampered_bytes.as_slice(),
                            )
                            .unwrap();
                        }
                        txn.commit().unwrap();
                    }
                    let err = store
                        .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
                        .unwrap_err();
                    assert!(
                        matches!(err, GraphJournalStoreError::Conflict(id) if id == target_id),
                        "mode={mode:?} pos={pos} tamper={label} must fail closed with Conflict({target_id:?}), got {err:?}"
                    );
                    let prev_for_pos = if pos == 0 {
                        genesis.id
                    } else {
                        entries[pos - 1].id
                    };
                    let succ_err = store
                        .authorized_successors(
                            &genesis.id,
                            &genesis.genesis.initial_writer_set.writers,
                            &prev_for_pos,
                        )
                        .unwrap_err();
                    assert!(
                        matches!(succ_err, GraphJournalStoreError::Conflict(id) if id == target_id),
                        "authorized_successors must fail closed on mode={mode:?} pos={pos} tamper={label}, got {succ_err:?}"
                    );

                    // Restore original entry bytes before next case.
                    {
                        let txn = store.db.begin_write().unwrap();
                        {
                            let mut tbl = txn.open_table(GJ_ENTRIES).unwrap();
                            tbl.insert(
                                target_id.content_id().digest().as_slice(),
                                orig_bytes.as_slice(),
                            )
                            .unwrap();
                        }
                        txn.commit().unwrap();
                    }
                }

                // (d) Under StrictChain, even if an attacker updates body.payload_id +
                // body.payload_length AND re-indexes the tampered-seq envelope under its
                // own content digest in GJ_ENTRIES + GJ_BY_WRITER_PREV (forged signature),
                // open_journal must STILL reject via open_entries_batch (never silently prune!).
                if mode == JournalMode::StrictChain {
                    let prev_for_pos = if pos == 0 {
                        genesis.id
                    } else {
                        entries[pos - 1].id
                    };
                    let mut bad_seq_entry = entries[pos].entry.clone();
                    bad_seq_entry.seq += 1;
                    let bad_seq_payload = bad_seq_entry.payload_bytes().unwrap();
                    let mut reindexed_env = entries[pos].envelope.clone();
                    reindexed_env.body.payload_id = id_core::signed_envelope::PayloadId::of(
                        HashProfile::RawBlake3_256,
                        &bad_seq_payload,
                    )
                    .unwrap();
                    reindexed_env.body.payload_length = bad_seq_payload.len() as u64;
                    reindexed_env.payload = bad_seq_payload;
                    let reindexed_id = reindexed_env.id(HashProfile::RawBlake3_256).unwrap();
                    let reindexed_bytes = reindexed_env.canonical_bytes().unwrap();

                    let old_idx_key = TupleEncoder::new()
                        .bytes(genesis.id.content_id().digest())
                        .bytes(entries[pos].signer_key())
                        .bytes(prev_for_pos.content_id().digest())
                        .int(i64::try_from(entries[pos].entry.seq).unwrap())
                        .bytes(target_id.content_id().digest())
                        .build();
                    let new_idx_key = TupleEncoder::new()
                        .bytes(genesis.id.content_id().digest())
                        .bytes(entries[pos].signer_key())
                        .bytes(prev_for_pos.content_id().digest())
                        .int(i64::try_from(bad_seq_entry.seq).unwrap())
                        .bytes(reindexed_id.content_id().digest())
                        .build();
                    {
                        let txn = store.db.begin_write().unwrap();
                        {
                            let mut tbl = txn.open_table(GJ_ENTRIES).unwrap();
                            tbl.insert(
                                reindexed_id.content_id().digest().as_slice(),
                                reindexed_bytes.as_slice(),
                            )
                            .unwrap();
                            let mut idx = txn.open_table(GJ_BY_WRITER_PREV).unwrap();
                            idx.remove(old_idx_key.as_slice()).unwrap();
                            idx.insert(new_idx_key.as_slice(), ()).unwrap();
                        }
                        txn.commit().unwrap();
                    }
                    let err = store
                        .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
                        .unwrap_err();
                    assert!(
                        matches!(
                            err,
                            GraphJournalStoreError::Journal(JournalError::BatchItemFailed {
                                ref source,
                                ..
                            }) if matches!(**source, JournalError::Envelope(EnvelopeError::BadSignature))
                        ),
                        "re-indexed tampered-seq envelope at pos={pos} must fail with BadSignature, got {err:?}"
                    );
                    // Restore original index and table entry.
                    {
                        let txn = store.db.begin_write().unwrap();
                        {
                            let mut idx = txn.open_table(GJ_BY_WRITER_PREV).unwrap();
                            idx.remove(new_idx_key.as_slice()).unwrap();
                            idx.insert(old_idx_key.as_slice(), ()).unwrap();
                            let mut tbl = txn.open_table(GJ_ENTRIES).unwrap();
                            tbl.remove(reindexed_id.content_id().digest().as_slice())
                                .unwrap();
                        }
                        txn.commit().unwrap();
                    }
                }
            }
        }
    }

    #[test]
    fn ingest_entries_batch_rejects_torsion_pair_signatures() {
        use sha2::{Digest as _, Sha512};

        // Pure-integer RFC 8032 helpers for constructing R' = r*B + EIGHT_TORSION[4]
        // without needing an extra curve25519-dalek dev-dependency in id-store.
        // Adding EIGHT_TORSION[4] = (0, -1) to (x, y) on Edwards25519 maps to (-x, -y):
        // y' = p - y (mod p = 2^255 - 19), and sign_bit(x') = sign_bit(x) ^ 1.
        const P_LIMBS: [u64; 4] = [
            0xffff_ffff_ffff_ffed,
            0xffff_ffff_ffff_ffff,
            0xffff_ffff_ffff_ffff,
            0x7fff_ffff_ffff_ffff,
        ];
        // Ed25519 subgroup order L = 2^252 + 27742317777372353535851937790883648493.
        const L_LIMBS: [u64; 4] = [
            0x5812_631a_5cf5_d3ed,
            0x14de_f9de_a2f7_9cd6,
            0x0000_0000_0000_0000,
            0x1000_0000_0000_0000,
        ];

        fn from_le_bytes(b: &[u8; 32]) -> [u64; 4] {
            [
                u64::from_le_bytes(b[0..8].try_into().unwrap()),
                u64::from_le_bytes(b[8..16].try_into().unwrap()),
                u64::from_le_bytes(b[16..24].try_into().unwrap()),
                u64::from_le_bytes(b[24..32].try_into().unwrap()),
            ]
        }

        fn to_le_bytes(limbs: [u64; 4]) -> [u8; 32] {
            let mut out = [0u8; 32];
            for (i, limb) in limbs.iter().enumerate() {
                out[i * 8..(i + 1) * 8].copy_from_slice(&limb.to_le_bytes());
            }
            out
        }

        fn ge(a: [u64; 4], b: [u64; 4]) -> bool {
            for i in (0..4).rev() {
                if a[i] != b[i] {
                    return a[i] > b[i];
                }
            }
            true
        }

        fn sub_limbs(a: [u64; 4], b: [u64; 4]) -> [u64; 4] {
            let mut out = [0u64; 4];
            let mut borrow = 0u64;
            for i in 0..4 {
                let (d1, b1) = a[i].overflowing_sub(b[i]);
                let (d2, b2) = d1.overflowing_sub(borrow);
                out[i] = d2;
                borrow = u64::from(b1) + u64::from(b2);
            }
            out
        }

        fn add_mod_l(a: [u64; 4], b: [u64; 4]) -> [u64; 4] {
            let mut out = [0u64; 4];
            let mut carry = 0u64;
            for i in 0..4 {
                let (s1, c1) = a[i].overflowing_add(b[i]);
                let (s2, c2) = s1.overflowing_add(carry);
                out[i] = s2;
                carry = u64::from(c1) + u64::from(c2);
            }
            if carry != 0 || ge(out, L_LIMBS) {
                out = sub_limbs(out, L_LIMBS);
            }
            out
        }

        fn reduce_mod_l(bytes: &[u8]) -> [u64; 4] {
            let mut acc = [0u64; 4];
            for &byte in bytes.iter().rev() {
                for bit in (0..8).rev() {
                    acc = add_mod_l(acc, acc);
                    if (byte >> bit) & 1 == 1 {
                        acc = add_mod_l(acc, [1, 0, 0, 0]);
                    }
                }
            }
            acc
        }

        fn mul_mod_l(a: [u64; 4], b: [u64; 4]) -> [u64; 4] {
            let mut acc = [0u64; 4];
            let mut base = a;
            for limb in b {
                for bit in 0..64 {
                    if (limb >> bit) & 1 == 1 {
                        acc = add_mod_l(acc, base);
                    }
                    base = add_mod_l(base, base);
                }
            }
            acc
        }

        fn clamped_scalar(seed: &[u8; 32]) -> [u64; 4] {
            let mut h = [0u8; 32];
            h.copy_from_slice(&Sha512::digest(seed)[..32]);
            h[0] &= 0xf8;
            h[31] &= 0x3f;
            h[31] |= 0x40;
            reduce_mod_l(&h)
        }

        fn add_eight_torsion_4(compressed: [u8; 32]) -> [u8; 32] {
            let sign = compressed[31] & 0x80;
            let mut y_bytes = compressed;
            y_bytes[31] &= 0x7f;
            let y = from_le_bytes(&y_bytes);
            let neg_y = sub_limbs(P_LIMBS, y);
            let mut out = to_le_bytes(neg_y);
            out[31] |= sign ^ 0x80;
            out
        }

        fn sign_with_optional_torsion(
            sk_seed: &[u8; 32],
            nonce_seed: &[u8; 32],
            msg: &[u8],
            add_torsion: bool,
        ) -> [u8; 64] {
            let sk = SigningKey::from_bytes(sk_seed);
            let pk = sk.verifying_key().to_bytes();
            let a = clamped_scalar(sk_seed);
            let r = clamped_scalar(nonce_seed);
            let r_base = SigningKey::from_bytes(nonce_seed)
                .verifying_key()
                .to_bytes();
            let r_bytes = if add_torsion {
                add_eight_torsion_4(r_base)
            } else {
                r_base
            };
            let mut sha = Sha512::new();
            sha.update(r_bytes);
            sha.update(pk);
            sha.update(msg);
            let k = reduce_mod_l(&sha.finalize());
            let s = add_mod_l(r, mul_mod_l(k, a));
            let mut sig = [0u8; 64];
            sig[..32].copy_from_slice(&r_bytes);
            sig[32..].copy_from_slice(&to_le_bytes(s));
            sig
        }

        let dir = tempdir().unwrap();
        let store = GraphJournalStore::open(dir.path().join("torsion_ingest.redb")).unwrap();
        let graph = LogicalGraphId::new([0x71; 32]);
        let writer_seed = [0x72u8; 32];
        let writer = SigningKey::from_bytes(&writer_seed);

        // Sanity-check our RFC 8032 helper produces a strictly valid Ed25519 signature when add_torsion=false.
        let sanity_sig = sign_with_optional_torsion(&writer_seed, &[0x81u8; 32], b"sanity", false);
        assert!(
            writer
                .verifying_key()
                .verify_strict(
                    b"sanity",
                    &ed25519_dalek::Signature::from_bytes(&sanity_sig)
                )
                .is_ok()
        );

        let genesis = JournalGenesis {
            scope: JournalScope::WorldRun {
                world_id: "torsion-store".to_owned(),
                run_id: "run-1".to_owned(),
            },
            mode: JournalMode::StrictChain,
            app_module_hash: raw_content_id(b"torsion-mod"),
            initial_writer_set: WriterSetSpec {
                epoch: 0,
                writers: BTreeSet::from([writer.verifying_key().to_bytes()]),
            },
            checkpoint_policy: JournalCheckpointPolicy {
                max_entries: 64,
                quorum_m: 0,
                witness_keys: BTreeSet::new(),
            },
        }
        .sign(graph, "ctx", "w", &writer)
        .unwrap();
        store.put_genesis(&genesis).unwrap();

        let make_torsion_opened = |seq: u64, prev: EnvelopeId, nonce_byte: u8| {
            let entry = JournalEntry {
                journal_id: genesis.id,
                seq,
                prev: vec![prev],
                skip_prev: None,
                writer_set_epoch: 0,
                payload: inline_cbor(seq),
            };
            let mut opened = entry.sign(graph, "ctx", "w", &writer).unwrap();
            let preimage = opened.envelope.signature_preimage_bytes().unwrap();
            opened.envelope.signature =
                sign_with_optional_torsion(&writer_seed, &[nonce_byte; 32], &preimage, true);
            opened.id = opened.envelope.id(HashProfile::RawBlake3_256).unwrap();
            opened
        };

        let e1 = make_torsion_opened(1, genesis.id, 0x91);
        let e2 = make_torsion_opened(2, e1.id, 0x92);

        // Single ingest rejects each entry.
        assert!(matches!(
            store.ingest_entry(&e1),
            Err(GraphJournalStoreError::Journal(JournalError::Envelope(
                EnvelopeError::BadSignature
            )))
        ));
        assert!(matches!(
            store.ingest_entry(&e2),
            Err(GraphJournalStoreError::Journal(JournalError::Envelope(
                EnvelopeError::BadSignature
            )))
        ));
        // Batch ingest of the pair MUST also deterministically reject (never commit!).
        assert!(matches!(
            store.ingest_entries_batch(&[e1.clone(), e2.clone()]),
            Err(GraphJournalStoreError::Journal(
                JournalError::BatchItemFailed {
                    index: 0,
                    ref source,
                }
            )) if matches!(**source, JournalError::Envelope(EnvelopeError::BadSignature))
        ));
        // Confirm neither entry was written to redb.
        assert!(store.get_entry(&e1.id).unwrap().is_none());
        assert!(store.get_entry(&e2.id).unwrap().is_none());
    }

    #[test]
    fn store_rejects_weak_key_in_genesis_and_witness_policy() {
        let dir = tempdir().unwrap();
        let store = GraphJournalStore::open(dir.path().join("weak_keys.redb")).unwrap();
        let graph = LogicalGraphId::new([0x55; 32]);
        let writer = SigningKey::from_bytes(&[0x56; 32]);
        // EIGHT_TORSION[4] = order-2 weak Ed25519 key.
        let mut weak_order2 = [0xffu8; 32];
        weak_order2[0] = 0xec;
        weak_order2[31] = 0x7f;

        let bad_gen = JournalGenesis {
            scope: JournalScope::WorldRun {
                world_id: "w".to_owned(),
                run_id: "weak-writer".to_owned(),
            },
            mode: JournalMode::StrictChain,
            app_module_hash: raw_content_id(b"weak"),
            initial_writer_set: WriterSetSpec {
                epoch: 0,
                writers: BTreeSet::from([weak_order2]),
            },
            checkpoint_policy: JournalCheckpointPolicy {
                max_entries: 64,
                quorum_m: 0,
                witness_keys: BTreeSet::new(),
            },
        };
        assert_eq!(
            bad_gen.sign(graph, "ctx", "w", &writer),
            Err(JournalError::WeakKey {
                field: "writer_set.writers"
            })
        );

        let bad_witness_gen = JournalGenesis {
            scope: JournalScope::WorldRun {
                world_id: "w".to_owned(),
                run_id: "weak-witness".to_owned(),
            },
            mode: JournalMode::StrictChain,
            app_module_hash: raw_content_id(b"weak"),
            initial_writer_set: WriterSetSpec {
                epoch: 0,
                writers: BTreeSet::from([writer.verifying_key().to_bytes()]),
            },
            checkpoint_policy: JournalCheckpointPolicy {
                max_entries: 64,
                quorum_m: 1,
                witness_keys: BTreeSet::from([weak_order2]),
            },
        };
        assert_eq!(
            bad_witness_gen.sign(graph, "ctx", "w", &writer),
            Err(JournalError::WeakKey {
                field: "checkpoint_policy.witness_keys"
            })
        );
        // Ensure store remains completely clean after rejected genesis attempts.
        let valid_gen = JournalGenesis {
            scope: JournalScope::WorldRun {
                world_id: "w".to_owned(),
                run_id: "ok".to_owned(),
            },
            mode: JournalMode::StrictChain,
            app_module_hash: raw_content_id(b"ok"),
            initial_writer_set: WriterSetSpec {
                epoch: 0,
                writers: BTreeSet::from([writer.verifying_key().to_bytes()]),
            },
            checkpoint_policy: JournalCheckpointPolicy {
                max_entries: 64,
                quorum_m: 0,
                witness_keys: BTreeSet::new(),
            },
        }
        .sign(graph, "ctx", "w", &writer)
        .unwrap();
        assert_eq!(
            store.put_genesis(&valid_gen).unwrap(),
            IngestOutcome::Inserted
        );
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use super::*;
    use ed25519_dalek::SigningKey;
    use id_core::canonical_cbor::{Value, encode_canonical};
    use id_core::content_id::raw_content_id;
    use id_core::graph::journal::{
        JournalCheckpointPolicy, JournalEntry, JournalGenesis, JournalPayload, JournalScope,
        WriterSetSpec, advance_chain_acc, expected_skip_target, genesis_chain_acc,
    };
    use id_core::signed_envelope::LogicalGraphId;
    use proptest::prelude::*;
    use tempfile::tempdir;

    fn make_genesis(
        writer: &SigningKey,
        world_id: String,
        run_id: String,
        max_entries: u64,
    ) -> OpenedJournalGenesis {
        let graph = LogicalGraphId::new([7u8; 32]);
        JournalGenesis {
            scope: JournalScope::WorldRun { world_id, run_id },
            mode: JournalMode::StrictChain,
            app_module_hash: raw_content_id(b"proptest-mod"),
            initial_writer_set: WriterSetSpec {
                epoch: 0,
                writers: BTreeSet::from([writer.verifying_key().to_bytes()]),
            },
            checkpoint_policy: JournalCheckpointPolicy {
                max_entries: max_entries.max(1),
                quorum_m: 0,
                witness_keys: BTreeSet::new(),
            },
        }
        .sign(graph, "ctx", "w", writer)
        .unwrap()
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(16))]

        #[test]
        fn put_genesis_is_idempotent_and_round_trips(
            seed in any::<[u8; 32]>(),
            world_id in "[a-z0-9_-]{1,24}",
            run_id in "[a-z0-9_-]{1,24}",
            max_entries in 1_u64..=1024_u64,
        ) {
            let dir = tempdir().unwrap();
            let store = GraphJournalStore::open(dir.path().join("gj.redb")).unwrap();
            let writer = SigningKey::from_bytes(&seed);
            let genesis = make_genesis(&writer, world_id, run_id, max_entries);

            prop_assert_eq!(store.put_genesis(&genesis).unwrap(), IngestOutcome::Inserted);
            prop_assert_eq!(store.put_genesis(&genesis).unwrap(), IngestOutcome::AlreadyPresent);

            let loaded = store.get_genesis(&genesis.id).unwrap().unwrap();
            prop_assert_eq!(loaded.id, genesis.id);
            prop_assert_eq!(loaded.genesis, genesis.genesis);
        }

        #[test]
        fn high_water_pin_is_monotonic_and_rejects_rollback(
            seed in any::<[u8; 32]>(),
            seqs in prop::collection::vec(1_u64..=10_000_u64, 1..=12),
        ) {
            let dir = tempdir().unwrap();
            let store = GraphJournalStore::open(dir.path().join("hw.redb")).unwrap();
            let writer = SigningKey::from_bytes(&seed);
            let genesis = make_genesis(&writer, "w".to_owned(), "r".to_owned(), 64);
            store.put_genesis(&genesis).unwrap();

            let mut max_pinned: Option<JournalHighWater> = None;
            for seq in seqs {
                let hw = JournalHighWater {
                    seq,
                    entry_id: genesis.id,
                    chain_acc_hash: raw_content_id(&seq.to_le_bytes()),
                };
                match max_pinned {
                    None => {
                        prop_assert!(store.pin_high_water(&genesis.id, hw.clone()).is_ok());
                        max_pinned = Some(hw);
                    }
                    Some(ref cur) if seq > cur.seq => {
                        prop_assert!(store.pin_high_water(&genesis.id, hw.clone()).is_ok());
                        max_pinned = Some(hw);
                    }
                    Some(ref cur) if seq == cur.seq => {
                        prop_assert!(store.pin_high_water(&genesis.id, hw).is_ok());
                    }
                    Some(ref cur) => {
                        let err = store.pin_high_water(&genesis.id, hw).unwrap_err();
                        prop_assert!(matches!(
                            err,
                            GraphJournalStoreError::Journal(JournalError::RollbackDetected { pinned_seq, .. })
                                if pinned_seq == cur.seq
                        ));
                    }
                }
                prop_assert_eq!(store.get_high_water(&genesis.id).unwrap(), max_pinned);
            }
        }

        #[test]
        fn bisect_to_seq_with_hops_finds_exact_entry_or_none(
            chain_len in 1_u64..=16_u64,
            target_seq in 0_u64..=20_u64,
        ) {
            let dir = tempdir().unwrap();
            let store = GraphJournalStore::open(dir.path().join("bisect.redb")).unwrap();
            let writer = SigningKey::from_bytes(&[9u8; 32]);
            let graph = LogicalGraphId::new([7u8; 32]);
            let genesis = make_genesis(&writer, "w".to_owned(), "bisect".to_owned(), 64);
            store.put_genesis(&genesis).unwrap();

            let mut acc = genesis_chain_acc(&genesis.id);
            let mut prev_id = genesis.id;
            let mut by_seq: BTreeMap<u64, EnvelopeId> = BTreeMap::new();

            for seq in 1..=chain_len {
                let skip_prev = expected_skip_target(seq)
                    .and_then(|s| by_seq.get(&s).copied().map(|id| (s, id)));
                let payload = JournalPayload::InlineCbor(
                    encode_canonical(&Value::UInt(seq)).unwrap(),
                );
                let entry = JournalEntry {
                    journal_id: genesis.id,
                    seq,
                    prev: vec![prev_id],
                    skip_prev,
                    writer_set_epoch: 0,
                    payload,
                    chain_acc_hash: advance_chain_acc(&acc, seq, &prev_id),
                }
                .sign(graph, "ctx", "w", &writer)
                .unwrap();
                acc = entry.entry.chain_acc_hash;
                prev_id = entry.id;
                by_seq.insert(seq, entry.id);
                prop_assert_eq!(store.ingest_entry(&entry).unwrap(), IngestOutcome::Inserted);
            }

            let tip_id = by_seq[&chain_len];
            let res = store
                .bisect_to_seq_with_hops(&genesis.id, &tip_id, target_seq)
                .unwrap();
            if target_seq == 0 || target_seq > chain_len {
                prop_assert!(res.is_none());
            } else {
                let (found, hops) = res.unwrap();
                prop_assert_eq!(found.entry.seq, target_seq);
                prop_assert_eq!(found.id, by_seq[&target_seq]);
                prop_assert!(hops <= chain_len as usize);
            }
        }
    }
}
