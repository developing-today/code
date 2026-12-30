//! Persistent ACID `redb` maintenance layer for `id.journal/v1` journals.
//!
//! Implements witness-set handover checkpoints, monotonic retention pins,
//! verifiable prefix pruning, fork inspection, durable writer-key fencing, and
//! signed fork reconciliation (`IDEA-0655`, `IDEA-0656`, `IDEA-0449`/`0558`).
//!
//! Shares the same [`crate::graph_journal_store::GraphJournalStore`] `redb`
//! database (Schema v1, 6 additive maintenance tables) so every handover,
//! prefix prune, and fork reconciliation commits atomically in a single
//! `redb::WriteTransaction` with zero SQLite dependencies.

use std::collections::BTreeMap;
use std::ops::Bound;

use id_core::graph::journal::{
    CheckpointTrustPolicy, JournalCheckpointPolicy, JournalError, JournalId, JournalMode,
    JournalReplayResult, JournalStatus, OpenedJournalCheckpoint, OpenedJournalEntry,
    OpenedJournalGenesis, VerificationMode, genesis_chain_acc, open_entry,
};
use id_core::graph::journal_handover::{
    PrefixPruneTombstone, WitnessHandoverCheckpoint, verify_checkpoint_against_chain,
    verify_checkpoint_at_epoch, verify_handover_chain,
};
use id_core::graph::journal_reconcile::{
    ForkResolutionId, ForkResolutionPolicy, JournalForkResolution, WriterKeyFence,
    journal_scope_digest,
};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::DIGEST_BYTES;
use id_core::signed_envelope::{Envelope, EnvelopeId};
use id_core::tuple::TupleEncoder;
use redb::{Database, ReadableDatabase, ReadableTable, WriteTransaction};

use crate::graph_gc::{BlobObjectId, PartitionGcBarrier};
use crate::graph_journal_store::{
    GJ_BY_WRITER_PREV, GJ_CHECKPOINTS, GJ_ENTRIES, GJ_FORK_ARCHIVE, GJ_FORK_RESOLUTIONS,
    GJ_GENESIS, GJ_HANDOVERS, GJ_HIGH_WATER, GJ_PRUNE_TOMBSTONES, GJ_RETENTION_PINS,
    GJ_WRITER_FENCES, GraphJournalStore, GraphJournalStoreError, storage_err,
};

mod codec;
mod gossip;
mod handover_prune;
mod reconcile_replay;
mod types;

#[cfg(test)]
mod tests;

use codec::{
    PersistedForkResolution, PersistedWriterKeyFence, decode_prune_tombstone, decode_writer_fence,
    load_archived_entries_from_table, load_fences_from_table, load_resolutions_from_table,
};
use handover_prune::{
    load_checkpoints_from_table, load_genesis_from_table, load_handovers_from_table,
    load_high_water_from_table, load_prune_tombstone_from_table, load_retention_pins_from_table,
    map_maint_to_store_err,
};
use reconcile_replay::{
    WriterEpochSchedule, receipt_from_persisted, walk_causal_dag_from_tables,
    walk_strict_chain_from_tables,
};

pub use gossip::{GossipApplyReport, GossipSeed};
pub use types::{
    ArchivedForkEntry, HandoverOutcome, JournalMaintenanceError, JournalPinReason,
    JournalRetentionPin, MAX_RETENTION_PIN_ID_BYTES, PruneOutcome, PruneReport, ReconcileOutcome,
    ReconcileReceipt, StoreForkInspection,
};

/// Borrowed maintenance facade over a [`GraphJournalStore`].
#[derive(Clone, Copy, Debug)]
pub struct GraphJournalMaintenanceStore<'a> {
    store: &'a GraphJournalStore,
}

impl<'a> GraphJournalMaintenanceStore<'a> {
    /// Construct a maintenance facade borrowing `store`.
    #[must_use]
    pub const fn new(store: &'a GraphJournalStore) -> Self {
        Self { store }
    }

    /// Atomically verify and apply a dual-quorum [`WitnessHandoverCheckpoint`]
    /// (`IDEA-0655`).
    pub fn apply_witness_handover(
        &self,
        handover: &WitnessHandoverCheckpoint,
    ) -> Result<HandoverOutcome, JournalMaintenanceError> {
        handover_prune::apply_witness_handover_impl(self.store, handover)
    }

    /// List all persisted witness handover checkpoints for `journal_id` in
    /// ascending `to_epoch` order.
    pub fn list_handovers(
        &self,
        journal_id: &JournalId,
    ) -> Result<Vec<WitnessHandoverCheckpoint>, JournalMaintenanceError> {
        handover_prune::list_handovers_impl(self.store, journal_id)
    }

    /// Return the current verified `(active_epoch, active_checkpoint_policy)`
    /// for `journal_id`.
    pub fn active_checkpoint_policy(
        &self,
        journal_id: &JournalId,
    ) -> Result<(u64, JournalCheckpointPolicy), JournalMaintenanceError> {
        handover_prune::active_checkpoint_policy_impl(self.store, journal_id)
    }

    /// Persist or conservatively tighten a monotonic [`JournalRetentionPin`].
    pub fn pin_retention(
        &self,
        pin: JournalRetentionPin,
    ) -> Result<JournalRetentionPin, JournalMaintenanceError> {
        handover_prune::pin_retention_impl(self.store, pin)
    }

