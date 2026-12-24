//! Transactional witness-set handover, monotonic retention pins, verifiable
//! prefix pruning, and `PartitionGcBarrier` snapshot pinning (`IDEA-0655`).

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;

use id_core::graph::journal::{
    CheckpointTrustPolicy, JournalCheckpointPolicy, JournalError, JournalHighWater, JournalId,
    JournalMode, JournalPayload, JournalStatus, OpenedJournalCheckpoint, OpenedJournalEntry,
    OpenedJournalGenesis, genesis_chain_acc, open_checkpoints_batch, open_genesis,
};
use id_core::graph::journal_handover::{
    HandoverError, PrefixPruneTombstone, WitnessHandoverCheckpoint, compute_anchor_digest,
    verify_checkpoint_at_epoch, verify_handover_chain, verify_pruned_journal_continuity,
};
use id_core::hash_profile::ProfileDispatch;
use id_core::hex::hex_encode;
use id_core::id_shape::DIGEST_BYTES;
use id_core::signed_envelope::{Envelope, EnvelopeId};
use id_core::tuple::{TupleEncoder, TupleValue, decode as decode_tuple};
use redb::{ReadableTable, WriteTransaction};

use crate::graph_gc::{BlobObjectId, PartitionGcBarrier};
use crate::graph_journal_store::{
    GJ_BY_WRITER_PREV, GJ_CHECKPOINTS, GJ_ENTRIES, GJ_GENESIS, GJ_HANDOVERS, GJ_HIGH_WATER,
    GJ_PRUNE_TOMBSTONES, GJ_RETENTION_PINS, GraphJournalStore, GraphJournalStoreError, storage_err,
    verify_stored_envelope_digest,
};

use super::codec::{
    PersistedHandoverRecord, PersistedPruneTombstone, decode_handover_record,
    decode_prune_tombstone, decode_retention_pin, encode_handover_record, encode_prune_tombstone,
    encode_retention_pin, load_fences_from_table, load_resolutions_from_table,
};
use super::reconcile_replay::{WalkedStrictChain, walk_strict_chain_in_txn};
use super::types::{
    HandoverOutcome, JournalMaintenanceError, JournalRetentionPin, PruneOutcome, PruneReport,
};

pub(crate) fn load_genesis_from_table(
    table: &impl ReadableTable<&'static [u8], &'static [u8]>,
    journal_id: &JournalId,
) -> Result<OpenedJournalGenesis, JournalMaintenanceError> {
    let Some(guard) = table
        .get(journal_id.content_id().digest().as_slice())
        .map_err(storage_err)?
    else {
        return Err(JournalMaintenanceError::GenesisNotFound(*journal_id));
    };
    let opened = open_genesis(
        Envelope::decode(guard.value())?,
        &ProfileDispatch::default(),
    )?;
    if opened.id != *journal_id {
        return Err(JournalMaintenanceError::CorruptRecord(
            "stored genesis digest mismatch".to_owned(),
        ));
    }
    Ok(opened)
}

pub(crate) fn load_high_water_from_table(
    table: &impl ReadableTable<&'static [u8], &'static [u8]>,
    journal_id: &JournalId,
) -> Result<Option<JournalHighWater>, JournalMaintenanceError> {
    let Some(guard) = table
        .get(journal_id.content_id().digest().as_slice())
        .map_err(storage_err)?
    else {
        return Ok(None);
    };
    Ok(Some(JournalHighWater::from_cbor_bytes(guard.value())?))
}

pub(crate) fn load_handovers_from_table(
    table: &impl ReadableTable<&'static [u8], &'static [u8]>,
    journal_id: &JournalId,
) -> Result<Vec<(PersistedHandoverRecord, WitnessHandoverCheckpoint)>, JournalMaintenanceError> {
    let prefix = TupleEncoder::new()
        .bytes(journal_id.content_id().digest())
        .build();
    let mut out = Vec::new();
    for row in table
        .range((Bound::Included(prefix.as_slice()), Bound::Unbounded))
        .map_err(storage_err)?
    {
        let (k, v) = row.map_err(storage_err)?;
        let key_bytes = k.value();
        if !key_bytes.starts_with(&prefix) {
            break;
        }
        let decoded = decode_tuple(key_bytes)
            .map_err(|err| JournalMaintenanceError::CorruptRecord(err.to_string()))?;
        let Some(TupleValue::Int(to_epoch_i64)) = decoded.get(1) else {
            return Err(JournalMaintenanceError::CorruptRecord(
                "malformed handover table key".to_owned(),
            ));
        };
        let to_epoch = u64::try_from(*to_epoch_i64).map_err(|_err| {
            JournalMaintenanceError::CorruptRecord("negative handover epoch key".to_owned())
        })?;
        let rec = decode_handover_record(v.value(), journal_id, to_epoch)?;
        let checkpoint = WitnessHandoverCheckpoint::decode_canonical(&rec.handover_cbor)?;
        if checkpoint.payload.journal_id != *journal_id
            || checkpoint.payload.from_epoch != rec.from_epoch
            || checkpoint.payload.to_epoch != rec.to_epoch
            || checkpoint.payload.anchor_seq != rec.anchor_seq
            || checkpoint.payload.anchor_entry_id != rec.anchor_entry_id
            || checkpoint.payload.anchor_chain_acc_hash != rec.anchor_chain_acc_hash
        {
            return Err(JournalMaintenanceError::CorruptRecord(
                "handover record metadata disagrees with handover_cbor".to_owned(),
            ));
        }
        out.push((rec, checkpoint));
    }
    Ok(out)
}

