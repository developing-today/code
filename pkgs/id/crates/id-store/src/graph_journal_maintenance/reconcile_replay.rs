//! Fork inspection, ACID fork reconciliation, durable writer-key fence
//! enforcement, maintenance-aware replay, bisection, and full integrity
//! verification (`IDEA-0656`, `IDEA-0655`).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::Bound;

use id_core::graph::journal::{
    JournalEntry, JournalError, JournalForkProof, JournalHighWater, JournalId, JournalMode,
    JournalPayload, JournalStatus, OpenedJournalEntry, OpenedJournalGenesis, VerificationMode,
    WriterSetSpec, advance_chain_acc, genesis_chain_acc, open_entries_batch, open_entry,
};
use id_core::graph::journal_handover::PrefixPruneTombstone;
use id_core::graph::journal_reconcile::{
    FencedEntryDecision, ForkBranchSelector, ForkResolutionPolicy, JournalForkResolution,
    ReconcileError, ReintegrationAction, WriterKeyFence, evaluate_fenced_entry,
    inspect_fork_with_writer_set, verify_fork_resolution_at_epoch,
};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::DIGEST_BYTES;
use id_core::signed_envelope::{Envelope, EnvelopeId};
use id_core::tuple::{TupleEncoder, TupleValue, decode as decode_tuple};
use redb::{ReadableTable, WriteTransaction};

use crate::graph_journal_store::{
    GJ_BY_WRITER_PREV, GJ_ENTRIES, GJ_FORK_ARCHIVE, GJ_FORK_RESOLUTIONS, GJ_GENESIS, GJ_HIGH_WATER,
    GJ_PRUNE_TOMBSTONES, GJ_WRITER_FENCES, GraphJournalStore, storage_err,
    verify_stored_envelope_digest,
};

use super::codec::{
    PersistedForkResolution, PersistedWriterKeyFence, encode_fork_archive_entry,
    encode_fork_resolution, encode_writer_fence, load_fences_from_table,
    load_resolutions_from_table,
};
use super::handover_prune::{
    load_genesis_from_table, load_high_water_from_table, load_prune_tombstone_from_table,
};
use super::types::{
    ArchivedForkEntry, JournalMaintenanceError, ReconcileOutcome, ReconcileReceipt,
    StoreForkInspection,
};

/// Writer-set epoch progression derived from genesis plus ordered fork resolutions.
#[derive(Clone, Debug)]
pub(crate) struct WriterEpochSchedule {
    transitions: Vec<(u64, WriterSetSpec)>,
}

impl WriterEpochSchedule {
    pub(crate) fn build(
        genesis: &OpenedJournalGenesis,
        resolutions: &[(PersistedForkResolution, JournalForkResolution)],
    ) -> Self {
        let mut transitions = vec![(0u64, genesis.genesis.initial_writer_set.clone())];
        for (_, res) in resolutions {
            if let Some(ws) = &res.payload.replacement_writer_set {
                transitions.push((res.payload.surviving_head_seq, ws.clone()));
            }
        }
        Self { transitions }
    }

    pub(crate) fn writer_set_for_seq(&self, seq: u64) -> &WriterSetSpec {
        let mut active = &self.transitions[0].1;
        for (after_seq, ws) in &self.transitions[1..] {
            if seq > *after_seq {
                active = ws;
            }
        }
        active
    }

    pub(crate) fn current_writer_set(&self) -> &WriterSetSpec {
        &self.transitions[self.transitions.len() - 1].1
    }

    pub(crate) fn writer_set_for_epoch(&self, epoch: u64) -> Option<&WriterSetSpec> {
        self.transitions
            .iter()
            .find(|(_, ws)| ws.epoch == epoch)
            .map(|(_, ws)| ws)
    }

    pub(crate) fn all_writers(&self) -> BTreeSet<[u8; 32]> {
        let mut set = BTreeSet::new();
        for (_, ws) in &self.transitions {
            for k in &ws.writers {
                set.insert(*k);
            }
        }
        set
    }
}

/// Result of walking a `StrictChain` inside a read or write transaction.
pub(crate) struct WalkedStrictChain {
    pub(crate) status: JournalStatus,
    pub(crate) head_seq: u64,
    pub(crate) head_id: EnvelopeId,
    pub(crate) head_acc: [u8; DIGEST_BYTES],
    pub(crate) entries_with_acc: Vec<(OpenedJournalEntry, [u8; DIGEST_BYTES])>,
    pub(crate) schedule: WriterEpochSchedule,
    pub(crate) ignored_unauthorized: usize,
}

impl WalkedStrictChain {
    pub(crate) fn writer_set_for_seq(&self, seq: u64) -> &WriterSetSpec {
        self.schedule.writer_set_for_seq(seq)
    }
}