    /// Remove a previously registered retention pin. Returns `true` if present.
    pub fn unpin_retention(
        &self,
        journal_id: &JournalId,
        pin_id: &str,
    ) -> Result<bool, JournalMaintenanceError> {
        handover_prune::unpin_retention_impl(self.store, journal_id, pin_id)
    }

    /// List all persisted retention pins for `journal_id`.
    pub fn list_retention_pins(
        &self,
        journal_id: &JournalId,
    ) -> Result<Vec<JournalRetentionPin>, JournalMaintenanceError> {
        handover_prune::list_retention_pins_impl(self.store, journal_id)
    }

    /// Atomically verify and apply a [`PrefixPruneTombstone`] at monotonic tick
    /// `now_mono_ms`, physically deleting pruned rows from BOTH `gj_entries_v1`
    /// and `gj_by_writer_prev_v1`.
    pub fn prune_prefix_before_checkpoint(
        &self,
        tombstone: &PrefixPruneTombstone,
        now_mono_ms: u64,
    ) -> Result<PruneOutcome, JournalMaintenanceError> {
        handover_prune::prune_prefix_before_checkpoint_impl(self.store, tombstone, now_mono_ms)
    }

    /// Fetch the stored [`PrefixPruneTombstone`] and [`PruneReport`] for `journal_id`, if any.
    pub fn get_prune_tombstone(
        &self,
        journal_id: &JournalId,
    ) -> Result<Option<(PrefixPruneTombstone, PruneReport)>, JournalMaintenanceError> {
        handover_prune::get_prune_tombstone_impl(self.store, journal_id)
    }

    /// Register an explicit pin and live reference in `barrier` for the anchor
    /// checkpoint's `state_snapshot` blob (if any) so `graph_gc` never collects
    /// the snapshot backing a pruned journal.
    pub fn sync_blob_barrier_for_prune(
        &self,
        journal_id: &JournalId,
        barrier: &mut PartitionGcBarrier,
    ) -> Result<Option<BlobObjectId>, JournalMaintenanceError> {
        handover_prune::sync_blob_barrier_for_prune_impl(self.store, journal_id, barrier)
    }

    /// Inspect an active fork on `journal_id` in a single read transaction with
    /// zero state mutation (`IDEA-0656`).
    pub fn inspect_fork(
        &self,
        journal_id: &JournalId,
    ) -> Result<StoreForkInspection, JournalMaintenanceError> {
        reconcile_replay::inspect_fork_impl(self.store, journal_id)
    }

    /// Atomically reconcile a forked journal using a signed [`JournalForkResolution`],
    /// fencing the equivocating writer, archiving losing-branch envelopes
    /// byte-for-byte, committing optional `reintegration_entries`, and unfreezing
    /// the journal (`IDEA-0656`).
    pub fn reconcile_fork(
        &self,
        resolution: &JournalForkResolution,
        policy: &ForkResolutionPolicy,
        reintegration_entries: &[OpenedJournalEntry],
    ) -> Result<ReconcileOutcome, JournalMaintenanceError> {
        reconcile_replay::reconcile_fork_impl(self.store, resolution, policy, reintegration_entries)
    }

    /// List all durable [`WriterKeyFence`] records committed for `journal_id`.
    pub fn list_writer_fences(
        &self,
        journal_id: &JournalId,
    ) -> Result<Vec<WriterKeyFence>, JournalMaintenanceError> {
        let read = self.store.begin_read()?;
        let tbl = read.open_table(GJ_WRITER_FENCES).map_err(storage_err)?;
        let rows = load_fences_from_table(&tbl, journal_id)?;
        Ok(rows.into_iter().map(|(_, f)| f).collect())
    }

    /// Return `true` iff `signer` is durably fenced for `journal_id`.
    pub fn is_writer_fenced(
        &self,
        journal_id: &JournalId,
        signer: &[u8; 32],
    ) -> Result<bool, JournalMaintenanceError> {
        let key = TupleEncoder::new()
            .bytes(journal_id.content_id().digest())
            .bytes(signer)
            .build();
        let read = self.store.begin_read()?;
        let tbl = read.open_table(GJ_WRITER_FENCES).map_err(storage_err)?;
        let Some(guard) = tbl.get(key.as_slice()).map_err(storage_err)? else {
            return Ok(false);
        };
        let _rec = decode_writer_fence(guard.value(), journal_id, signer)?;
        Ok(true)
    }

    /// List all durable [`ReconcileReceipt`] records committed for `journal_id`.
    pub fn list_fork_resolutions(
        &self,
        journal_id: &JournalId,
    ) -> Result<Vec<ReconcileReceipt>, JournalMaintenanceError> {
        let read = self.store.begin_read()?;
        let tbl = read.open_table(GJ_FORK_RESOLUTIONS).map_err(storage_err)?;
        let rows = load_resolutions_from_table(&tbl, journal_id)?;
        Ok(rows
            .into_iter()
            .map(|(rec, _)| receipt_from_persisted(&rec))
            .collect())
    }