pub(crate) fn load_prune_tombstone_from_table(
    table: &impl ReadableTable<&'static [u8], &'static [u8]>,
    journal_id: &JournalId,
) -> Result<Option<(PersistedPruneTombstone, PrefixPruneTombstone)>, JournalMaintenanceError> {
    let Some(guard) = table
        .get(journal_id.content_id().digest().as_slice())
        .map_err(storage_err)?
    else {
        return Ok(None);
    };
    let rec = decode_prune_tombstone(guard.value(), journal_id)?;
    let tombstone = PrefixPruneTombstone::decode_canonical(&rec.tombstone_cbor)?;
    if tombstone.payload.journal_id != *journal_id
        || tombstone.payload.pruned_through_seq != rec.pruned_through_seq
        || tombstone.payload.anchor_checkpoint_id != rec.anchor_checkpoint_id
        || tombstone.payload.anchor_entry_id != rec.anchor_entry_id
        || tombstone.payload.anchor_chain_acc_hash != rec.anchor_chain_acc_hash
        || tombstone.payload.witness_epoch != rec.witness_epoch
    {
        return Err(JournalMaintenanceError::CorruptRecord(
            "prune tombstone metadata disagrees with tombstone_cbor".to_owned(),
        ));
    }
    Ok(Some((rec, tombstone)))
}

pub(crate) fn load_checkpoints_from_table(
    table: &impl ReadableTable<&'static [u8], &'static [u8]>,
    journal_id: &JournalId,
) -> Result<Vec<OpenedJournalCheckpoint>, JournalMaintenanceError> {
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
        let decoded = decode_tuple(key_bytes)
            .map_err(|err| JournalMaintenanceError::CorruptRecord(err.to_string()))?;
        if let Some(TupleValue::Bytes(cid)) = decoded.get(2)
            && let Ok(digest) = <[u8; DIGEST_BYTES]>::try_from(cid.as_slice())
        {
            verify_stored_envelope_digest(&env, digest)?;
        }
        raw_envelopes.push(env);
    }
    Ok(open_checkpoints_batch(raw_envelopes, &dispatch)?)
}

pub(crate) fn load_retention_pins_from_table(
    table: &impl ReadableTable<&'static [u8], &'static [u8]>,
    journal_id: &JournalId,
) -> Result<Vec<JournalRetentionPin>, JournalMaintenanceError> {
    let prefix = TupleEncoder::new()
        .bytes(journal_id.content_id().digest())
        .build();
    let mut pins = Vec::new();
    for row in table
        .range((Bound::Included(prefix.as_slice()), Bound::Unbounded))
        .map_err(storage_err)?
    {
        let (k, v) = row.map_err(storage_err)?;
        let key_bytes = k.value();
        if !key_bytes.starts_with(&prefix) {
            break;
        }
        let decoded = decode_tuple(key_bytes)
            .map_err(|err| JournalMaintenanceError::CorruptRecord(err.to_string()))?;
        let Some(TupleValue::String(pin_id)) = decoded.get(1) else {
            return Err(JournalMaintenanceError::CorruptRecord(
                "malformed retention pin table key".to_owned(),
            ));
        };
        let pin = decode_retention_pin(v.value(), journal_id, pin_id)?;
        pins.push(pin);
    }
    Ok(pins)
}

fn persisted_to_prune_report(
    rec: &PersistedPruneTombstone,
    tombstone: &PrefixPruneTombstone,
) -> Result<PruneReport, JournalMaintenanceError> {
    Ok(PruneReport {
        journal_id: rec.journal_id,
        tombstone_id: tombstone.tombstone_id()?,
        pruned_through_seq: rec.pruned_through_seq,
        retained_from_seq: tombstone.payload.retained_from_seq,
        anchor_checkpoint_id: rec.anchor_checkpoint_id,
        anchor_entry_id: rec.anchor_entry_id,
        anchor_chain_acc_hash: rec.anchor_chain_acc_hash,
        witness_epoch: rec.witness_epoch,
        entries_deleted: rec.entries_deleted,
        index_rows_deleted: rec.index_rows_deleted,
        pruned_blob_refs: rec.pruned_blob_refs.clone(),
    })
}