fn entry_passes_fences(
    fences: &[(PersistedWriterKeyFence, WriterKeyFence)],
    entry: &OpenedJournalEntry,
) -> Result<bool, JournalMaintenanceError> {
    for (rec, fence) in fences {
        if *entry.signer_key() == fence.fenced_writer_key {
            let decision = evaluate_fenced_entry(
                fence,
                &rec.committed_surviving_ids,
                rec.common_ancestor_seq,
                entry,
            )?;
            if decision != FencedEntryDecision::Allowed {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

fn candidate_passes_fences(
    fences: &[(PersistedWriterKeyFence, WriterKeyFence)],
    id: EnvelopeId,
    signer: &[u8; 32],
    entry: &JournalEntry,
) -> Result<bool, JournalMaintenanceError> {
    for (rec, fence) in fences {
        fence.validate()?;
        if entry.journal_id != fence.journal_id {
            continue;
        }
        if *signer == fence.fenced_writer_key
            && entry.seq > rec.common_ancestor_seq
            && (entry.seq > fence.fenced_after_seq || !rec.committed_surviving_ids.contains(&id))
        {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(crate) fn walk_strict_chain_from_tables(
    idx_tbl: &impl ReadableTable<&'static [u8], ()>,
    entries_tbl: &impl ReadableTable<&'static [u8], &'static [u8]>,
    genesis: &OpenedJournalGenesis,
    anchor_id: EnvelopeId,
    anchor_seq: u64,
    anchor_acc: [u8; DIGEST_BYTES],
    latest_id: Option<&EnvelopeId>,
    resolutions: &[(PersistedForkResolution, JournalForkResolution)],
    fences: &[(PersistedWriterKeyFence, WriterKeyFence)],
) -> Result<WalkedStrictChain, JournalMaintenanceError> {
    let schedule = WriterEpochSchedule::build(genesis, resolutions);
    let dispatch = ProfileDispatch::default();
    let journal_bytes = genesis.id.content_id().digest();

    let mut cur_id = anchor_id;
    let mut cur_seq = anchor_seq;
    let mut visited_ids: BTreeSet<[u8; DIGEST_BYTES]> = BTreeSet::new();
    visited_ids.insert(*anchor_id.content_id().digest());
    let mut seen_fetched: BTreeSet<[u8; DIGEST_BYTES]> = BTreeSet::new();
    let mut raw_envelopes: Vec<Envelope> = Vec::new();
    let mut step_records: Vec<Vec<[u8; DIGEST_BYTES]>> = Vec::new();
    let mut ignored_unauthorized = 0usize;

    loop {
        if latest_id.is_some_and(|t| *t == cur_id) {
            break;
        }
        let expected_seq = cur_seq.saturating_add(1);
        let active_ws = schedule.writer_set_for_seq(expected_seq);
        let prev_bytes = cur_id.content_id().digest();
        let mut seen_step = BTreeSet::new();
        let mut step_candidates: Vec<(EnvelopeId, u64, Envelope)> = Vec::new();
        let mut step_ignored: Vec<([u8; DIGEST_BYTES], Envelope)> = Vec::new();

        for writer in &active_ws.writers {
            let prefix = TupleEncoder::new()
                .bytes(journal_bytes)
                .bytes(writer)
                .bytes(prev_bytes)
                .build();
            for row in idx_tbl
                .range((Bound::Included(prefix.as_slice()), Bound::Unbounded))
                .map_err(storage_err)?
            {
                let (k, _) = row.map_err(storage_err)?;
                let key_bytes = k.value();
                if !key_bytes.starts_with(&prefix) {
                    break;
                }
                let decoded = decode_tuple(key_bytes)
                    .map_err(|err| JournalMaintenanceError::CorruptRecord(err.to_string()))?;
                if let Some(TupleValue::Bytes(eid)) = decoded.get(4)
                    && let Ok(digest) = <[u8; DIGEST_BYTES]>::try_from(eid.as_slice())
                    && seen_step.insert(digest)
                    && let Some(guard) = entries_tbl.get(digest.as_slice()).map_err(storage_err)?
                {
                    let env = Envelope::decode(guard.value())?;
                    let id = verify_stored_envelope_digest(&env, digest)?;
                    env.verify_metadata_and_payload(&dispatch)?;
                    let entry = JournalEntry::from_payload(&env.payload)?;
                    if entry.journal_id == genesis.id
                        && env.body.key == *writer
                        && entry.seq == expected_seq
                        && entry.writer_set_epoch == active_ws.epoch
                        && entry.validate_for_mode(JournalMode::StrictChain).is_ok()
                        && candidate_passes_fences(fences, id, &env.body.key, &entry)?
                    {
                        step_candidates.push((id, entry.seq, env));
                    } else {
                        ignored_unauthorized += 1;
                        step_ignored.push((digest, env));
                    }
                }
            }
        }

        // Batch-verify every envelope touched at this step before folding!
        let mut step_ids = Vec::with_capacity(step_candidates.len());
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
                let Some((only_id, only_seq, only_env)) = step_candidates.into_iter().next() else {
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
                cur_id = only_id;
                cur_seq = only_seq;
                step_ids.push(only_digest);
                step_records.push(step_ids);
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
                for (cand_id, _, env) in step_candidates {
                    let d = *cand_id.content_id().digest();
                    step_ids.push(d);
                    if seen_fetched.insert(d) {
                        raw_envelopes.push(env);
                    }
                }
                step_records.push(step_ids);
                for (digest, env) in step_ignored {
                    if seen_fetched.insert(digest) {
                        raw_envelopes.push(env);
                    }
                }
                break;
            }
        }
    }

    let verified_all = open_entries_batch(raw_envelopes, &dispatch)?;
    let by_digest: BTreeMap<[u8; DIGEST_BYTES], OpenedJournalEntry> = verified_all
        .into_iter()
        .map(|o| (*o.id.content_id().digest(), o))
        .collect();

    let mut fold_id = anchor_id;
    let mut fold_seq = anchor_seq;
    let mut fold_acc = anchor_acc;
    let mut entries_with_acc: Vec<(OpenedJournalEntry, [u8; DIGEST_BYTES])> = Vec::new();

    for step in step_records {
        let mut admitted: Vec<OpenedJournalEntry> = Vec::new();
        for digest in step {
            if let Some(opened) = by_digest.get(&digest) {
                if entry_passes_fences(fences, opened)? {
                    admitted.push(opened.clone());
                } else {
                    ignored_unauthorized += 1;
                }
            }
        }
        match admitted.len() {
            0 => break,
            1 => {
                let only = admitted.remove(0);
                fold_seq = only.entry.seq;
                fold_id = only.id;
                fold_acc = advance_chain_acc(&fold_acc, &only.id);
                entries_with_acc.push((only, fold_acc));
            }
            _ => {
                admitted.sort_by_key(|e| *e.id.content_id().digest());
                let proof = JournalForkProof::canonical(
                    genesis.id,
                    *admitted[0].signer_key(),
                    admitted[0].entry.seq,
                    admitted[0].id,
                    admitted[1].id,
                );
                return Ok(WalkedStrictChain {
                    status: JournalStatus::Forked {
                        fork_seq: proof.seq,
                        fork_point: fold_id,
                        proof,
                    },
                    head_seq: fold_seq,
                    head_id: fold_id,
                    head_acc: fold_acc,
                    entries_with_acc,
                    schedule,
                    ignored_unauthorized,
                });
            }
        }
    }

    let status = if fold_seq == 0 {
        JournalStatus::Empty
    } else {
        JournalStatus::Clean {
            head_seq: fold_seq,
            heads: vec![fold_id],
            chain_acc_hash: fold_acc,
            verified_mode: VerificationMode::FullChainVerified,
        }
    };
    Ok(WalkedStrictChain {
        status,
        head_seq: fold_seq,
        head_id: fold_id,
        head_acc: fold_acc,
        entries_with_acc,
        schedule,
        ignored_unauthorized,
    })
}

pub(crate) fn walk_strict_chain_in_txn(
    txn: &WriteTransaction,
    genesis: &OpenedJournalGenesis,
    tombstone: Option<&PrefixPruneTombstone>,
    resolutions: &[(PersistedForkResolution, JournalForkResolution)],
    fences: &[(PersistedWriterKeyFence, WriterKeyFence)],
) -> Result<WalkedStrictChain, JournalMaintenanceError> {
    let idx_tbl = txn.open_table(GJ_BY_WRITER_PREV).map_err(storage_err)?;
    let entries_tbl = txn.open_table(GJ_ENTRIES).map_err(storage_err)?;
    let (anchor_id, anchor_seq, anchor_acc) = match tombstone {
        Some(t) => (
            t.payload.anchor_entry_id,
            t.payload.pruned_through_seq,
            t.payload.anchor_chain_acc_hash,
        ),
        None => (genesis.id, 0u64, genesis_chain_acc(&genesis.id)),
    };
    walk_strict_chain_from_tables(
        &idx_tbl,
        &entries_tbl,
        genesis,
        anchor_id,
        anchor_seq,
        anchor_acc,
        None,
        resolutions,
        fences,
    )
}

pub(crate) struct WalkedCausalDag {
    pub(crate) status: JournalStatus,
    pub(crate) ordered_entries: Vec<OpenedJournalEntry>,
    pub(crate) depth_by_id: BTreeMap<[u8; DIGEST_BYTES], u64>,
    pub(crate) authorized_by_id: BTreeMap<[u8; DIGEST_BYTES], OpenedJournalEntry>,
    pub(crate) schedule: WriterEpochSchedule,
    pub(crate) ignored_unauthorized: usize,
}

pub(crate) fn walk_causal_dag_from_tables(
    idx_tbl: &impl ReadableTable<&'static [u8], ()>,
    entries_tbl: &impl ReadableTable<&'static [u8], &'static [u8]>,
    genesis: &OpenedJournalGenesis,
    resolutions: &[(PersistedForkResolution, JournalForkResolution)],
    fences: &[(PersistedWriterKeyFence, WriterKeyFence)],
) -> Result<WalkedCausalDag, JournalMaintenanceError> {
    let schedule = WriterEpochSchedule::build(genesis, resolutions);
    let all_writers = schedule.all_writers();
    let dispatch = ProfileDispatch::default();
    let journal_bytes = genesis.id.content_id().digest();

    let mut visited_nodes: BTreeSet<[u8; DIGEST_BYTES]> = BTreeSet::new();
    let mut queue: VecDeque<EnvelopeId> = VecDeque::new();
    let mut raw_by_id: BTreeMap<[u8; DIGEST_BYTES], Envelope> = BTreeMap::new();

    visited_nodes.insert(*genesis.id.content_id().digest());
    queue.push_back(genesis.id);

    while let Some(node_id) = queue.pop_front() {
        let prev_bytes = node_id.content_id().digest();
        for writer in &all_writers {
            let prefix = TupleEncoder::new()
                .bytes(journal_bytes)
                .bytes(writer)
                .bytes(prev_bytes)
                .build();
            for row in idx_tbl
                .range((Bound::Included(prefix.as_slice()), Bound::Unbounded))
                .map_err(storage_err)?
            {
                let (k, _) = row.map_err(storage_err)?;
                let key_bytes = k.value();
                if !key_bytes.starts_with(&prefix) {
                    break;
                }
                let decoded = decode_tuple(key_bytes)
                    .map_err(|err| JournalMaintenanceError::CorruptRecord(err.to_string()))?;
                if let Some(TupleValue::Bytes(eid)) = decoded.get(4)
                    && let Ok(digest) = <[u8; DIGEST_BYTES]>::try_from(eid.as_slice())
                    && let Some(guard) = entries_tbl.get(digest.as_slice()).map_err(storage_err)?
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

    let raw_envelopes: Vec<Envelope> = raw_by_id.into_values().collect();
    let collected = open_entries_batch(raw_envelopes, &dispatch)?;

    let mut authorized: BTreeMap<[u8; DIGEST_BYTES], OpenedJournalEntry> = BTreeMap::new();
    let mut by_author_seq: BTreeMap<([u8; 32], u64), Vec<OpenedJournalEntry>> = BTreeMap::new();
    let mut ignored_unauthorized = 0usize;

    for opened in collected {
        if opened.entry.journal_id != genesis.id {
            continue;
        }
        let Some(ws) = schedule.writer_set_for_epoch(opened.entry.writer_set_epoch) else {
            ignored_unauthorized += 1;
            continue;
        };
        if !ws.contains(opened.signer_key()) {
            ignored_unauthorized += 1;
            continue;
        }
        if !entry_passes_fences(fences, &opened)? {
            ignored_unauthorized += 1;
            continue;
        }
        if opened
            .entry
            .validate_for_mode(JournalMode::CausalDag)
            .is_err()
        {
            continue;
        }
        let digest = *opened.id.content_id().digest();
        if let std::collections::btree_map::Entry::Vacant(slot) = authorized.entry(digest) {
            by_author_seq
                .entry((*opened.signer_key(), opened.entry.seq))
                .or_default()
                .push(opened.clone());
            slot.insert(opened);
        }
    }

    for ((signer, seq), mut group) in by_author_seq {
        if group.len() > 1 {
            group.sort_by_key(|e| *e.id.content_id().digest());
            let proof =
                JournalForkProof::canonical(genesis.id, signer, seq, group[0].id, group[1].id);
            let fork_point = group[0].entry.prev[0];
            return Ok(WalkedCausalDag {
                status: JournalStatus::Forked {
                    fork_seq: seq,
                    fork_point,
                    proof,
                },
                ordered_entries: Vec::new(),
                depth_by_id: BTreeMap::new(),
                authorized_by_id: authorized,
                schedule,
                ignored_unauthorized,
            });
        }
    }

    let genesis_digest = *genesis.id.content_id().digest();
    let mut depth: BTreeMap<[u8; DIGEST_BYTES], u64> = BTreeMap::new();
    depth.insert(genesis_digest, 0);

    let mut remaining: BTreeSet<[u8; DIGEST_BYTES]> = authorized.keys().copied().collect();
    loop {
        let mut progressed = false;
        let ready: Vec<([u8; DIGEST_BYTES], u64)> = remaining
            .iter()
            .filter_map(|digest| {
                let entry = authorized.get(digest)?;
                let mut max_parent = 0u64;
                for p in &entry.entry.prev {
                    let d = depth.get(p.content_id().digest())?;
                    if *d > max_parent {
                        max_parent = *d;
                    }
                }
                Some((*digest, max_parent + 1))
            })
            .collect();
        for (digest, d) in ready {
            depth.insert(digest, d);
            remaining.remove(&digest);
            progressed = true;
        }
        if !progressed {
            break;
        }
    }

    let mut ordered: Vec<(u64, [u8; DIGEST_BYTES], OpenedJournalEntry)> = depth
        .iter()
        .filter_map(|(digest, d)| {
            authorized
                .get(digest)
                .map(|entry| (*d, *blake3::hash(digest).as_bytes(), entry.clone()))
        })
        .collect();
    ordered.sort_by_key(|(d, hash_key, _)| (*d, *hash_key));

    let mut referenced_as_prev: BTreeSet<[u8; DIGEST_BYTES]> = BTreeSet::new();
    for (_, _, entry) in &ordered {
        for p in &entry.entry.prev {
            referenced_as_prev.insert(*p.content_id().digest());
        }
    }

    let mut applied = Vec::with_capacity(ordered.len());
    let mut chain_acc = genesis_chain_acc(&genesis.id);
    let mut max_depth = 0u64;
    for (d, _, entry) in &ordered {
        if *d > max_depth {
            max_depth = *d;
        }
        chain_acc = advance_chain_acc(&chain_acc, &entry.id);
        applied.push(entry.clone());
    }
    let heads: Vec<EnvelopeId> = ordered
        .iter()
        .filter(|(_, _, entry)| !referenced_as_prev.contains(entry.id.content_id().digest()))
        .map(|(_, _, entry)| entry.id)
        .collect();

    let status = if applied.is_empty() {
        JournalStatus::Empty
    } else {
        JournalStatus::Clean {
            head_seq: max_depth,
            heads,
            chain_acc_hash: chain_acc,
            verified_mode: VerificationMode::FullChainVerified,
        }
    };
    Ok(WalkedCausalDag {
        status,
        ordered_entries: applied,
        depth_by_id: depth,
        authorized_by_id: authorized,
        schedule,
        ignored_unauthorized,
    })
}

fn collect_strict_branch_from_tables(
    idx_tbl: &impl ReadableTable<&'static [u8], ()>,
    entries_tbl: &impl ReadableTable<&'static [u8], &'static [u8]>,
    genesis: &OpenedJournalGenesis,
    active_ws: &WriterSetSpec,
    fences: &[(PersistedWriterKeyFence, WriterKeyFence)],
    root_id: EnvelopeId,
) -> Result<Vec<OpenedJournalEntry>, JournalMaintenanceError> {
    let dispatch = ProfileDispatch::default();
    let Some(root_guard) = entries_tbl
        .get(root_id.content_id().digest().as_slice())
        .map_err(storage_err)?
    else {
        return Err(JournalMaintenanceError::CorruptRecord(
            "fork branch root entry missing from gj_entries_v1".to_owned(),
        ));
    };
    let root = open_entry(Envelope::decode(root_guard.value())?, &dispatch)?;
    let mut branch = vec![root];
    let mut visited: BTreeSet<[u8; DIGEST_BYTES]> = BTreeSet::new();
    visited.insert(*root_id.content_id().digest());
    let journal_bytes = genesis.id.content_id().digest();

    loop {
        let cur = &branch[branch.len() - 1];
        let expected_seq = cur.entry.seq.saturating_add(1);
        let prev_bytes = cur.id.content_id().digest();
        let mut nexts = Vec::new();
        let mut seen = BTreeSet::new();

        for writer in &active_ws.writers {
            let prefix = TupleEncoder::new()
                .bytes(journal_bytes)
                .bytes(writer)
                .bytes(prev_bytes)
                .build();
            for row in idx_tbl
                .range((Bound::Included(prefix.as_slice()), Bound::Unbounded))
                .map_err(storage_err)?
            {
                let (k, _) = row.map_err(storage_err)?;
                let key_bytes = k.value();
                if !key_bytes.starts_with(&prefix) {
                    break;
                }
                let decoded = decode_tuple(key_bytes)
                    .map_err(|err| JournalMaintenanceError::CorruptRecord(err.to_string()))?;
                if let Some(TupleValue::Bytes(eid)) = decoded.get(4)
                    && let Ok(digest) = <[u8; DIGEST_BYTES]>::try_from(eid.as_slice())
                    && seen.insert(digest)
                    && let Some(guard) = entries_tbl.get(digest.as_slice()).map_err(storage_err)?
                {
                    let env = Envelope::decode(guard.value())?;
                    let _ = verify_stored_envelope_digest(&env, digest)?;
                    let opened = open_entry(env, &dispatch)?;
                    if opened.entry.seq == expected_seq
                        && opened.entry.writer_set_epoch == active_ws.epoch
                        && entry_passes_fences(fences, &opened)?
                    {
                        nexts.push(opened);
                    }
                }
            }
        }

        if nexts.len() != 1 {
            break;
        }
        let next = nexts.remove(0);
        if !visited.insert(*next.id.content_id().digest()) {
            break;
        }
        branch.push(next);
    }

    Ok(branch)
}

fn collect_dag_causal_cone(
    authorized: &BTreeMap<[u8; DIGEST_BYTES], OpenedJournalEntry>,
    active_ws: &WriterSetSpec,
    root_id: EnvelopeId,
    exclude_root: EnvelopeId,
) -> Result<Vec<OpenedJournalEntry>, JournalMaintenanceError> {
    let root_digest = *root_id.content_id().digest();
    let exclude_digest = *exclude_root.content_id().digest();
    let Some(root_entry) = authorized.get(&root_digest).cloned() else {
        return Err(JournalMaintenanceError::CorruptRecord(
            "CausalDag fork root missing from authorized set".to_owned(),
        ));
    };

    // Reachability sets from root_id and exclude_root within active_ws.epoch.
    let reachable_from = |start: [u8; DIGEST_BYTES]| -> BTreeSet<[u8; DIGEST_BYTES]> {
        let mut set = BTreeSet::new();
        set.insert(start);
        loop {
            let mut added = false;
            for (d, e) in authorized {
                if e.entry.writer_set_epoch == active_ws.epoch
                    && !set.contains(d)
                    && e.entry
                        .prev
                        .iter()
                        .any(|p| set.contains(p.content_id().digest()))
                {
                    set.insert(*d);
                    added = true;
                }
            }
            if !added {
                break;
            }
        }
        set
    };

    let reach_own = reachable_from(root_digest);
    let reach_other = reachable_from(exclude_digest);
    let exclusive: BTreeSet<[u8; DIGEST_BYTES]> =
        reach_own.difference(&reach_other).copied().collect();

    // Order exclusive cone deterministically starting with root_entry, then
    // (distance_from_root, BLAKE3(id)).
    let mut dist: BTreeMap<[u8; DIGEST_BYTES], u64> = BTreeMap::new();
    dist.insert(root_digest, 0);
    let mut remaining: BTreeSet<[u8; DIGEST_BYTES]> = exclusive;
    remaining.remove(&root_digest);
    loop {
        let mut progressed = false;
        let ready: Vec<([u8; DIGEST_BYTES], u64)> = remaining
            .iter()
            .filter_map(|d| {
                let entry = authorized.get(d)?;
                let min_parent = entry
                    .entry
                    .prev
                    .iter()
                    .filter_map(|p| dist.get(p.content_id().digest()).copied())
                    .min()?;
                Some((*d, min_parent + 1))
            })
            .collect();
        for (d, dep) in ready {
            dist.insert(d, dep);
            remaining.remove(&d);
            progressed = true;
        }
        if !progressed {
            break;
        }
    }

    let mut ordered: Vec<(u64, [u8; DIGEST_BYTES], OpenedJournalEntry)> = dist
        .into_iter()
        .filter(|(d, _)| *d != root_digest)
        .filter_map(|(d, dep)| {
            authorized
                .get(&d)
                .map(|e| (dep, *blake3::hash(&d).as_bytes(), e.clone()))
        })
        .collect();
    ordered.sort_by_key(|(dep, h, _)| (*dep, *h));

    let mut out = Vec::with_capacity(ordered.len() + 1);
    out.push(root_entry);
    for (_, _, e) in ordered {
        out.push(e);
    }
    Ok(out)
}

struct ForkInspectionWithRawBranches {
    inspection: StoreForkInspection,
    active_ws: WriterSetSpec,
    branch_a_entries: Vec<OpenedJournalEntry>,
    branch_b_entries: Vec<OpenedJournalEntry>,
}

fn inspect_fork_from_tables(
    idx_tbl: &impl ReadableTable<&'static [u8], ()>,
    entries_tbl: &impl ReadableTable<&'static [u8], &'static [u8]>,
    genesis: &OpenedJournalGenesis,
    tombstone: Option<&PrefixPruneTombstone>,
    local_hw: Option<JournalHighWater>,
    resolutions: &[(PersistedForkResolution, JournalForkResolution)],
    fences: &[(PersistedWriterKeyFence, WriterKeyFence)],
) -> Result<ForkInspectionWithRawBranches, JournalMaintenanceError> {
    let active_fenced_writers: BTreeSet<[u8; 32]> =
        fences.iter().map(|(r, _)| r.fenced_signer).collect();

    match genesis.genesis.mode {
        JournalMode::StrictChain => {
            let (anchor_id, anchor_seq, anchor_acc) = match tombstone {
                Some(t) => (
                    t.payload.anchor_entry_id,
                    t.payload.pruned_through_seq,
                    t.payload.anchor_chain_acc_hash,
                ),
                None => (genesis.id, 0u64, genesis_chain_acc(&genesis.id)),
            };
            let walked = walk_strict_chain_from_tables(
                idx_tbl,
                entries_tbl,
                genesis,
                anchor_id,
                anchor_seq,
                anchor_acc,
                None,
                resolutions,
                fences,
            )?;
            let JournalStatus::Forked {
                fork_seq, proof, ..
            } = walked.status
            else {
                return Err(JournalMaintenanceError::JournalNotForked(genesis.id));
            };
            let active_ws = walked.schedule.writer_set_for_seq(fork_seq).clone();
            let branch_a = collect_strict_branch_from_tables(
                idx_tbl,
                entries_tbl,
                genesis,
                &active_ws,
                fences,
                proof.entry_a,
            )?;
            let branch_b = collect_strict_branch_from_tables(
                idx_tbl,
                entries_tbl,
                genesis,
                &active_ws,
                fences,
                proof.entry_b,
            )?;
            let report =
                inspect_fork_with_writer_set(genesis, &active_ws, &proof, &branch_a, &branch_b)?;
            let common_ancestor_chain_acc = walked.head_acc;

            let branch_compat = |entries: &[OpenedJournalEntry]| -> bool {
                let Some(hw) = local_hw.as_ref() else {
                    return true;
                };
                if hw.seq <= report.common_ancestor_seq {
                    if hw.seq < anchor_seq {
                        return true;
                    }
                    if hw.seq == anchor_seq {
                        return hw.entry_id == anchor_id && hw.chain_acc_hash == anchor_acc;
                    }
                    return walked.entries_with_acc.iter().any(|(e, acc)| {
                        e.entry.seq == hw.seq && e.id == hw.entry_id && *acc == hw.chain_acc_hash
                    });
                }
                let mut acc = common_ancestor_chain_acc;
                for e in entries {
                    acc = advance_chain_acc(&acc, &e.id);
                    if e.entry.seq == hw.seq {
                        return e.id == hw.entry_id && acc == hw.chain_acc_hash;
                    }
                }
                false
            };

            let inspection = StoreForkInspection {
                branch_a_compatible_with_hw: branch_compat(&branch_a),
                branch_b_compatible_with_hw: branch_compat(&branch_b),
                report,
                common_ancestor_chain_acc,
                local_high_water: local_hw,
                active_writer_epoch: active_ws.epoch,
                active_fenced_writers,
            };
            Ok(ForkInspectionWithRawBranches {
                inspection,
                active_ws,
                branch_a_entries: branch_a,
                branch_b_entries: branch_b,
            })
        }
        JournalMode::CausalDag => {
            let walked =
                walk_causal_dag_from_tables(idx_tbl, entries_tbl, genesis, resolutions, fences)?;
            let JournalStatus::Forked { proof, .. } = walked.status else {
                return Err(JournalMaintenanceError::JournalNotForked(genesis.id));
            };
            let active_ws = walked.schedule.current_writer_set().clone();
            let branch_a = collect_dag_causal_cone(
                &walked.authorized_by_id,
                &active_ws,
                proof.entry_a,
                proof.entry_b,
            )?;
            let branch_b = collect_dag_causal_cone(
                &walked.authorized_by_id,
                &active_ws,
                proof.entry_b,
                proof.entry_a,
            )?;
            let report =
                inspect_fork_with_writer_set(genesis, &active_ws, &proof, &branch_a, &branch_b)?;
            let common_ancestor_chain_acc = genesis_chain_acc(&genesis.id);

            let a_digests: BTreeSet<[u8; DIGEST_BYTES]> = branch_a
                .iter()
                .map(|e| *e.id.content_id().digest())
                .collect();
            let b_digests: BTreeSet<[u8; DIGEST_BYTES]> = branch_b
                .iter()
                .map(|e| *e.id.content_id().digest())
                .collect();
            let first_compat = local_hw
                .as_ref()
                .is_none_or(|hw| !b_digests.contains(hw.entry_id.content_id().digest()));
            let second_compat = local_hw
                .as_ref()
                .is_none_or(|hw| !a_digests.contains(hw.entry_id.content_id().digest()));

            let inspection = StoreForkInspection {
                report,
                common_ancestor_chain_acc,
                local_high_water: local_hw,
                branch_a_compatible_with_hw: first_compat,
                branch_b_compatible_with_hw: second_compat,
                active_writer_epoch: active_ws.epoch,
                active_fenced_writers,
            };
            Ok(ForkInspectionWithRawBranches {
                inspection,
                active_ws,
                branch_a_entries: branch_a,
                branch_b_entries: branch_b,
            })
        }
    }
}

pub(crate) fn inspect_fork_impl(
    store: &GraphJournalStore,
    journal_id: &JournalId,
) -> Result<StoreForkInspection, JournalMaintenanceError> {
    let read = store.begin_read()?;
    let genesis_tbl = read.open_table(GJ_GENESIS).map_err(storage_err)?;
    let genesis = load_genesis_from_table(&genesis_tbl, journal_id)?;
    let tomb_tbl = read.open_table(GJ_PRUNE_TOMBSTONES).map_err(storage_err)?;
    let tombstone_opt = load_prune_tombstone_from_table(&tomb_tbl, journal_id)?;
    let hw_tbl = read.open_table(GJ_HIGH_WATER).map_err(storage_err)?;
    let local_hw = load_high_water_from_table(&hw_tbl, journal_id)?;
    let res_tbl = read.open_table(GJ_FORK_RESOLUTIONS).map_err(storage_err)?;
    let resolutions = load_resolutions_from_table(&res_tbl, journal_id)?;
    let fence_tbl = read.open_table(GJ_WRITER_FENCES).map_err(storage_err)?;
    let fences = load_fences_from_table(&fence_tbl, journal_id)?;
    let idx_tbl = read.open_table(GJ_BY_WRITER_PREV).map_err(storage_err)?;
    let entries_tbl = read.open_table(GJ_ENTRIES).map_err(storage_err)?;

    let out = inspect_fork_from_tables(
        &idx_tbl,
        &entries_tbl,
        &genesis,
        tombstone_opt.as_ref().map(|(_, t)| t),
        local_hw,
        &resolutions,
        &fences,
    )?;
    Ok(out.inspection)
}

pub(crate) fn receipt_from_persisted(rec: &PersistedForkResolution) -> ReconcileReceipt {
    ReconcileReceipt {
        journal_id: rec.journal_id,
        resolution_id: rec.resolution_id,
        fork_proof_digest: rec.fork_proof_digest,
        fork_seq: rec.fork_seq,
        surviving_branch: rec.surviving_branch,
        winning_entry_id: rec.winning_entry_id,
        winning_head_id: rec.winning_head_id,
        winning_head_seq: rec.winning_head_seq,
        winning_chain_acc_hash: rec.winning_chain_acc_hash,
        losing_entry_id: rec.losing_entry_id,
        fenced_signer: rec.fenced_signer,
        successor_epoch: rec.successor_epoch,
        archived_entry_ids: rec.archived_entry_ids.clone(),
        reintegration_entry_ids: rec.reintegration_entry_ids.clone(),
    }
}

fn entry_payload_digest(entry: &OpenedJournalEntry) -> [u8; DIGEST_BYTES] {
    match &entry.entry.payload {
        JournalPayload::InlineCbor(bytes) => *blake3::hash(bytes).as_bytes(),
        JournalPayload::BlobRef(blob_id) => *blob_id.content_id().digest(),
    }
}

/// Atomically reconcile a forked journal: persist `WriterKeyFence`, archive
/// losing branch envelopes byte-for-byte in `gj_fork_archive_v1`, physically
/// remove losing rows from active replay tables, persist `JournalForkResolution`,
/// commit optional reintegration entries, and unfreeze `JournalStatus::Forked`.
pub(crate) fn reconcile_fork_impl(
    store: &GraphJournalStore,
    resolution: &JournalForkResolution,
    policy: &ForkResolutionPolicy,
    reintegration_entries: &[OpenedJournalEntry],
) -> Result<ReconcileOutcome, JournalMaintenanceError> {
    resolution.payload.validate()?;
    let res_cbor = resolution.to_canonical_cbor()?;
    let decoded = JournalForkResolution::decode_canonical(&res_cbor)?;
    let res_id = decoded.resolution_id()?;
    let _approvers = decoded.verify_signatures(policy)?;
    let journal_id = decoded.payload.journal_id;

    // Pre-verify all reintegration envelopes in batch BEFORE opening write txn.
    let dispatch = ProfileDispatch::default();
    let mut reint_encoded = Vec::with_capacity(reintegration_entries.len());
    let mut reint_envelopes = Vec::with_capacity(reintegration_entries.len());
    for entry in reintegration_entries {
        let bytes = entry.envelope.canonical_bytes()?;
        reint_envelopes.push(Envelope::decode(&bytes)?);
        reint_encoded.push(bytes);
    }
    let verified_reint = open_entries_batch(reint_envelopes, &dispatch)?;
    for (expected, opened) in reintegration_entries.iter().zip(verified_reint.iter()) {
        if opened.id != expected.id {
            return Err(JournalMaintenanceError::InvalidReintegration(
                "reintegration entry ID disagrees with signed envelope".to_owned(),
            ));
        }
    }
    let reint_ids: Vec<EnvelopeId> = verified_reint.iter().map(|e| e.id).collect();

    let txn = store.begin_write()?;
    let outcome = {
        let genesis = {
            let tbl = txn.open_table(GJ_GENESIS).map_err(storage_err)?;
            load_genesis_from_table(&tbl, &journal_id)?
        };
        let existing_resolutions = {
            let tbl = txn.open_table(GJ_FORK_RESOLUTIONS).map_err(storage_err)?;
            load_resolutions_from_table(&tbl, &journal_id)?
        };

        // 1. Idempotency & equivocation check against existing resolutions.
        for (existing_rec, _) in &existing_resolutions {
            let same_proof = existing_rec.fork_proof_digest == decoded.payload.fork_proof_digest;
            let same_epoch = decoded
                .payload
                .replacement_writer_set
                .as_ref()
                .is_some_and(|ws| ws.epoch == existing_rec.successor_epoch);
            if same_proof || same_epoch {
                if existing_rec.resolution_cbor == res_cbor
                    && existing_rec.reintegration_entry_ids == reint_ids
                {
                    return Ok(ReconcileOutcome::AlreadyReconciled(receipt_from_persisted(
                        existing_rec,
                    )));
                }
                return Err(JournalMaintenanceError::Conflict(
                    "conflicting fork resolution for same fork proof or successor epoch".to_owned(),
                ));
            }
        }

        // 2. Inspect active fork inside the write transaction.
        let tombstone_opt = {
            let tbl = txn.open_table(GJ_PRUNE_TOMBSTONES).map_err(storage_err)?;
            load_prune_tombstone_from_table(&tbl, &journal_id)?
        };
        let local_hw = {
            let tbl = txn.open_table(GJ_HIGH_WATER).map_err(storage_err)?;
            load_high_water_from_table(&tbl, &journal_id)?
        };
        let existing_fences = {
            let tbl = txn.open_table(GJ_WRITER_FENCES).map_err(storage_err)?;
            load_fences_from_table(&tbl, &journal_id)?
        };

        let raw_insp = {
            let idx_tbl = txn.open_table(GJ_BY_WRITER_PREV).map_err(storage_err)?;
            let entries_tbl = txn.open_table(GJ_ENTRIES).map_err(storage_err)?;
            inspect_fork_from_tables(
                &idx_tbl,
                &entries_tbl,
                &genesis,
                tombstone_opt.as_ref().map(|(_, t)| t),
                local_hw,
                &existing_resolutions,
                &existing_fences,
            )?
        };

        // 3. Verify resolution cryptographically against active writer set and inspected report.
        let verified = verify_fork_resolution_at_epoch(
            &genesis,
            &raw_insp.active_ws,
            &raw_insp.inspection.report,
            raw_insp.inspection.common_ancestor_chain_acc,
            &decoded,
            policy,
        )?;

        // 4. Verify replacement writer set epoch is exact +1 when supplied.
        let (successor_epoch, successor_ws): (u64, Option<&WriterSetSpec>) = if let Some(ws) =
            &decoded.payload.replacement_writer_set
        {
            let expected_epoch = raw_insp.active_ws.epoch.checked_add(1).ok_or_else(|| {
                JournalMaintenanceError::Reconcile(ReconcileError::InvalidField {
                    field: "replacement_writer_set.epoch",
                    detail: "writer set epoch overflow".to_owned(),
                })
            })?;
            if ws.epoch != expected_epoch {
                return Err(JournalMaintenanceError::Reconcile(
                    ReconcileError::FencedKeyStillAuthorized {
                        detail: format!(
                            "replacement_writer_set epoch {} must equal active epoch + 1 ({expected_epoch})",
                            ws.epoch
                        ),
                    },
                ));
            }
            (ws.epoch, Some(ws))
        } else {
            (raw_insp.active_ws.epoch, None)
        };

        // 5. Enforce local high-water compatibility (never permit rollback!).
        let hw_ok = match decoded.payload.surviving_branch {
            ForkBranchSelector::BranchA => raw_insp.inspection.branch_a_compatible_with_hw,
            ForkBranchSelector::BranchB => raw_insp.inspection.branch_b_compatible_with_hw,
        };
        if !hw_ok {
            let pinned_seq = local_hw.map_or(0, |hw| hw.seq);
            return Err(JournalError::RollbackDetected {
                pinned_seq,
                detail: "selected surviving branch contradicts local high-water pin".to_owned(),
            }
            .into());
        }

        // 6. Validate reintegration_entries against successor writer set, fences, and plan.
        let (winning_entries, losing_entries) = match decoded.payload.surviving_branch {
            ForkBranchSelector::BranchA => (&raw_insp.branch_a_entries, &raw_insp.branch_b_entries),
            ForkBranchSelector::BranchB => (&raw_insp.branch_b_entries, &raw_insp.branch_a_entries),
        };
        let winning_entry_id = winning_entries[0].id;
        let losing_entry_id = losing_entries[0].id;
        let winning_head_id = decoded.payload.surviving_head_id;
        let winning_head_seq = decoded.payload.surviving_head_seq;
        let fenced_signer = verified.writer_fence.fenced_writer_key;

        if !verified_reint.is_empty() {
            let Some(ws) = successor_ws else {
                return Err(JournalMaintenanceError::InvalidReintegration(
                    "reintegration_entries require replacement_writer_set".to_owned(),
                ));
            };
            let mut prev_id = winning_head_id;
            let mut expected_seq = winning_head_seq.saturating_add(1);
            let mut seen_reint = BTreeSet::new();
            seen_reint.insert(*winning_head_id.content_id().digest());
            for entry in &verified_reint {
                if entry.entry.journal_id != journal_id {
                    return Err(JournalMaintenanceError::InvalidReintegration(
                        "reintegration entry belongs to another journal".to_owned(),
                    ));
                }
                if *entry.signer_key() == fenced_signer
                    || raw_insp
                        .inspection
                        .active_fenced_writers
                        .contains(entry.signer_key())
                {
                    return Err(JournalMaintenanceError::InvalidReintegration(
                        "reintegration entry signed by fenced writer".to_owned(),
                    ));
                }
                if !ws.contains(entry.signer_key()) || entry.entry.writer_set_epoch != ws.epoch {
                    return Err(JournalMaintenanceError::InvalidReintegration(
                        "reintegration entry signer or epoch not authorized by replacement_writer_set"
                            .to_owned(),
                    ));
                }
                entry
                    .entry
                    .validate_for_mode(genesis.genesis.mode)
                    .map_err(|err| {
                        JournalMaintenanceError::InvalidReintegration(err.to_string())
                    })?;
                match genesis.genesis.mode {
                    JournalMode::StrictChain => {
                        if entry.entry.seq != expected_seq || entry.entry.prev[0] != prev_id {
                            return Err(JournalMaintenanceError::InvalidReintegration(format!(
                                "reintegration StrictChain entry must chain seq={expected_seq} prev={prev_id:?}"
                            )));
                        }
                        prev_id = entry.id;
                        expected_seq = expected_seq.saturating_add(1);
                    }
                    JournalMode::CausalDag => {
                        if !entry
                            .entry
                            .prev
                            .iter()
                            .any(|p| seen_reint.contains(p.content_id().digest()))
                        {
                            return Err(JournalMaintenanceError::InvalidReintegration(
                                "reintegration CausalDag entry must link winning head or prior reintegration entry"
                                    .to_owned(),
                            ));
                        }
                        seen_reint.insert(*entry.id.content_id().digest());
                    }
                }
            }
        }

        if let Some(plan) = &decoded.payload.reintegration_plan {
            let replay_steps: Vec<(u64, [u8; DIGEST_BYTES])> = plan
                .steps
                .iter()
                .filter_map(|step| match step {
                    ReintegrationAction::ReplayAsSuccessor {
                        source_payload_digest,
                        target_seq_offset,
                        ..
                    } => Some((*target_seq_offset, *source_payload_digest)),
                    ReintegrationAction::ArchiveOnly { .. }
                    | ReintegrationAction::SupersedeWithManualPayload { .. } => None,
                })
                .collect();
            if replay_steps.len() != verified_reint.len() {
                return Err(JournalMaintenanceError::InvalidReintegration(format!(
                    "reintegration_plan declares {} ReplayAsSuccessor steps, got {} entries",
                    replay_steps.len(),
                    verified_reint.len()
                )));
            }
            for (offset, expected_payload_digest) in replay_steps {
                let idx = usize::try_from(offset - 1).map_err(|_err| {
                    JournalMaintenanceError::InvalidReintegration("offset out of range".to_owned())
                })?;
                let entry = &verified_reint[idx];
                if entry_payload_digest(entry) != expected_payload_digest {
                    return Err(JournalMaintenanceError::InvalidReintegration(format!(
                        "reintegration entry at offset {offset} payload digest disagrees with plan"
                    )));
                }
            }
        }

        // 7. Atomic 6-way commit inside ONE WriteTransaction!
        // (a) Persist WriterKeyFence.
        let committed_surviving_ids: Vec<EnvelopeId> =
            winning_entries.iter().map(|e| e.id).collect();
        let persisted_fence = PersistedWriterKeyFence {
            journal_id,
            fenced_signer,
            resolution_id: res_id,
            common_ancestor_seq: decoded.payload.common_ancestor_seq,
            fenced_after_seq: verified.writer_fence.fenced_after_seq,
            fork_proof_digest: decoded.payload.fork_proof_digest,
            committed_surviving_ids,
            fence_cbor: verified.writer_fence.to_canonical_cbor()?,
        };
        let fence_key = TupleEncoder::new()
            .bytes(journal_id.content_id().digest())
            .bytes(&fenced_signer)
            .build();
        let fence_val = encode_writer_fence(&persisted_fence)?;
        {
            let mut tbl = txn.open_table(GJ_WRITER_FENCES).map_err(storage_err)?;
            tbl.insert(fence_key.as_slice(), fence_val.as_slice())
                .map_err(storage_err)?;
        }

        // (b) Archive EVERY losing-branch envelope byte-for-byte in GJ_FORK_ARCHIVE.
        let mut archived_entry_ids = Vec::with_capacity(losing_entries.len());
        let mut losing_digests: BTreeSet<[u8; DIGEST_BYTES]> = BTreeSet::new();
        {
            let mut archive_tbl = txn.open_table(GJ_FORK_ARCHIVE).map_err(storage_err)?;
            for lost in losing_entries {
                let env_bytes = lost.envelope.canonical_bytes()?;
                let archived = ArchivedForkEntry {
                    journal_id,
                    resolution_id: res_id,
                    fork_proof_digest: decoded.payload.fork_proof_digest,
                    seq: lost.entry.seq,
                    entry_id: lost.id,
                    signer_key: *lost.signer_key(),
                    envelope_bytes: env_bytes,
                };
                let seq_i64 = i64::try_from(lost.entry.seq).unwrap_or(i64::MAX);
                let arch_key = TupleEncoder::new()
                    .bytes(journal_id.content_id().digest())
                    .bytes(res_id.as_bytes())
                    .int(seq_i64)
                    .bytes(lost.id.content_id().digest())
                    .build();
                let arch_val = encode_fork_archive_entry(&archived)?;
                archive_tbl
                    .insert(arch_key.as_slice(), arch_val.as_slice())
                    .map_err(storage_err)?;
                archived_entry_ids.push(lost.id);
                losing_digests.insert(*lost.id.content_id().digest());
            }
        }

        // (c) Physically remove losing-branch rows from GJ_ENTRIES and GJ_BY_WRITER_PREV.
        {
            let mut entries_tbl = txn.open_table(GJ_ENTRIES).map_err(storage_err)?;
            for digest in &losing_digests {
                let _ = entries_tbl.remove(digest.as_slice()).map_err(storage_err)?;
            }
            let mut idx_tbl = txn.open_table(GJ_BY_WRITER_PREV).map_err(storage_err)?;
            for lost in losing_entries {
                let seq_i64 = i64::try_from(lost.entry.seq).unwrap_or(i64::MAX);
                for prev in &lost.entry.prev {
                    let key = TupleEncoder::new()
                        .bytes(journal_id.content_id().digest())
                        .bytes(lost.signer_key())
                        .bytes(prev.content_id().digest())
                        .int(seq_i64)
                        .bytes(lost.id.content_id().digest())
                        .build();
                    let _ = idx_tbl.remove(key.as_slice()).map_err(storage_err)?;
                }
            }
        }

        // (d) Persist ForkResolution record.
        let next_res_seq = (existing_resolutions.len() as u64) + 1;
        let persisted_res = PersistedForkResolution {
            journal_id,
            resolution_seq: next_res_seq,
            resolution_id: res_id,
            fork_proof_digest: decoded.payload.fork_proof_digest,
            fork_seq: raw_insp.inspection.report.fork_proof.seq,
            surviving_branch: decoded.payload.surviving_branch,
            winning_entry_id,
            winning_head_id,
            winning_head_seq,
            winning_chain_acc_hash: verified.unfrozen_high_water.chain_acc_hash,
            losing_entry_id,
            fenced_signer,
            successor_epoch,
            resolution_cbor: res_cbor,
            archived_entry_ids,
            reintegration_entry_ids: reint_ids,
        };
        let res_seq_i64 = i64::try_from(next_res_seq).unwrap_or(i64::MAX);
        let res_key = TupleEncoder::new()
            .bytes(journal_id.content_id().digest())
            .int(res_seq_i64)
            .build();
        let res_val = encode_fork_resolution(&persisted_res)?;
        {
            let mut res_tbl = txn.open_table(GJ_FORK_RESOLUTIONS).map_err(storage_err)?;
            res_tbl
                .insert(res_key.as_slice(), res_val.as_slice())
                .map_err(storage_err)?;
        }

        // (e) Insert validated reintegration entries into GJ_ENTRIES and GJ_BY_WRITER_PREV.
        {
            let mut entries_tbl = txn.open_table(GJ_ENTRIES).map_err(storage_err)?;
            let mut idx_tbl = txn.open_table(GJ_BY_WRITER_PREV).map_err(storage_err)?;
            for (opened, env_bytes) in verified_reint.iter().zip(reint_encoded.iter()) {
                let eid = opened.id.content_id().digest();
                if let Some(existing) = entries_tbl.get(eid.as_slice()).map_err(storage_err)? {
                    if existing.value() != env_bytes.as_slice() {
                        return Err(JournalMaintenanceError::Conflict(
                            "conflicting entry bytes for reintegration entry".to_owned(),
                        ));
                    }
                } else {
                    entries_tbl
                        .insert(eid.as_slice(), env_bytes.as_slice())
                        .map_err(storage_err)?;
                    let seq_i64 = i64::try_from(opened.entry.seq).unwrap_or(i64::MAX);
                    for prev in &opened.entry.prev {
                        let key = TupleEncoder::new()
                            .bytes(journal_id.content_id().digest())
                            .bytes(opened.signer_key())
                            .bytes(prev.content_id().digest())
                            .int(seq_i64)
                            .bytes(eid)
                            .build();
                        idx_tbl.insert(key.as_slice(), ()).map_err(storage_err)?;
                    }
                }
            }
        }

        ReconcileOutcome::Reconciled(receipt_from_persisted(&persisted_res))
    };
    txn.commit().map_err(storage_err)?;
    Ok(outcome)
}
