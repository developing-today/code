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
    CheckpointTrustPolicy, JournalError, JournalHighWater, JournalId, JournalMode,
    JournalReplayResult, OpenedJournalCheckpoint, OpenedJournalEntry, OpenedJournalGenesis,
    fold_causal_dag, fold_strict_chain, open_checkpoint, open_entry, open_genesis,
    verify_checkpoint_attestations, verify_checkpoint_chain,
};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::DIGEST_BYTES;
use id_core::signed_envelope::{Envelope, EnvelopeError, EnvelopeId};
use id_core::tuple::{TupleEncoder, TupleValue, decode as decode_tuple};
use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};
use thiserror::Error;

/// Schema version stored in `gj_meta_v1`.
pub const JOURNAL_STORE_SCHEMA_VERSION: u64 = 1;

const GJ_META: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("gj_meta_v1");
const GJ_GENESIS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("gj_genesis_v1");
const GJ_ENTRIES: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("gj_entries_v1");
const GJ_BY_WRITER_PREV: TableDefinition<'static, &'static [u8], ()> =
    TableDefinition::new("gj_by_writer_prev_v1");
const GJ_CHECKPOINTS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("gj_checkpoints_v1");
const GJ_HIGH_WATER: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("gj_high_water_v1");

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
}

fn storage_err(err: impl fmt::Display) -> GraphJournalStoreError {
    GraphJournalStoreError::Storage(err.to_string())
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
        }
        txn.commit().map_err(storage_err)?;
        Ok(Self { db })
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
        let opened = open_genesis(Envelope::decode(guard.value())?, &ProfileDispatch::default())?;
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
        let outcome = {
            let mut entries = txn.open_table(GJ_ENTRIES).map_err(storage_err)?;
            if let Some(existing) = entries.get(entry_id_bytes.as_slice()).map_err(storage_err)? {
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
        let opened = open_entry(Envelope::decode(guard.value())?, &ProfileDispatch::default())?;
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
        let mut out = Vec::new();
        for row in table
            .range((Bound::Included(prefix.as_slice()), Bound::Unbounded))
            .map_err(storage_err)?
        {
            let (k, v) = row.map_err(storage_err)?;
            if !k.value().starts_with(&prefix) {
                break;
            }
            let cp = open_checkpoint(Envelope::decode(v.value())?, &dispatch)?;
            out.push(cp);
        }
        Ok(out)
    }

    /// Query direct successors of `prev_id` in `journal_id` authored strictly by
    /// keys in `writers`.
    ///
    /// Scans only the exact composite prefixes `(journal_id, w, prev_id)` in
    /// `gj_by_writer_prev_v1` — $O(|\text{writers}|)$ prefix probes regardless of
    /// how many unauthorized spam entries exist under `prev_id`.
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
        let mut out = Vec::new();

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
                    let opened = open_entry(Envelope::decode(guard.value())?, &dispatch)?;
                    out.push(opened);
                }
            }
        }
        Ok(out)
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
        let local_hw = self.get_high_water(starting_id)?;
        let writers = &genesis.genesis.initial_writer_set.writers;

        match genesis.genesis.mode {
            JournalMode::StrictChain => {
                let selected_cp: Option<OpenedJournalCheckpoint> =
                    if trust_policy == CheckpointTrustPolicy::TrustedQuorum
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
                                target_seq_cap
                                    .is_none_or(|cap| cp.checkpoint.checkpoint_seq <= cap)
                            })
                        }
                    } else {
                        None
                    };

                // Walk forward strictly via authorized_successors from anchor!
                let expected_epoch = genesis.genesis.initial_writer_set.epoch;
                let anchor = selected_cp
                    .as_ref()
                    .map_or(genesis.id, |cp| cp.checkpoint.entry_id);
                let mut collected = Vec::new();
                let mut cur = anchor;
                let mut cur_seq = selected_cp
                    .as_ref()
                    .map_or(0u64, |cp| cp.checkpoint.checkpoint_seq);

                loop {
                    if latest_id.is_some_and(|t| *t == cur) {
                        break;
                    }
                    let nexts: Vec<OpenedJournalEntry> = self
                        .authorized_successors(starting_id, writers, &cur)?
                        .into_iter()
                        .filter(|e| {
                            e.entry.seq == cur_seq.saturating_add(1)
                                && e.entry.writer_set_epoch == expected_epoch
                                && e.entry.validate_for_mode(JournalMode::StrictChain).is_ok()
                        })
                        .collect();
                    match nexts.as_slice() {
                        [] => break,
                        [only] => {
                            cur = only.id;
                            cur_seq = only.entry.seq;
                            collected.push(only.clone());
                        }
                        _ => {
                            // Equivocation: pass all conflicting successors to fold_strict_chain
                            // so it emits the canonical JournalForkProof and freezes cleanly.
                            collected.extend(nexts);
                            break;
                        }
                    }
                }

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
                // BFS forward strictly through authorized_successors from genesis.
                let mut visited_nodes: BTreeSet<[u8; DIGEST_BYTES]> = BTreeSet::new();
                let mut queue: VecDeque<EnvelopeId> = VecDeque::new();
                let mut collected_map: BTreeMap<[u8; DIGEST_BYTES], OpenedJournalEntry> =
                    BTreeMap::new();

                visited_nodes.insert(*genesis.id.content_id().digest());
                queue.push_back(genesis.id);

                while let Some(node_id) = queue.pop_front() {
                    let succs = self.authorized_successors(starting_id, writers, &node_id)?;
                    for entry in succs {
                        let d = *entry.id.content_id().digest();
                        collected_map.entry(d).or_insert_with(|| entry.clone());
                        if visited_nodes.insert(d) {
                            queue.push_back(entry.id);
                        }
                    }
                }

                let collected: Vec<OpenedJournalEntry> = collected_map.into_values().collect();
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
            hops += 1;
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
        assert_eq!(store.put_genesis(&genesis).unwrap(), IngestOutcome::Inserted);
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
                    verified_mode: VerificationMode::CheckpointTrusted { checkpoint_seq: 15, .. },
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
        assert_eq!(reopened.get_high_water(&genesis.id).unwrap().unwrap().seq, 10);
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
            let skip = expected_skip_target(seq)
                .map(|t| (t, entries[usize::try_from(t - 1).unwrap()].id));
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
}