fn check_local_high_water_against_walked(
    genesis: &OpenedJournalGenesis,
    local_hw: Option<&JournalHighWater>,
    prior_tombstone: Option<&PrefixPruneTombstone>,
    walked: &WalkedStrictChain,
) -> Result<(), JournalMaintenanceError> {
    let Some(hw) = local_hw else {
        return Ok(());
    };
    if hw.seq > walked.head_seq {
        return Err(JournalError::RollbackDetected {
            pinned_seq: hw.seq,
            detail: format!(
                "journal head seq {} is behind local high-water pin {}",
                walked.head_seq, hw.seq
            ),
        }
        .into());
    }
    let (base_seq, base_id, base_acc) = match prior_tombstone {
        Some(t) => (
            t.payload.pruned_through_seq,
            t.payload.anchor_entry_id,
            t.payload.anchor_chain_acc_hash,
        ),
        None => (0u64, genesis.id, genesis_chain_acc(&genesis.id)),
    };
    if hw.seq == base_seq && (hw.entry_id != base_id || hw.chain_acc_hash != base_acc) {
        return Err(JournalError::RollbackDetected {
            pinned_seq: hw.seq,
            detail: "local high-water disagrees with journal base anchor".to_owned(),
        }
        .into());
    }
    if hw.seq > base_seq {
        let Some((e, acc)) = walked
            .entries_with_acc
            .iter()
            .find(|(e, _)| e.entry.seq == hw.seq)
        else {
            return Err(JournalError::RollbackDetected {
                pinned_seq: hw.seq,
                detail: "local high-water entry absent from walked active chain".to_owned(),
            }
            .into());
        };
        if e.id != hw.entry_id || *acc != hw.chain_acc_hash {
            return Err(JournalError::RollbackDetected {
                pinned_seq: hw.seq,
                detail: "local high-water disagrees with walked active chain".to_owned(),
            }
            .into());
        }
    }
    Ok(())
}

/// Apply and persist a verified dual-quorum [`WitnessHandoverCheckpoint`] inside
/// a single ACID `redb` write transaction.
pub(crate) fn apply_witness_handover_impl(
    store: &GraphJournalStore,
    handover: &WitnessHandoverCheckpoint,
) -> Result<HandoverOutcome, JournalMaintenanceError> {
    handover.payload.validate()?;
    let handover_cbor = handover.to_canonical_cbor()?;
    let decoded = WitnessHandoverCheckpoint::decode_canonical(&handover_cbor)?;
    let handover_id = decoded.handover_id()?;
    let journal_id = decoded.payload.journal_id;
    let to_epoch = decoded.payload.to_epoch;
    let to_epoch_i64 = i64::try_from(to_epoch).map_err(|_err| {
        JournalMaintenanceError::Handover(HandoverError::InvalidField {
            field: "to_epoch",
            detail: "to_epoch exceeds i64::MAX".to_owned(),
        })
    })?;

    let txn = store.begin_write()?;
    let outcome = {
        let genesis = {
            let tbl = txn.open_table(GJ_GENESIS).map_err(storage_err)?;
            load_genesis_from_table(&tbl, &journal_id)?
        };
        if genesis.genesis.mode != JournalMode::StrictChain {
            return Err(JournalMaintenanceError::ModeMismatch(
                "witness handover requires StrictChain mode".to_owned(),
            ));
        }

        let key = TupleEncoder::new()
            .bytes(journal_id.content_id().digest())
            .int(to_epoch_i64)
            .build();
        let existing_rows = {
            let tbl = txn.open_table(GJ_HANDOVERS).map_err(storage_err)?;
            if let Some(existing_guard) = tbl.get(key.as_slice()).map_err(storage_err)? {
                let existing =
                    decode_handover_record(existing_guard.value(), &journal_id, to_epoch)?;
                if existing.handover_cbor == handover_cbor {
                    return Ok(HandoverOutcome::AlreadyApplied {
                        handover_id,
                        active_epoch: to_epoch,
                    });
                }
                return Err(JournalMaintenanceError::Conflict(format!(
                    "conflicting handover already stored for epoch {to_epoch}"
                )));
            }
            load_handovers_from_table(&tbl, &journal_id)?
        };

        let mut candidate_chain: Vec<WitnessHandoverCheckpoint> =
            existing_rows.into_iter().map(|(_, cp)| cp).collect();
        candidate_chain.push(decoded.clone());
        let verified_chain = verify_handover_chain(&genesis, &candidate_chain)?;

        let tombstone_opt = {
            let tbl = txn.open_table(GJ_PRUNE_TOMBSTONES).map_err(storage_err)?;
            load_prune_tombstone_from_table(&tbl, &journal_id)?
        };
        let local_hw = {
            let tbl = txn.open_table(GJ_HIGH_WATER).map_err(storage_err)?;
            load_high_water_from_table(&tbl, &journal_id)?
        };
        let checkpoints = {
            let tbl = txn.open_table(GJ_CHECKPOINTS).map_err(storage_err)?;
            load_checkpoints_from_table(&tbl, &journal_id)?
        };
        let resolutions = {
            let tbl = txn
                .open_table(crate::graph_journal_store::GJ_FORK_RESOLUTIONS)
                .map_err(storage_err)?;
            load_resolutions_from_table(&tbl, &journal_id)?
        };
        let fences = {
            let tbl = txn
                .open_table(crate::graph_journal_store::GJ_WRITER_FENCES)
                .map_err(storage_err)?;
            load_fences_from_table(&tbl, &journal_id)?
        };

        // Walk active chain inside the write txn to ensure journal is NOT forked
        // and verify anchor_seq matches the true chain entry & chain_acc_hash.
        let walked = walk_strict_chain_in_txn(
            &txn,
            &genesis,
            tombstone_opt.as_ref().map(|(_, t)| t),
            &resolutions,
            &fences,
        )?;
        if let JournalStatus::Forked { fork_seq, .. } = walked.status {
            return Err(JournalMaintenanceError::JournalForked {
                journal_id,
                fork_seq,
            });
        }

        let anchor_seq = decoded.payload.anchor_seq;
        if let Some((_, tomb)) = tombstone_opt.as_ref()
            && anchor_seq < tomb.payload.pruned_through_seq
        {
            return Err(JournalMaintenanceError::Handover(
                HandoverError::AnchorMismatch {
                    seq: anchor_seq,
                    detail: "handover anchor_seq lies strictly inside already-pruned prefix"
                        .to_owned(),
                },
            ));
        }

        // Verify anchor (entry_id, chain_acc_hash) matches walked chain or tombstone anchor.
        let matched_anchor = if let Some((_, tomb)) = tombstone_opt.as_ref()
            && anchor_seq == tomb.payload.pruned_through_seq
        {
            Some((
                tomb.payload.anchor_entry_id,
                tomb.payload.anchor_chain_acc_hash,
            ))
        } else {
            walked
                .entries_with_acc
                .iter()
                .find(|(e, _)| e.entry.seq == anchor_seq)
                .map(|(e, acc)| (e.id, *acc))
        };
        let Some((expected_entry_id, expected_acc)) = matched_anchor else {
            return Err(JournalMaintenanceError::Handover(
                HandoverError::HandoverBeyondHead {
                    anchor_seq,
                    head_seq: walked.head_seq,
                },
            ));
        };
        if decoded.payload.anchor_entry_id != expected_entry_id
            || decoded.payload.anchor_chain_acc_hash != expected_acc
        {
            return Err(JournalMaintenanceError::Handover(
                HandoverError::AnchorMismatch {
                    seq: anchor_seq,
                    detail:
                        "handover anchor entry_id or chain_acc_hash disagrees with journal chain"
                            .to_owned(),
                },
            ));
        }

        // If handover references an explicit checkpoint envelope ID, verify it matches.
        if let Some(cp_id) = decoded.payload.anchor_checkpoint_id {
            let Some(cp) = checkpoints.iter().find(|c| c.id == cp_id) else {
                return Err(JournalMaintenanceError::Handover(
                    HandoverError::CheckpointAnchorMismatch {
                        detail: "referenced anchor_checkpoint_id is not stored".to_owned(),
                    },
                ));
            };
            if cp.checkpoint.checkpoint_seq != anchor_seq
                || cp.checkpoint.entry_id != expected_entry_id
                || cp.checkpoint.chain_acc_hash != expected_acc
            {
                return Err(JournalMaintenanceError::Handover(
                    HandoverError::CheckpointAnchorMismatch {
                        detail: "referenced anchor checkpoint disagrees with handover anchor"
                            .to_owned(),
                    },
                ));
            }
            verify_checkpoint_at_epoch(cp, &genesis, &verified_chain, decoded.payload.from_epoch)
                .or_else(|_err| {
                    verify_checkpoint_at_epoch(cp, &genesis, &verified_chain, to_epoch)
                })?;
        }

        check_local_high_water_against_walked(
            &genesis,
            local_hw.as_ref(),
            tombstone_opt.as_ref().map(|(_, t)| t),
            &walked,
        )?;

        let persisted = PersistedHandoverRecord {
            journal_id,
            from_epoch: decoded.payload.from_epoch,
            to_epoch,
            anchor_seq,
            anchor_entry_id: expected_entry_id,
            anchor_chain_acc_hash: expected_acc,
            handover_cbor,
        };
        let encoded = encode_handover_record(&persisted)?;
        let mut tbl = txn.open_table(GJ_HANDOVERS).map_err(storage_err)?;
        tbl.insert(key.as_slice(), encoded.as_slice())
            .map_err(storage_err)?;
        HandoverOutcome::Applied {
            handover_id,
            active_epoch: verified_chain.active_epoch,
        }
    };
    txn.commit().map_err(storage_err)?;
    Ok(outcome)
}