    /// List all losing-branch [`ArchivedForkEntry`] envelopes preserved for `journal_id`.
    pub fn list_archived_fork_entries(
        &self,
        journal_id: &JournalId,
    ) -> Result<Vec<ArchivedForkEntry>, JournalMaintenanceError> {
        let read = self.store.begin_read()?;
        let tbl = read.open_table(GJ_FORK_ARCHIVE).map_err(storage_err)?;
        load_archived_entries_from_table(&tbl, journal_id)
    }
}

fn table_has_prefix(
    table: &impl ReadableTable<&'static [u8], &'static [u8]>,
    prefix: &[u8],
) -> Result<bool, GraphJournalStoreError> {
    let mut iter = table
        .range((Bound::Included(prefix), Bound::Unbounded))
        .map_err(storage_err)?;
    if let Some(row) = iter.next() {
        let (k, _) = row.map_err(storage_err)?;
        return Ok(k.value().starts_with(prefix));
    }
    Ok(false)
}

/// Fast-path detector called by [`GraphJournalStore::open_journal`] and
/// [`GraphJournalStore::bisect_to_seq_with_hops`].
pub(crate) fn has_maintenance_state(
    db: &Database,
    journal_id: &JournalId,
) -> Result<bool, GraphJournalStoreError> {
    let read = db.begin_read().map_err(storage_err)?;
    let raw_key = journal_id.content_id().digest();
    let tomb_tbl = read.open_table(GJ_PRUNE_TOMBSTONES).map_err(storage_err)?;
    if tomb_tbl
        .get(raw_key.as_slice())
        .map_err(storage_err)?
        .is_some()
    {
        return Ok(true);
    }
    let prefix = TupleEncoder::new().bytes(raw_key).build();
    let handovers = read.open_table(GJ_HANDOVERS).map_err(storage_err)?;
    if table_has_prefix(&handovers, &prefix)? {
        return Ok(true);
    }
    let fences = read.open_table(GJ_WRITER_FENCES).map_err(storage_err)?;
    if table_has_prefix(&fences, &prefix)? {
        return Ok(true);
    }
    let resolutions = read.open_table(GJ_FORK_RESOLUTIONS).map_err(storage_err)?;
    if table_has_prefix(&resolutions, &prefix)? {
        return Ok(true);
    }
    Ok(false)
}

/// Durable ingest admission guard wired inside [`GraphJournalStore::ingest_entry`]
/// and [`GraphJournalStore::ingest_entries_batch`] BEFORE any table mutation.
pub(crate) fn check_ingest_allowed_in_txn(
    txn: &WriteTransaction,
    journal_id: &JournalId,
    signer: &[u8; 32],
    seq: u64,
) -> Result<(), GraphJournalStoreError> {
    let fence_key = TupleEncoder::new()
        .bytes(journal_id.content_id().digest())
        .bytes(signer)
        .build();
    {
        let fences_tbl = txn.open_table(GJ_WRITER_FENCES).map_err(storage_err)?;
        if let Some(guard) = fences_tbl.get(fence_key.as_slice()).map_err(storage_err)? {
            let _rec = decode_writer_fence(guard.value(), journal_id, signer)
                .map_err(map_maint_to_store_err)?;
            return Err(GraphJournalStoreError::WriterKeyFenced {
                journal_id: *journal_id,
                signer: *signer,
            });
        }
    }
    {
        let res_tbl = txn.open_table(GJ_FORK_RESOLUTIONS).map_err(storage_err)?;
        let journal_prefix = TupleEncoder::new()
            .bytes(journal_id.content_id().digest())
            .build();
        if table_has_prefix(&res_tbl, &journal_prefix)? {
            let resolutions = load_resolutions_from_table(&res_tbl, journal_id)
                .map_err(map_maint_to_store_err)?;
            if resolutions
                .iter()
                .any(|(_, res)| res.payload.writer_fence.fenced_writer_key == *signer)
            {
                return Err(GraphJournalStoreError::CorruptMaintenanceState(
                    "fork resolution fences writer but gj_writer_fences_v1 row is missing"
                        .to_owned(),
                ));
            }
        }
    }
    {
        let tomb_tbl = txn.open_table(GJ_PRUNE_TOMBSTONES).map_err(storage_err)?;
        if let Some(guard) = tomb_tbl
            .get(journal_id.content_id().digest().as_slice())
            .map_err(storage_err)?
        {
            let rec = decode_prune_tombstone(guard.value(), journal_id)
                .map_err(map_maint_to_store_err)?;
            if seq <= rec.pruned_through_seq {
                return Err(GraphJournalStoreError::EntryAlreadyPruned {
                    journal_id: *journal_id,
                    seq,
                    pruned_through_seq: rec.pruned_through_seq,
                });
            }
        }
    }
    Ok(())
}

/// Maintenance-aware journal replay delegated from [`GraphJournalStore::open_journal`].
pub(crate) fn open_journal_with_maintenance(
    store: &GraphJournalStore,
    genesis: &OpenedJournalGenesis,
    latest_id: Option<&EnvelopeId>,
    trust_policy: CheckpointTrustPolicy,
) -> Result<JournalReplayResult, GraphJournalStoreError> {
    open_journal_with_maintenance_inner(store, genesis, latest_id, trust_policy)
        .map_err(map_maint_to_store_err)
}