pub(crate) fn list_handovers_impl(
    store: &GraphJournalStore,
    journal_id: &JournalId,
) -> Result<Vec<WitnessHandoverCheckpoint>, JournalMaintenanceError> {
    let read = store.begin_read()?;
    let tbl = read.open_table(GJ_HANDOVERS).map_err(storage_err)?;
    let rows = load_handovers_from_table(&tbl, journal_id)?;
    Ok(rows.into_iter().map(|(_, cp)| cp).collect())
}

pub(crate) fn active_checkpoint_policy_impl(
    store: &GraphJournalStore,
    journal_id: &JournalId,
) -> Result<(u64, JournalCheckpointPolicy), JournalMaintenanceError> {
    let read = store.begin_read()?;
    let genesis_tbl = read.open_table(GJ_GENESIS).map_err(storage_err)?;
    let genesis = load_genesis_from_table(&genesis_tbl, journal_id)?;
    let handover_tbl = read.open_table(GJ_HANDOVERS).map_err(storage_err)?;
    let handovers: Vec<WitnessHandoverCheckpoint> =
        load_handovers_from_table(&handover_tbl, journal_id)?
            .into_iter()
            .map(|(_, h)| h)
            .collect();
    let chain = verify_handover_chain(&genesis, &handovers)?;
    Ok((chain.active_epoch, chain.active_policy))
}

pub(crate) fn pin_retention_impl(
    store: &GraphJournalStore,
    pin: JournalRetentionPin,
) -> Result<JournalRetentionPin, JournalMaintenanceError> {
    pin.validate()?;
    let txn = store.begin_write()?;
    let effective = {
        let genesis_tbl = txn.open_table(GJ_GENESIS).map_err(storage_err)?;
        let _genesis = load_genesis_from_table(&genesis_tbl, &pin.journal_id)?;

        let key = TupleEncoder::new()
            .bytes(pin.journal_id.content_id().digest())
            .string(&pin.pin_id)
            .build();
        let mut tbl = txn.open_table(GJ_RETENTION_PINS).map_err(storage_err)?;
        let merged = if let Some(existing_guard) = tbl.get(key.as_slice()).map_err(storage_err)? {
            let existing =
                decode_retention_pin(existing_guard.value(), &pin.journal_id, &pin.pin_id)?;
            let expires_at_mono_ms = match (existing.expires_at_mono_ms, pin.expires_at_mono_ms) {
                (None, _) | (_, None) => None,
                (Some(a), Some(b)) => Some(a.max(b)),
            };
            let created_mono_ms = existing.created_mono_ms.max(pin.created_mono_ms);
            let adjusted_expires = expires_at_mono_ms.map(|e| e.max(created_mono_ms));
            JournalRetentionPin {
                journal_id: pin.journal_id,
                pin_id: pin.pin_id.clone(),
                retain_from_seq: existing.retain_from_seq.min(pin.retain_from_seq),
                reason: pin.reason,
                created_mono_ms,
                expires_at_mono_ms: adjusted_expires,
            }
        } else {
            pin
        };
        let encoded = encode_retention_pin(&merged)?;
        tbl.insert(key.as_slice(), encoded.as_slice())
            .map_err(storage_err)?;
        merged
    };
    txn.commit().map_err(storage_err)?;
    Ok(effective)
}

pub(crate) fn unpin_retention_impl(
    store: &GraphJournalStore,
    journal_id: &JournalId,
    pin_id: &str,
) -> Result<bool, JournalMaintenanceError> {
    let key = TupleEncoder::new()
        .bytes(journal_id.content_id().digest())
        .string(pin_id)
        .build();
    let txn = store.begin_write()?;
    let removed = {
        let mut tbl = txn.open_table(GJ_RETENTION_PINS).map_err(storage_err)?;
        tbl.remove(key.as_slice()).map_err(storage_err)?.is_some()
    };
    txn.commit().map_err(storage_err)?;
    Ok(removed)
}

pub(crate) fn list_retention_pins_impl(
    store: &GraphJournalStore,
    journal_id: &JournalId,
) -> Result<Vec<JournalRetentionPin>, JournalMaintenanceError> {
    let read = store.begin_read()?;
    let tbl = read.open_table(GJ_RETENTION_PINS).map_err(storage_err)?;
    load_retention_pins_from_table(&tbl, journal_id)
}