fn open_journal_with_maintenance_inner(
    store: &GraphJournalStore,
    genesis: &OpenedJournalGenesis,
    latest_id: Option<&EnvelopeId>,
    trust_policy: CheckpointTrustPolicy,
) -> Result<JournalReplayResult, JournalMaintenanceError> {
    let journal_id = genesis.id;
    let read = store.begin_read()?;
    let local_hw = {
        let tbl = read.open_table(GJ_HIGH_WATER).map_err(storage_err)?;
        load_high_water_from_table(&tbl, &journal_id)?
    };
    let handovers: Vec<WitnessHandoverCheckpoint> = {
        let tbl = read.open_table(GJ_HANDOVERS).map_err(storage_err)?;
        load_handovers_from_table(&tbl, &journal_id)?
            .into_iter()
            .map(|(_, h)| h)
            .collect()
    };
    let chain = verify_handover_chain(genesis, &handovers)?;
    let tombstone_opt = {
        let tbl = read.open_table(GJ_PRUNE_TOMBSTONES).map_err(storage_err)?;
        load_prune_tombstone_from_table(&tbl, &journal_id)?
    };
    let resolutions = {
        let tbl = read.open_table(GJ_FORK_RESOLUTIONS).map_err(storage_err)?;
        load_resolutions_from_table(&tbl, &journal_id)?
    };
    let fences = {
        let tbl = read.open_table(GJ_WRITER_FENCES).map_err(storage_err)?;
        load_fences_from_table(&tbl, &journal_id)?
    };
    verify_resolution_fence_consistency(genesis, &resolutions, &fences)?;
    let idx_tbl = read.open_table(GJ_BY_WRITER_PREV).map_err(storage_err)?;
    let entries_tbl = read.open_table(GJ_ENTRIES).map_err(storage_err)?;

    match genesis.genesis.mode {
        JournalMode::StrictChain => {
            if let Some((_, ref tombstone)) = tombstone_opt {
                if trust_policy == CheckpointTrustPolicy::FullChainOnly {
                    return Err(JournalMaintenanceError::Store(
                        GraphJournalStoreError::PrefixPruned {
                            journal_id,
                            pruned_through_seq: tombstone.payload.pruned_through_seq,
                        },
                    ));
                }
                let tomb_policy = chain.check_epoch_authority_at_seq(
                    tombstone.payload.witness_epoch,
                    tombstone.payload.pruned_through_seq,
                )?;
                tombstone.verify_against_policy(tombstone.payload.witness_epoch, tomb_policy)?;
            }

            let (mut anchor_id, mut anchor_seq, mut anchor_acc, mut verified_mode) =
                if let Some((_, ref tombstone)) = tombstone_opt {
                    (
                        tombstone.payload.anchor_entry_id,
                        tombstone.payload.pruned_through_seq,
                        tombstone.payload.anchor_chain_acc_hash,
                        VerificationMode::CheckpointTrusted {
                            checkpoint_id: tombstone
                                .payload
                                .anchor_checkpoint_id
                                .unwrap_or(tombstone.payload.anchor_entry_id),
                            checkpoint_seq: tombstone.payload.pruned_through_seq,
                        },
                    )
                } else {
                    (
                        genesis.id,
                        0u64,
                        genesis_chain_acc(&genesis.id),
                        VerificationMode::FullChainVerified,
                    )
                };

            if trust_policy == CheckpointTrustPolicy::TrustedQuorum {
                let cp_tbl = read.open_table(GJ_CHECKPOINTS).map_err(storage_err)?;
                let all_cps = load_checkpoints_from_table(&cp_tbl, &journal_id)?;
                let mut attested: Vec<OpenedJournalCheckpoint> = Vec::new();
                for cp in all_cps {
                    if verify_checkpoint_against_chain(&cp, genesis, &chain).is_ok() {
                        attested.push(cp);
                    }
                }
                let mut prev_cp_id: Option<EnvelopeId> = None;
                let mut prev_cp_seq: u64 = 0;
                for cp in &attested {
                    if cp.checkpoint.prev_checkpoint_id != prev_cp_id {
                        return Err(JournalError::BrokenCheckpointChain(format!(
                            "checkpoint at seq {} has unexpected prev_checkpoint_id",
                            cp.checkpoint.checkpoint_seq
                        ))
                        .into());
                    }
                    if cp.checkpoint.checkpoint_seq <= prev_cp_seq {
                        return Err(JournalError::BrokenCheckpointChain(format!(
                            "checkpoint seq {} is not strictly greater than previous {prev_cp_seq}",
                            cp.checkpoint.checkpoint_seq
                        ))
                        .into());
                    }
                    prev_cp_id = Some(cp.id);
                    prev_cp_seq = cp.checkpoint.checkpoint_seq;
                }
                if let Some(hw) = local_hw.as_ref() {
                    for cp in &attested {
                        if cp.checkpoint.checkpoint_seq == hw.seq
                            && (cp.checkpoint.entry_id != hw.entry_id
                                || cp.checkpoint.chain_acc_hash != hw.chain_acc_hash)
                        {
                            return Err(JournalError::RollbackDetected {
                                pinned_seq: hw.seq,
                                detail:
                                    "checkpoint at pinned high-water seq disagrees with local pin"
                                        .to_owned(),
                            }
                            .into());
                        }
                    }
                }
                if let Some((_, ref tombstone)) = tombstone_opt
                    && let Some(cp_id) = tombstone.payload.anchor_checkpoint_id
                {
                    let Some(cp) = attested.iter().find(|c| c.id == cp_id) else {
                        return Err(JournalMaintenanceError::CorruptRecord(
                            "prune tombstone anchor checkpoint missing or unverified".to_owned(),
                        ));
                    };
                    verify_checkpoint_at_epoch(
                        cp,
                        genesis,
                        &chain,
                        tombstone.payload.witness_epoch,
                    )?;
                    if cp.checkpoint.checkpoint_seq != tombstone.payload.pruned_through_seq
                        || cp.checkpoint.entry_id != tombstone.payload.anchor_entry_id
                        || cp.checkpoint.chain_acc_hash != tombstone.payload.anchor_chain_acc_hash
                        || cp.checkpoint.attestation_digest()
                            != tombstone.payload.anchor_checkpoint_digest
                    {
                        return Err(JournalMaintenanceError::CorruptRecord(
                            "prune tombstone anchor checkpoint fields disagree with tombstone payload"
                                .to_owned(),
                        ));
                    }
                }

                let target_seq_cap = match latest_id {
                    Some(tid) if *tid == genesis.id => Some(0),
                    Some(tid) => store.get_entry(tid)?.map(|e| e.entry.seq),
                    None => None,
                };
                if let Some(best_cp) = attested.into_iter().rev().find(|cp| {
                    cp.checkpoint.checkpoint_seq >= anchor_seq
                        && target_seq_cap.is_none_or(|cap| cp.checkpoint.checkpoint_seq <= cap)
                }) {
                    anchor_id = best_cp.checkpoint.entry_id;
                    anchor_seq = best_cp.checkpoint.checkpoint_seq;
                    anchor_acc = best_cp.checkpoint.chain_acc_hash;
                    verified_mode = VerificationMode::CheckpointTrusted {
                        checkpoint_id: best_cp.id,
                        checkpoint_seq: best_cp.checkpoint.checkpoint_seq,
                    };
                }
            }

            let walked = walk_strict_chain_from_tables(
                &idx_tbl,
                &entries_tbl,
                genesis,
                anchor_id,
                anchor_seq,
                anchor_acc,
                latest_id,
                &resolutions,
                &fences,
            )?;

            if let JournalStatus::Forked { .. } = walked.status {
                let applied: Vec<OpenedJournalEntry> = walked
                    .entries_with_acc
                    .into_iter()
                    .map(|(e, _)| e)
                    .collect();
                return Ok(JournalReplayResult {
                    journal_id,
                    status: walked.status,
                    applied_entries: applied,
                    ignored_unauthorized: walked.ignored_unauthorized,
                });
            }

            if let Some(target) = latest_id {
                let reached = *target == anchor_id
                    || walked.entries_with_acc.iter().any(|(e, _)| e.id == *target);
                if !reached {
                    if let Some((_, ref tomb)) = tombstone_opt
                        && *target != tomb.payload.anchor_entry_id
                    {
                        return Err(JournalMaintenanceError::Store(
                            GraphJournalStoreError::PrefixPruned {
                                journal_id,
                                pruned_through_seq: tomb.payload.pruned_through_seq,
                            },
                        ));
                    }
                    return Err(JournalError::LatestIdNotFound(*target).into());
                }
            }

            for anchor in &chain.anchors {
                if anchor.anchor_seq == anchor_seq
                    && (anchor.anchor_entry_id != anchor_id
                        || anchor.anchor_chain_acc_hash != anchor_acc)
                {
                    return Err(JournalMaintenanceError::CorruptRecord(format!(
                        "handover anchor at seq {} disagrees with replay anchor",
                        anchor.anchor_seq
                    )));
                }
                if let Some((e, acc)) = walked
                    .entries_with_acc
                    .iter()
                    .find(|(e, _)| e.entry.seq == anchor.anchor_seq)
                    && (e.id != anchor.anchor_entry_id || *acc != anchor.anchor_chain_acc_hash)
                {
                    return Err(JournalMaintenanceError::CorruptRecord(format!(
                        "handover anchor at seq {} disagrees with replayed entry",
                        anchor.anchor_seq
                    )));
                }
                if latest_id.is_none() && anchor.anchor_seq > walked.head_seq {
                    return Err(JournalMaintenanceError::CorruptRecord(format!(
                        "handover anchor_seq {} exceeds head_seq {}",
                        anchor.anchor_seq, walked.head_seq
                    )));
                }
            }

            if let Some(hw) = local_hw.as_ref() {
                if walked.head_seq < hw.seq {
                    return Err(JournalError::RollbackDetected {
                        pinned_seq: hw.seq,
                        detail: format!(
                            "observed head seq {} is behind pinned seq {}",
                            walked.head_seq, hw.seq
                        ),
                    }
                    .into());
                }
                if hw.seq == anchor_seq
                    && (anchor_id != hw.entry_id || anchor_acc != hw.chain_acc_hash)
                {
                    return Err(JournalError::RollbackDetected {
                        pinned_seq: hw.seq,
                        detail: "anchor at pinned high-water seq disagrees with local pin"
                            .to_owned(),
                    }
                    .into());
                }
                if hw.seq > anchor_seq {
                    let matched = walked.entries_with_acc.iter().any(|(e, acc)| {
                        e.entry.seq == hw.seq && e.id == hw.entry_id && *acc == hw.chain_acc_hash
                    });
                    if !matched {
                        return Err(JournalError::RollbackDetected {
                            pinned_seq: hw.seq,
                            detail: "pinned high-water entry not matched on replayed chain"
                                .to_owned(),
                        }
                        .into());
                    }
                }
            }

            let applied: Vec<OpenedJournalEntry> = walked
                .entries_with_acc
                .into_iter()
                .map(|(e, _)| e)
                .collect();
            let status = if walked.head_seq == 0 {
                JournalStatus::Empty
            } else {
                JournalStatus::Clean {
                    head_seq: walked.head_seq,
                    heads: vec![walked.head_id],
                    chain_acc_hash: walked.head_acc,
                    verified_mode,
                }
            };
            Ok(JournalReplayResult {
                journal_id,
                status,
                applied_entries: applied,
                ignored_unauthorized: walked.ignored_unauthorized,
            })
        }
        JournalMode::CausalDag => {
            let walked = walk_causal_dag_from_tables(
                &idx_tbl,
                &entries_tbl,
                genesis,
                &resolutions,
                &fences,
            )?;
            if let JournalStatus::Forked { .. } = walked.status {
                return Ok(JournalReplayResult {
                    journal_id,
                    status: walked.status,
                    applied_entries: Vec::new(),
                    ignored_unauthorized: walked.ignored_unauthorized,
                });
            }
            if let Some(target) = latest_id {
                let reached =
                    *target == genesis.id || walked.ordered_entries.iter().any(|e| e.id == *target);
                if !reached {
                    return Err(JournalError::LatestIdNotFound(*target).into());
                }
            }
            if let Some(hw) = local_hw.as_ref()
                && let JournalStatus::Clean {
                    head_seq,
                    ref heads,
                    chain_acc_hash,
                    ..
                } = walked.status
            {
                if head_seq < hw.seq {
                    return Err(JournalError::RollbackDetected {
                        pinned_seq: hw.seq,
                        detail: format!("causal depth {head_seq} is behind pinned seq {}", hw.seq),
                    }
                    .into());
                }
                if hw.seq > 0 {
                    let hw_digest = hw.entry_id.content_id().digest();
                    let Some(&pinned_depth) = walked.depth_by_id.get(hw_digest) else {
                        return Err(JournalError::RollbackDetected {
                            pinned_seq: hw.seq,
                            detail: "pinned high-water entry not found in admitted causal DAG"
                                .to_owned(),
                        }
                        .into());
                    };
                    if pinned_depth != hw.seq {
                        return Err(JournalError::RollbackDetected {
                            pinned_seq: hw.seq,
                            detail: format!("pinned high-water depth {pinned_depth} != {}", hw.seq),
                        }
                        .into());
                    }
                    if head_seq == hw.seq
                        && heads.as_slice() == [hw.entry_id]
                        && chain_acc_hash != hw.chain_acc_hash
                    {
                        return Err(JournalError::RollbackDetected {
                            pinned_seq: hw.seq,
                            detail: "causal DAG accumulator disagrees with local high-water pin"
                                .to_owned(),
                        }
                        .into());
                    }
                }
            }
            Ok(JournalReplayResult {
                journal_id,
                status: walked.status,
                applied_entries: walked.ordered_entries,
                ignored_unauthorized: walked.ignored_unauthorized,
            })
        }
    }
}