/// Atomically persist a verified [`PrefixPruneTombstone`] and physically delete
/// pruned entries (`seq <= pruned_through_seq`) from BOTH `gj_entries_v1` and
/// `gj_by_writer_prev_v1`.
pub(crate) fn prune_prefix_before_checkpoint_impl(
    store: &GraphJournalStore,
    tombstone: &PrefixPruneTombstone,
    now_mono_ms: u64,
) -> Result<PruneOutcome, JournalMaintenanceError> {
    tombstone.payload.validate()?;
    let tomb_cbor = tombstone.to_canonical_cbor()?;
    let decoded = PrefixPruneTombstone::decode_canonical(&tomb_cbor)?;
    let tombstone_id = decoded.tombstone_id()?;
    let journal_id = decoded.payload.journal_id;
    let target_seq = decoded.payload.pruned_through_seq;

    let txn = store.begin_write()?;
    let outcome = {
        let genesis = {
            let tbl = txn.open_table(GJ_GENESIS).map_err(storage_err)?;
            load_genesis_from_table(&tbl, &journal_id)?
        };
        if genesis.genesis.mode != JournalMode::StrictChain {
            return Err(JournalMaintenanceError::ModeMismatch(
                "prefix pruning requires StrictChain mode".to_owned(),
            ));
        }

        // 1. Idempotency / regression / conflict check against existing tombstone.
        let existing_tomb = {
            let tbl = txn.open_table(GJ_PRUNE_TOMBSTONES).map_err(storage_err)?;
            load_prune_tombstone_from_table(&tbl, &journal_id)?
        };
        if let Some((ref existing_rec, ref existing_parsed)) = existing_tomb {
            if target_seq == existing_rec.pruned_through_seq {
                if existing_rec.tombstone_cbor == tomb_cbor {
                    return Ok(PruneOutcome::AlreadyPruned(persisted_to_prune_report(
                        existing_rec,
                        existing_parsed,
                    )?));
                }
                return Err(JournalMaintenanceError::Conflict(format!(
                    "conflicting prune tombstone at seq {target_seq}"
                )));
            }
            if target_seq < existing_rec.pruned_through_seq {
                return Err(JournalMaintenanceError::PruneRegression {
                    existing_seq: existing_rec.pruned_through_seq,
                    requested_seq: target_seq,
                });
            }
            if let Some(prev_id) = decoded.payload.prev_tombstone_id
                && prev_id != existing_parsed.tombstone_id()?
            {
                return Err(JournalMaintenanceError::Conflict(
                    "prev_tombstone_id does not match currently stored prune tombstone".to_owned(),
                ));
            }
        }

        // 2. Active retention pin check (with monotonic clock-regression fail-closed).
        let pins = {
            let tbl = txn.open_table(GJ_RETENTION_PINS).map_err(storage_err)?;
            load_retention_pins_from_table(&tbl, &journal_id)?
        };
        for pin in &pins {
            if pin.is_active_at(now_mono_ms) && pin.retain_from_seq <= target_seq {
                return Err(JournalMaintenanceError::PrefixPinned {
                    pin_id: pin.pin_id.clone(),
                    reason: pin.reason,
                    retain_from_seq: pin.retain_from_seq,
                    requested_prune_seq: target_seq,
                });
            }
        }

        // 3. Verify handover chain & tombstone witness authority/quorum signatures.
        let handovers: Vec<WitnessHandoverCheckpoint> = {
            let tbl = txn.open_table(GJ_HANDOVERS).map_err(storage_err)?;
            load_handovers_from_table(&tbl, &journal_id)?
                .into_iter()
                .map(|(_, h)| h)
                .collect()
        };
        let chain = verify_handover_chain(&genesis, &handovers)?;
        let tomb_policy =
            chain.check_epoch_authority_at_seq(decoded.payload.witness_epoch, target_seq)?;
        decoded.verify_against_policy(decoded.payload.witness_epoch, tomb_policy)?;

        // 4. Verify anchor checkpoint (or handover anchor) backs `target_seq`.
        let checkpoints = {
            let tbl = txn.open_table(GJ_CHECKPOINTS).map_err(storage_err)?;
            load_checkpoints_from_table(&tbl, &journal_id)?
        };
        let matched_cp: Option<&OpenedJournalCheckpoint> = if let Some(cp_id) =
            decoded.payload.anchor_checkpoint_id
        {
            let Some(cp) = checkpoints.iter().find(|c| c.id == cp_id) else {
                return Err(JournalMaintenanceError::UncheckpointedPrefix(format!(
                    "anchor checkpoint {cp_id:?} not found at seq {target_seq}"
                )));
            };
            verify_checkpoint_at_epoch(cp, &genesis, &chain, decoded.payload.witness_epoch)?;
            if cp.checkpoint.checkpoint_seq != target_seq
                || cp.checkpoint.entry_id != decoded.payload.anchor_entry_id
                || cp.checkpoint.chain_acc_hash != decoded.payload.anchor_chain_acc_hash
                || cp.checkpoint.attestation_digest() != decoded.payload.anchor_checkpoint_digest
            {
                return Err(JournalMaintenanceError::Handover(
                    HandoverError::CheckpointAnchorMismatch {
                        detail: "anchor checkpoint disagrees with prune tombstone".to_owned(),
                    },
                ));
            }
            Some(cp)
        } else {
            let matching_cp = checkpoints.iter().find(|cp| {
                cp.checkpoint.checkpoint_seq == target_seq
                    && cp.checkpoint.entry_id == decoded.payload.anchor_entry_id
                    && cp.checkpoint.chain_acc_hash == decoded.payload.anchor_chain_acc_hash
                    && verify_checkpoint_at_epoch(
                        cp,
                        &genesis,
                        &chain,
                        decoded.payload.witness_epoch,
                    )
                    .is_ok()
            });
            let matching_handover = chain.anchors.iter().any(|a| {
                a.anchor_seq == target_seq
                    && a.anchor_entry_id == decoded.payload.anchor_entry_id
                    && a.anchor_chain_acc_hash == decoded.payload.anchor_chain_acc_hash
            });
            if matching_cp.is_none() && !matching_handover {
                return Err(JournalMaintenanceError::UncheckpointedPrefix(format!(
                    "no verified checkpoint or handover anchors seq {target_seq}"
                )));
            }
            let expected_synthetic = compute_anchor_digest(
                &journal_id,
                target_seq,
                &decoded.payload.anchor_entry_id,
                &decoded.payload.anchor_chain_acc_hash,
            )?;
            if let Some(cp) = matching_cp {
                if decoded.payload.anchor_checkpoint_digest != cp.checkpoint.attestation_digest()
                    && decoded.payload.anchor_checkpoint_digest != expected_synthetic
                {
                    return Err(JournalMaintenanceError::Handover(
                        HandoverError::CheckpointAnchorMismatch {
                            detail: "anchor_checkpoint_digest disagrees with checkpoint/anchor"
                                .to_owned(),
                        },
                    ));
                }
                Some(cp)
            } else {
                if decoded.payload.anchor_checkpoint_digest != expected_synthetic {
                    return Err(JournalMaintenanceError::Handover(
                        HandoverError::CheckpointAnchorMismatch {
                            detail: "anchor_checkpoint_digest disagrees with handover anchor"
                                .to_owned(),
                        },
                    ));
                }
                None
            }
        };

        // 5. Walk active chain in-txn to verify unforked status, anchor match, and local_hw!
        let local_hw = {
            let tbl = txn.open_table(GJ_HIGH_WATER).map_err(storage_err)?;
            load_high_water_from_table(&tbl, &journal_id)?
        };
        let resolutions = {
            let tbl = txn
                .open_table(crate::graph_journal_store::GJ_FORK_RESOLUTIONS)
                .map_err(storage_err)?;
            load_resolutions_from_table(&tbl, &journal_id)?
        };
        let fences = {
            let tbl = txn
                .open_table(crate::graph_journal_store::GJ_WRITER_FENCES)
                .map_err(storage_err)?;
            load_fences_from_table(&tbl, &journal_id)?
        };
        let walked = walk_strict_chain_in_txn(
            &txn,
            &genesis,
            existing_tomb.as_ref().map(|(_, t)| t),
            &resolutions,
            &fences,
        )?;
        if let JournalStatus::Forked { fork_seq, .. } = walked.status {
            return Err(JournalMaintenanceError::JournalForked {
                journal_id,
                fork_seq,
            });
        }
        if target_seq > walked.head_seq {
            return Err(JournalMaintenanceError::UncheckpointedPrefix(format!(
                "pruned_through_seq {target_seq} exceeds current head_seq {}",
                walked.head_seq
            )));
        }

        let Some((anchor_entry, anchor_acc)) = walked
            .entries_with_acc
            .iter()
            .find(|(e, _)| e.entry.seq == target_seq)
        else {
            return Err(JournalMaintenanceError::UncheckpointedPrefix(format!(
                "seq {target_seq} not found on verified active chain"
            )));
        };
        if anchor_entry.id != decoded.payload.anchor_entry_id
            || *anchor_acc != decoded.payload.anchor_chain_acc_hash
        {
            return Err(JournalMaintenanceError::Handover(
                HandoverError::AnchorMismatch {
                    seq: target_seq,
                    detail: "tombstone anchor disagrees with walked active chain".to_owned(),
                },
            ));
        }

        // Verify local_hw against the full walked chain (base anchor through head)
        // so pruning can never erase or bypass evidence of a rollback attack, even
        // across multi-epoch suffixes.
        check_local_high_water_against_walked(
            &genesis,
            local_hw.as_ref(),
            existing_tomb.as_ref().map(|(_, t)| t),
            &walked,
        )?;

        // Verify retained suffix continuity via `id-core` when suffix belongs to a single writer epoch.
        let retained_suffix: Vec<OpenedJournalEntry> = walked
            .entries_with_acc
            .iter()
            .filter(|(e, _)| e.entry.seq > target_seq)
            .map(|(e, _)| e.clone())
            .collect();
        let suffix_epochs: BTreeSet<u64> = retained_suffix
            .iter()
            .map(|e| e.entry.writer_set_epoch)
            .collect();
        if suffix_epochs.len() <= 1 {
            let suffix_ws = walked.writer_set_for_seq(target_seq.saturating_add(1));
            let _ = verify_pruned_journal_continuity(
                &genesis,
                &handovers,
                &decoded,
                &retained_suffix,
                matched_cp,
                local_hw.as_ref(),
                CheckpointTrustPolicy::TrustedQuorum,
                Some(suffix_ws),
            )?;
        }

        // 6. Physically delete pruned entries from BOTH GJ_ENTRIES and GJ_BY_WRITER_PREV.
        let mut blob_ref_map: BTreeMap<[u8; DIGEST_BYTES], EnvelopeId> = BTreeMap::new();
        let mut entry_digests_to_delete: BTreeSet<[u8; DIGEST_BYTES]> = BTreeSet::new();
        for (entry, _) in &walked.entries_with_acc {
            if entry.entry.seq <= target_seq {
                entry_digests_to_delete.insert(*entry.id.content_id().digest());
                if let JournalPayload::BlobRef(blob_id) = entry.entry.payload {
                    blob_ref_map.insert(*blob_id.content_id().digest(), blob_id);
                }
            }
        }

        let (entries_deleted, index_rows_deleted) =
            delete_pruned_rows_in_txn(&txn, &journal_id, target_seq, &mut entry_digests_to_delete)?;
        let pruned_blob_refs: Vec<EnvelopeId> = blob_ref_map.into_values().collect();

        // 7. Persist tombstone atomically in the same write transaction.
        let persisted = PersistedPruneTombstone {
            journal_id,
            pruned_through_seq: target_seq,
            anchor_checkpoint_id: decoded.payload.anchor_checkpoint_id,
            anchor_entry_id: decoded.payload.anchor_entry_id,
            anchor_chain_acc_hash: decoded.payload.anchor_chain_acc_hash,
            witness_epoch: decoded.payload.witness_epoch,
            tombstone_cbor: tomb_cbor,
            entries_deleted,
            index_rows_deleted,
            pruned_blob_refs: pruned_blob_refs.clone(),
        };
        let encoded = encode_prune_tombstone(&persisted)?;
        let mut tomb_tbl = txn.open_table(GJ_PRUNE_TOMBSTONES).map_err(storage_err)?;
        tomb_tbl
            .insert(
                journal_id.content_id().digest().as_slice(),
                encoded.as_slice(),
            )
            .map_err(storage_err)?;

        PruneOutcome::Pruned(PruneReport {
            journal_id,
            tombstone_id,
            pruned_through_seq: target_seq,
            retained_from_seq: decoded.payload.retained_from_seq,
            anchor_checkpoint_id: decoded.payload.anchor_checkpoint_id,
            anchor_entry_id: decoded.payload.anchor_entry_id,
            anchor_chain_acc_hash: decoded.payload.anchor_chain_acc_hash,
            witness_epoch: decoded.payload.witness_epoch,
            entries_deleted,
            index_rows_deleted,
            pruned_blob_refs,
        })
    };
    txn.commit().map_err(storage_err)?;
    Ok(outcome)
}