/// Maintenance-aware $O(\log N)$ `skip_prev` bisection spanning writer-set
/// epochs and respecting pruned prefixes.
pub(crate) fn bisect_to_seq_with_maintenance(
    store: &GraphJournalStore,
    genesis: &OpenedJournalGenesis,
    tip_id: &EnvelopeId,
    target_seq: u64,
) -> Result<Option<(OpenedJournalEntry, usize)>, GraphJournalStoreError> {
    if target_seq == 0 {
        return Ok(None);
    }
    let journal_id = genesis.id;
    let (pruned_through_seq, schedule) = {
        let read = store.begin_read()?;
        let tomb_tbl = read.open_table(GJ_PRUNE_TOMBSTONES).map_err(storage_err)?;
        let pruned_seq = load_prune_tombstone_from_table(&tomb_tbl, &journal_id)
            .map_err(map_maint_to_store_err)?
            .map_or(0u64, |(r, _)| r.pruned_through_seq);
        let res_tbl = read.open_table(GJ_FORK_RESOLUTIONS).map_err(storage_err)?;
        let resolutions =
            load_resolutions_from_table(&res_tbl, &journal_id).map_err(map_maint_to_store_err)?;
        (
            pruned_seq,
            WriterEpochSchedule::build(genesis, &resolutions),
        )
    };

    if target_seq <= pruned_through_seq {
        return Ok(None);
    }

    let is_valid_entry = |entry: &OpenedJournalEntry| -> bool {
        if entry.entry.journal_id != journal_id {
            return false;
        }
        let ws = schedule.writer_set_for_seq(entry.entry.seq);
        ws.contains(entry.signer_key()) && entry.entry.writer_set_epoch == ws.epoch
    };

    let Some(mut cur) = store.get_entry(tip_id)? else {
        return Ok(None);
    };
    if !is_valid_entry(&cur) || cur.entry.seq < target_seq {
        return Ok(None);
    }

    let mut hops = 0usize;
    while cur.entry.seq > target_seq {
        let next_id = match cur.entry.skip_prev {
            Some((skip_seq, skip_id))
                if skip_seq >= target_seq && skip_seq > pruned_through_seq =>
            {
                skip_id
            }
            _ => {
                let Some(p) = cur.entry.prev.first().copied() else {
                    return Ok(None);
                };
                p
            }
        };
        if next_id == journal_id {
            return Ok(None);
        }
        let Some(next_entry) = store.get_entry(&next_id)? else {
            return Ok(None);
        };
        if !is_valid_entry(&next_entry) || next_entry.entry.seq >= cur.entry.seq {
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

/// Full integrity verification over a journal's replay AND all 6 maintenance tables.
pub(crate) fn verify_journal_integrity_impl(
    store: &GraphJournalStore,
    starting_id: &JournalId,
    trust_policy: CheckpointTrustPolicy,
) -> Result<JournalReplayResult, GraphJournalStoreError> {
    verify_maintenance_tables(store, starting_id).map_err(map_maint_to_store_err)?;
    store.open_journal(starting_id, None, trust_policy)
}

fn verify_resolution_fence_consistency(
    genesis: &OpenedJournalGenesis,
    resolutions: &[(PersistedForkResolution, JournalForkResolution)],
    fences: &[(PersistedWriterKeyFence, WriterKeyFence)],
) -> Result<(), JournalMaintenanceError> {
    let expected_scope_digest = journal_scope_digest(&genesis.genesis.scope)?;
    let mut fences_by_signer: BTreeMap<[u8; 32], (&PersistedWriterKeyFence, &WriterKeyFence)> =
        BTreeMap::new();
    for (fence_rec, fence) in fences {
        if fence.scope_digest != expected_scope_digest {
            return Err(JournalMaintenanceError::CorruptRecord(
                "persisted writer fence scope_digest disagrees with genesis scope".to_owned(),
            ));
        }
        if fences_by_signer
            .insert(fence_rec.fenced_signer, (fence_rec, fence))
            .is_some()
        {
            return Err(JournalMaintenanceError::CorruptRecord(
                "duplicate writer fence row for fenced signer".to_owned(),
            ));
        }
    }

    let mut matched_signers: BTreeMap<[u8; 32], ForkResolutionId> = BTreeMap::new();
    for (rec, res) in resolutions {
        if res.payload.writer_fence.scope_digest != expected_scope_digest
            || res.payload.writer_fence.fenced_writer_key != rec.fenced_signer
        {
            return Err(JournalMaintenanceError::CorruptRecord(
                "persisted fork resolution fence disagrees with stored metadata".to_owned(),
            ));
        }
        let Some((fence_rec, fence)) = fences_by_signer.get(&rec.fenced_signer).copied() else {
            return Err(JournalMaintenanceError::CorruptRecord(
                "persisted fork resolution is missing matching gj_writer_fences_v1 row".to_owned(),
            ));
        };
        let expected_fence_cbor = res.payload.writer_fence.to_canonical_cbor()?;
        if fence_rec.resolution_id != rec.resolution_id
            || fence_rec.fork_proof_digest != res.payload.fork_proof_digest
            || fence_rec.common_ancestor_seq != res.payload.common_ancestor_seq
            || fence_rec.fenced_after_seq != res.payload.writer_fence.fenced_after_seq
            || *fence != res.payload.writer_fence
            || fence_rec.fence_cbor != expected_fence_cbor
            || fence_rec.committed_surviving_ids.first() != Some(&rec.winning_entry_id)
            || fence_rec.committed_surviving_ids.last() != Some(&rec.winning_head_id)
        {
            return Err(JournalMaintenanceError::CorruptRecord(
                "persisted writer fence disagrees with its parent fork resolution".to_owned(),
            ));
        }
        matched_signers.insert(rec.fenced_signer, rec.resolution_id);
    }

    for (fence_rec, _) in fences {
        if matched_signers.get(&fence_rec.fenced_signer) != Some(&fence_rec.resolution_id) {
            return Err(JournalMaintenanceError::CorruptRecord(
                "persisted writer fence has no matching parent fork resolution".to_owned(),
            ));
        }
    }
    Ok(())
}

fn verify_maintenance_tables(
    store: &GraphJournalStore,
    journal_id: &JournalId,
) -> Result<(), JournalMaintenanceError> {
    let read = store.begin_read()?;
    let genesis_tbl = read.open_table(GJ_GENESIS).map_err(storage_err)?;
    let genesis = load_genesis_from_table(&genesis_tbl, journal_id)?;

    let handovers: Vec<WitnessHandoverCheckpoint> = {
        let tbl = read.open_table(GJ_HANDOVERS).map_err(storage_err)?;
        load_handovers_from_table(&tbl, journal_id)?
            .into_iter()
            .map(|(_, h)| h)
            .collect()
    };
    let chain = verify_handover_chain(&genesis, &handovers)?;

    if let Some((_, tombstone)) = {
        let tbl = read.open_table(GJ_PRUNE_TOMBSTONES).map_err(storage_err)?;
        load_prune_tombstone_from_table(&tbl, journal_id)?
    } {
        let policy = chain.check_epoch_authority_at_seq(
            tombstone.payload.witness_epoch,
            tombstone.payload.pruned_through_seq,
        )?;
        tombstone.verify_against_policy(tombstone.payload.witness_epoch, policy)?;
    }

    let _pins = {
        let tbl = read.open_table(GJ_RETENTION_PINS).map_err(storage_err)?;
        load_retention_pins_from_table(&tbl, journal_id)?
    };

    let fences = {
        let tbl = read.open_table(GJ_WRITER_FENCES).map_err(storage_err)?;
        load_fences_from_table(&tbl, journal_id)?
    };
    let resolutions = {
        let tbl = read.open_table(GJ_FORK_RESOLUTIONS).map_err(storage_err)?;
        load_resolutions_from_table(&tbl, journal_id)?
    };
    verify_resolution_fence_consistency(&genesis, &resolutions, &fences)?;

    let archived = {
        let tbl = read.open_table(GJ_FORK_ARCHIVE).map_err(storage_err)?;
        load_archived_entries_from_table(&tbl, journal_id)?
    };
    let dispatch = ProfileDispatch::default();
    let mut archived_by_key: BTreeMap<(ForkResolutionId, [u8; DIGEST_BYTES]), [u8; DIGEST_BYTES]> =
        BTreeMap::new();
    for item in archived {
        let opened = open_entry(Envelope::decode(&item.envelope_bytes)?, &dispatch)?;
        if opened.id != item.entry_id
            || opened.entry.journal_id != *journal_id
            || opened.entry.seq != item.seq
            || *opened.signer_key() != item.signer_key
        {
            return Err(JournalMaintenanceError::CorruptRecord(
                "archived fork envelope failed cryptographic integrity check".to_owned(),
            ));
        }
        if archived_by_key
            .insert(
                (item.resolution_id, *item.entry_id.content_id().digest()),
                item.fork_proof_digest,
            )
            .is_some()
        {
            return Err(JournalMaintenanceError::CorruptRecord(
                "duplicate archived fork entry for resolution".to_owned(),
            ));
        }
    }

    let mut expected_archive_count = 0usize;
    for (rec, res) in &resolutions {
        for eid in &res.payload.archived_branch_receipt.archived_entry_ids {
            expected_archive_count = expected_archive_count.saturating_add(1);
            let key = (rec.resolution_id, *eid.content_id().digest());
            if archived_by_key.get(&key) != Some(&res.payload.fork_proof_digest) {
                return Err(JournalMaintenanceError::CorruptRecord(
                    "persisted fork resolution archived entry is missing or mismatched in gj_fork_archive_v1"
                        .to_owned(),
                ));
            }
        }
    }
    if archived_by_key.len() != expected_archive_count {
        return Err(JournalMaintenanceError::CorruptRecord(
            "gj_fork_archive_v1 contains orphaned rows without a matching fork resolution"
                .to_owned(),
        ));
    }

    Ok(())
}
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use super::*;
    use id_core::id_shape::{ContentId, HashProfile};
    use proptest::prelude::*;
    use tempfile::tempdir;

    fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
        prop::array::uniform32(any::<u8>())
    }

    fn arb_journal_id() -> impl Strategy<Value = JournalId> {
        arb_bytes32().prop_map(|d| {
            EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, d))
        })
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn empty_store_maintenance_queries_return_empty_or_false(
            journal_id in arb_journal_id(),
            signer in arb_bytes32(),
            pin_id in "[a-z0-9._-]{1,32}",
        ) {
            let dir = tempdir().unwrap();
            let store = GraphJournalStore::open(dir.path().join("gj.redb")).unwrap();
            let maint = GraphJournalMaintenanceStore::new(&store);

            prop_assert!(!has_maintenance_state(&store.db, &journal_id).unwrap());
            prop_assert!(maint.list_handovers(&journal_id).unwrap().is_empty());
            prop_assert!(maint.list_retention_pins(&journal_id).unwrap().is_empty());
            prop_assert!(maint.list_writer_fences(&journal_id).unwrap().is_empty());
            prop_assert!(!maint.is_writer_fenced(&journal_id, &signer).unwrap());
            prop_assert!(maint.list_fork_resolutions(&journal_id).unwrap().is_empty());
            prop_assert!(maint.list_archived_fork_entries(&journal_id).unwrap().is_empty());
            prop_assert_eq!(maint.get_prune_tombstone(&journal_id).unwrap(), None);
            prop_assert!(!maint.unpin_retention(&journal_id, &pin_id).unwrap());
        }

        #[test]
        fn missing_genesis_queries_fail_closed_with_genesis_not_found(
            journal_id in arb_journal_id(),
        ) {
            let dir = tempdir().unwrap();
            let store = GraphJournalStore::open(dir.path().join("gj.redb")).unwrap();
            let maint = GraphJournalMaintenanceStore::new(&store);

            let policy_err = maint.active_checkpoint_policy(&journal_id).unwrap_err();
            prop_assert!(matches!(policy_err, JournalMaintenanceError::GenesisNotFound(_)));

            let fork_err = maint.inspect_fork(&journal_id).unwrap_err();
            prop_assert!(matches!(fork_err, JournalMaintenanceError::GenesisNotFound(_)));
        }
    }
}