fn delete_pruned_rows_in_txn(
    txn: &WriteTransaction,
    journal_id: &JournalId,
    pruned_through_seq: u64,
    entry_digests: &mut BTreeSet<[u8; DIGEST_BYTES]>,
) -> Result<(u64, u64), JournalMaintenanceError> {
    let prefix = TupleEncoder::new()
        .bytes(journal_id.content_id().digest())
        .build();
    let mut index_keys_to_delete: Vec<Vec<u8>> = Vec::new();
    {
        let idx_tbl = txn.open_table(GJ_BY_WRITER_PREV).map_err(storage_err)?;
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
            if let (Some(TupleValue::Int(seq_i64)), Some(TupleValue::Bytes(eid))) =
                (decoded.get(3), decoded.get(4))
                && let Ok(seq) = u64::try_from(*seq_i64)
                && seq <= pruned_through_seq
            {
                index_keys_to_delete.push(key_bytes.to_vec());
                if let Ok(digest) = <[u8; DIGEST_BYTES]>::try_from(eid.as_slice()) {
                    entry_digests.insert(digest);
                }
            }
        }
    }

    let mut index_rows_deleted = 0u64;
    {
        let mut idx_tbl = txn.open_table(GJ_BY_WRITER_PREV).map_err(storage_err)?;
        for key in &index_keys_to_delete {
            if idx_tbl
                .remove(key.as_slice())
                .map_err(storage_err)?
                .is_some()
            {
                index_rows_deleted = index_rows_deleted.saturating_add(1);
            }
        }
    }

    let mut entries_deleted = 0u64;
    {
        let mut entries_tbl = txn.open_table(GJ_ENTRIES).map_err(storage_err)?;
        for digest in entry_digests.iter() {
            if entries_tbl
                .remove(digest.as_slice())
                .map_err(storage_err)?
                .is_some()
            {
                entries_deleted = entries_deleted.saturating_add(1);
            }
        }
    }

    Ok((entries_deleted, index_rows_deleted))
}

pub(crate) fn get_prune_tombstone_impl(
    store: &GraphJournalStore,
    journal_id: &JournalId,
) -> Result<Option<(PrefixPruneTombstone, PruneReport)>, JournalMaintenanceError> {
    let read = store.begin_read()?;
    let tbl = read.open_table(GJ_PRUNE_TOMBSTONES).map_err(storage_err)?;
    let Some((rec, tombstone)) = load_prune_tombstone_from_table(&tbl, journal_id)? else {
        return Ok(None);
    };
    let report = persisted_to_prune_report(&rec, &tombstone)?;
    Ok(Some((tombstone, report)))
}

/// Protect any anchor `state_snapshot` [`BlobObjectId`] backing a pruned
/// journal inside a [`PartitionGcBarrier`] (`IDEA-0519` + `IDEA-0655`).
pub(crate) fn sync_blob_barrier_for_prune_impl(
    store: &GraphJournalStore,
    journal_id: &JournalId,
    barrier: &mut PartitionGcBarrier,
) -> Result<Option<BlobObjectId>, JournalMaintenanceError> {
    let read = store.begin_read()?;
    let tomb_tbl = read.open_table(GJ_PRUNE_TOMBSTONES).map_err(storage_err)?;
    let Some((rec, _tombstone)) = load_prune_tombstone_from_table(&tomb_tbl, journal_id)? else {
        return Ok(None);
    };
    let Some(cp_id) = rec.anchor_checkpoint_id else {
        return Ok(None);
    };
    let cp_tbl = read.open_table(GJ_CHECKPOINTS).map_err(storage_err)?;
    let checkpoints = load_checkpoints_from_table(&cp_tbl, journal_id)?;
    let Some(cp) = checkpoints.into_iter().find(|c| c.id == cp_id) else {
        return Err(JournalMaintenanceError::CorruptRecord(
            "prune tombstone references missing anchor checkpoint".to_owned(),
        ));
    };
    let Some(snapshot_env_id) = cp.checkpoint.state_snapshot else {
        return Ok(None);
    };
    let snapshot_blob_id = BlobObjectId::from_envelope_id(snapshot_env_id)?;
    let label = format!(
        "journal-prune-snapshot:{}:{}",
        hex_encode(journal_id.content_id().digest()),
        rec.pruned_through_seq
    );
    barrier.add_live_reference(snapshot_blob_id, label.clone())?;
    barrier.add_explicit_pin(snapshot_blob_id, label)?;
    Ok(Some(snapshot_blob_id))
}

pub(crate) fn map_maint_to_store_err(err: JournalMaintenanceError) -> GraphJournalStoreError {
    match err {
        JournalMaintenanceError::Store(e) => e,
        JournalMaintenanceError::Journal(e) => GraphJournalStoreError::Journal(e),
        JournalMaintenanceError::Envelope(e) => GraphJournalStoreError::Envelope(e),
        JournalMaintenanceError::GenesisNotFound(id) => GraphJournalStoreError::GenesisNotFound(id),
        other => GraphJournalStoreError::CorruptMaintenanceState(other.to_string()),
    }
}
