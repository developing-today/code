//! Verification engines for witness-set handover chains, epoch-bounded
//! checkpoint attestations, and pruned-journal continuity (`IDEA-0655`).

use std::collections::{BTreeMap, BTreeSet};

use crate::hash_profile::ProfileDispatch;
use crate::id_shape::{DIGEST_BYTES, HashProfile};
use crate::signed_envelope::EnvelopeId;

use super::super::journal::{
    CheckpointTrustPolicy, JOURNAL_CHECKPOINT_DOMAIN, JOURNAL_ENTRY_DOMAIN, JOURNAL_GENESIS_DOMAIN,
    JournalCheckpoint, JournalCheckpointPolicy, JournalEntry, JournalError, JournalForkProof,
    JournalGenesis, JournalHighWater, JournalId, JournalMode, OpenedJournalCheckpoint,
    OpenedJournalEntry, OpenedJournalGenesis, WriterSetSpec, advance_chain_acc, witness_preimage,
};
use super::super::journal_batch::{BatchVerifyFailureKind, Ed25519BatchItem, verify_ed25519_batch};
use super::{
    HandoverError, HandoverId, MAX_HANDOVER_CHAIN_LEN, PrefixPruneTombstone, PruneTombstoneId,
    WitnessHandoverCheckpoint, validate_checkpoint_policy, verify_handover_public_key,
};

/// Verified summary of one witness handover anchor inside a [`VerifiedHandoverChain`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandoverAnchorSummary {
    /// Outgoing witness epoch.
    pub from_epoch: u64,
    /// Incoming witness epoch (`from_epoch + 1`).
    pub to_epoch: u64,
    /// Deterministic handover identifier.
    pub handover_id: HandoverId,
    /// Sequence number anchoring this rotation.
    pub anchor_seq: u64,
    /// Entry envelope ID at `anchor_seq`.
    pub anchor_entry_id: EnvelopeId,
    /// Running chain accumulator hash at `anchor_seq`.
    pub anchor_chain_acc_hash: [u8; DIGEST_BYTES],
    /// Optional `JournalCheckpoint` envelope ID at `anchor_seq`.
    pub anchor_checkpoint_id: Option<EnvelopeId>,
}

/// Verified witness-set handover chain anchored at a [`OpenedJournalGenesis`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedHandoverChain {
    /// Journal genesis identifier.
    pub journal_id: JournalId,
    /// Current active witness epoch (`0` when no handovers have occurred).
    pub active_epoch: u64,
    /// Active witness policy at `active_epoch`.
    pub active_policy: JournalCheckpointPolicy,
    /// Most recent handover ID (`None` at epoch `0`).
    pub last_handover_id: Option<HandoverId>,
    /// Highest handover anchor sequence (`0` when no handovers have occurred).
    pub last_anchor_seq: u64,
    /// Policy active at each epoch `0..=active_epoch`.
    pub epoch_policies: BTreeMap<u64, JournalCheckpointPolicy>,
    /// Upper sequence bound (`anchor_seq`) at which each retired epoch `e < active_epoch`
    /// handed over authority to `e + 1`.
    pub handover_out_seqs: BTreeMap<u64, u64>,
    /// Ordered handover anchor summaries (`0->1, 1->2, ...`).
    pub anchors: Vec<HandoverAnchorSummary>,
}

impl VerifiedHandoverChain {
    /// Look up the verified witness policy for `epoch`, if present.
    #[must_use]
    pub fn policy_for_epoch(&self, epoch: u64) -> Option<&JournalCheckpointPolicy> {
        self.epoch_policies.get(&epoch)
    }

    /// Look up the upper sequence bound (`handover_out_seq`) for a retired epoch.
    #[must_use]
    pub fn handover_out_seq(&self, epoch: u64) -> Option<u64> {
        self.handover_out_seqs.get(&epoch).copied()
    }

    /// Verify that `epoch` exists and is authoritative at sequence number `seq`.
    ///
    /// Retired epochs (`epoch < active_epoch`) fail closed with
    /// [`HandoverError::StaleWitnessEpoch`] for any `seq > handover_out_seq(epoch)`.
    pub fn check_epoch_authority_at_seq(
        &self,
        epoch: u64,
        seq: u64,
    ) -> Result<&JournalCheckpointPolicy, HandoverError> {
        let Some(policy) = self.epoch_policies.get(&epoch) else {
            return Err(HandoverError::UnknownWitnessEpoch {
                epoch,
                active_epoch: self.active_epoch,
            });
        };
        if epoch < self.active_epoch
            && let Some(out_seq) = self.handover_out_seqs.get(&epoch).copied()
            && seq > out_seq
        {
            return Err(HandoverError::StaleWitnessEpoch {
                epoch,
                attested_seq: seq,
                handover_out_seq: out_seq,
            });
        }
        Ok(policy)
    }
}

/// Verified state returned by [`verify_pruned_journal_continuity`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedPrunedJournal {
    /// Journal genesis identifier.
    pub journal_id: JournalId,
    /// Active witness epoch after verifying the handover chain.
    pub active_witness_epoch: u64,
    /// Active witness checkpoint policy at `active_witness_epoch`.
    pub active_witness_policy: JournalCheckpointPolicy,
    /// Last pruned sequence number (`1..=pruned_through_seq`).
    pub pruned_through_seq: u64,
    /// First retained sequence number (`pruned_through_seq + 1`).
    pub retained_from_seq: u64,
    /// Highest verified sequence number (equals `pruned_through_seq` if suffix is empty).
    pub head_seq: u64,
    /// Entry envelope ID at `head_seq`.
    pub head_entry_id: EnvelopeId,
    /// Running `CHAIN_ACC_DOMAIN` accumulator hash at `head_seq`.
    pub head_chain_acc_hash: [u8; DIGEST_BYTES],
    /// Deterministic identifier of the verified prune tombstone.
    pub tombstone_id: PruneTombstoneId,
    /// Count of verified retained suffix entries folded beyond the tombstone.
    pub verified_suffix_len: usize,
}

/// Re-verify an [`OpenedJournalGenesis`] envelope so struct-mutated instances
/// cannot bypass cryptographic authenticity.
pub(crate) fn verify_opened_genesis(genesis: &OpenedJournalGenesis) -> Result<(), HandoverError> {
    let dispatch = ProfileDispatch::default();
    if genesis.envelope.body.domain != JOURNAL_GENESIS_DOMAIN {
        return Err(HandoverError::Journal(JournalError::WrongDomain(
            genesis.envelope.body.domain.clone(),
        )));
    }
    verify_handover_public_key(&genesis.envelope.body.key, "genesis.body.key")?;
    genesis.envelope.verify(&dispatch)?;
    let recomputed_id = genesis.envelope.id(HashProfile::RawBlake3_256)?;
    if recomputed_id != genesis.id {
        return Err(HandoverError::InvalidField {
            field: "genesis.id",
            detail: "genesis envelope ID does not match verified envelope".to_owned(),
        });
    }
    let decoded = JournalGenesis::from_payload(&genesis.envelope.payload)?;
    if decoded != genesis.genesis {
        return Err(HandoverError::InvalidField {
            field: "genesis.payload",
            detail: "genesis payload struct disagrees with verified envelope payload".to_owned(),
        });
    }
    genesis.genesis.validate()?;
    Ok(())
}

/// Re-verify an [`OpenedJournalCheckpoint`] envelope (structural + signature).
fn verify_opened_checkpoint_envelope(
    checkpoint: &OpenedJournalCheckpoint,
) -> Result<(), HandoverError> {
    let dispatch = ProfileDispatch::default();
    if checkpoint.envelope.body.domain != JOURNAL_CHECKPOINT_DOMAIN {
        return Err(HandoverError::Journal(JournalError::WrongDomain(
            checkpoint.envelope.body.domain.clone(),
        )));
    }
    verify_handover_public_key(&checkpoint.envelope.body.key, "checkpoint.body.key")?;
    checkpoint.envelope.verify(&dispatch)?;
    let recomputed_id = checkpoint.envelope.id(HashProfile::RawBlake3_256)?;
    if recomputed_id != checkpoint.id {
        return Err(HandoverError::InvalidField {
            field: "checkpoint.id",
            detail: "checkpoint envelope ID does not match verified envelope".to_owned(),
        });
    }
    let decoded = JournalCheckpoint::from_payload(&checkpoint.envelope.payload)?;
    if decoded != checkpoint.checkpoint {
        return Err(HandoverError::InvalidField {
            field: "checkpoint.payload",
            detail: "checkpoint payload struct disagrees with verified envelope payload".to_owned(),
        });
    }
    if checkpoint.envelope.body.subject != Some(*checkpoint.checkpoint.journal_id.content_id()) {
        return Err(HandoverError::InvalidField {
            field: "checkpoint.body.subject",
            detail: "checkpoint envelope subject must match journal_id".to_owned(),
        });
    }
    checkpoint.checkpoint.validate()?;
    Ok(())
}

/// Batch-verify a slice of [`OpenedJournalEntry`] envelopes so struct-mutated
/// or forged suffix entries cannot bypass Ed25519 verification.
fn verify_opened_entries_batch(entries: &[OpenedJournalEntry]) -> Result<(), HandoverError> {
    if entries.is_empty() {
        return Ok(());
    }
    let dispatch = ProfileDispatch::default();
    let mut preimages: Vec<Vec<u8>> = Vec::with_capacity(entries.len());

    for opened in entries {
        if opened.envelope.body.domain != JOURNAL_ENTRY_DOMAIN {
            return Err(HandoverError::Journal(JournalError::WrongDomain(
                opened.envelope.body.domain.clone(),
            )));
        }
        verify_handover_public_key(&opened.envelope.body.key, "entry.body.key")?;
        opened.envelope.verify_metadata_and_payload(&dispatch)?;
        let recomputed_id = opened.envelope.id(HashProfile::RawBlake3_256)?;
        if recomputed_id != opened.id {
            return Err(HandoverError::InvalidField {
                field: "entry.id",
                detail: "entry envelope ID does not match verified envelope".to_owned(),
            });
        }
        let decoded = JournalEntry::from_payload(&opened.envelope.payload)?;
        if decoded != opened.entry {
            return Err(HandoverError::InvalidField {
                field: "entry.payload",
                detail: "entry payload struct disagrees with verified envelope payload".to_owned(),
            });
        }
        if opened.envelope.body.subject != Some(*opened.entry.journal_id.content_id()) {
            return Err(HandoverError::InvalidField {
                field: "entry.body.subject",
                detail: "entry envelope subject must match journal_id".to_owned(),
            });
        }
        preimages.push(opened.envelope.signature_preimage_bytes()?);
    }

    let batch_items: Vec<Ed25519BatchItem<'_>> = entries
        .iter()
        .zip(preimages.iter())
        .map(|(opened, msg)| Ed25519BatchItem {
            message: msg.as_slice(),
            signature: &opened.envelope.signature,
            public_key: &opened.envelope.body.key,
        })
        .collect();
    verify_ed25519_batch(&batch_items).map_err(|failure| match failure.kind {
        BatchVerifyFailureKind::WeakKey => HandoverError::WeakKey {
            field: "entry.body.key",
        },
        BatchVerifyFailureKind::BadKey => HandoverError::InvalidPublicKey {
            field: "entry.body.key",
        },
        BatchVerifyFailureKind::BadSignature => HandoverError::InvalidSignature {
            field: "entry.signature",
            index: failure.index,
        },
    })?;
    Ok(())
}

/// Verify an ordered chain of witness-set handover checkpoints (`0->1, 1->2, ...`)
/// anchored at `genesis`.
///
/// Performs slice-wide witness-set equivocation and duplicate detection before
/// stepping through epoch monotonicity, `prev_handover_id` chaining, `anchor_seq`
/// monotonicity, `prev_policy_digest` matching, and dual-quorum Ed25519 checks.
pub fn verify_handover_chain(
    genesis: &OpenedJournalGenesis,
    handovers: &[WitnessHandoverCheckpoint],
) -> Result<VerifiedHandoverChain, HandoverError> {
    if handovers.len() > MAX_HANDOVER_CHAIN_LEN {
        return Err(HandoverError::ChainTooLong {
            len: handovers.len(),
            max: MAX_HANDOVER_CHAIN_LEN,
        });
    }
    verify_opened_genesis(genesis)?;

    // Pre-scan the entire slice for cross-journal splicing, duplicates, and
    // witness-set equivocation (two distinct handovers for the same from_epoch).
    let mut seen_by_from_epoch: BTreeMap<u64, HandoverId> = BTreeMap::new();
    let mut handover_ids: Vec<HandoverId> = Vec::with_capacity(handovers.len());
    for handover in handovers {
        handover.payload.validate()?;
        if handover.payload.journal_id != genesis.id {
            return Err(HandoverError::JournalMismatch {
                expected: genesis.id,
                found: handover.payload.journal_id,
            });
        }
        let hid = handover.handover_id()?;
        if let Some(&existing_id) = seen_by_from_epoch.get(&handover.payload.from_epoch) {
            if existing_id == hid {
                return Err(HandoverError::DuplicateHandover {
                    epoch: handover.payload.from_epoch,
                    handover_id: hid,
                });
            }
            let (handover_a, handover_b) = if existing_id < hid {
                (existing_id, hid)
            } else {
                (hid, existing_id)
            };
            return Err(HandoverError::WitnessSetEquivocation {
                epoch: handover.payload.from_epoch,
                handover_a,
                handover_b,
            });
        }
        seen_by_from_epoch.insert(handover.payload.from_epoch, hid);
        handover_ids.push(hid);
    }

    let mut current_epoch = 0u64;
    let mut current_policy = genesis.genesis.checkpoint_policy.clone();
    let mut prev_handover_id: Option<HandoverId> = None;
    let mut prev_anchor_seq = 0u64;
    let mut prev_anchor_entry: Option<EnvelopeId> = None;
    let mut prev_anchor_acc: Option<[u8; DIGEST_BYTES]> = None;

    let mut epoch_policies = BTreeMap::new();
    epoch_policies.insert(0u64, current_policy.clone());
    let mut handover_out_seqs = BTreeMap::new();
    let mut anchors = Vec::with_capacity(handovers.len());

    for (handover, hid) in handovers.iter().zip(handover_ids) {
        if handover.payload.from_epoch < current_epoch {
            return Err(HandoverError::NonMonotonicEpoch {
                expected: current_epoch,
                found: handover.payload.from_epoch,
            });
        }
        if handover.payload.from_epoch > current_epoch {
            return Err(HandoverError::EpochGap {
                expected: current_epoch,
                found: handover.payload.from_epoch,
            });
        }
        if handover.payload.prev_handover_id != prev_handover_id {
            return Err(HandoverError::BrokenHandoverChain {
                epoch: current_epoch,
                detail: "prev_handover_id does not match preceding handover".to_owned(),
            });
        }
        if handover.payload.anchor_seq < prev_anchor_seq {
            return Err(HandoverError::NonMonotonicSeq {
                prev_seq: prev_anchor_seq,
                found_seq: handover.payload.anchor_seq,
            });
        }
        if handover.payload.anchor_seq == prev_anchor_seq
            && (Some(handover.payload.anchor_entry_id) != prev_anchor_entry
                || Some(handover.payload.anchor_chain_acc_hash) != prev_anchor_acc)
        {
            return Err(HandoverError::AnchorMismatch {
                seq: handover.payload.anchor_seq,
                detail: "handovers at identical anchor_seq disagree on entry_id or chain_acc_hash"
                    .to_owned(),
            });
        }

        handover.verify_against_policy(&current_policy)?;

        handover_out_seqs.insert(current_epoch, handover.payload.anchor_seq);
        anchors.push(HandoverAnchorSummary {
            from_epoch: handover.payload.from_epoch,
            to_epoch: handover.payload.to_epoch,
            handover_id: hid,
            anchor_seq: handover.payload.anchor_seq,
            anchor_entry_id: handover.payload.anchor_entry_id,
            anchor_chain_acc_hash: handover.payload.anchor_chain_acc_hash,
            anchor_checkpoint_id: handover.payload.anchor_checkpoint_id,
        });

        current_epoch = handover.payload.to_epoch;
        current_policy = handover.payload.next_policy.clone();
        prev_handover_id = Some(hid);
        prev_anchor_seq = handover.payload.anchor_seq;
        prev_anchor_entry = Some(handover.payload.anchor_entry_id);
        prev_anchor_acc = Some(handover.payload.anchor_chain_acc_hash);
        epoch_policies.insert(current_epoch, current_policy.clone());
    }

    Ok(VerifiedHandoverChain {
        journal_id: genesis.id,
        active_epoch: current_epoch,
        active_policy: current_policy,
        last_handover_id: prev_handover_id,
        last_anchor_seq: prev_anchor_seq,
        epoch_policies,
        handover_out_seqs,
        anchors,
    })
}

/// Strictly verify an [`OpenedJournalCheckpoint`] under an explicit
/// `witness_epoch` from a [`VerifiedHandoverChain`].
///
/// Enforces stale-epoch upper authority bounds (`witness_epoch < active_epoch &&
/// checkpoint_seq > handover_out_seq` -> [`HandoverError::StaleWitnessEpoch`])
/// and verifies checkpoint witness attestations via `witness_preimage` and
/// [`verify_ed25519_batch`].
pub fn verify_checkpoint_at_epoch(
    checkpoint: &OpenedJournalCheckpoint,
    genesis: &OpenedJournalGenesis,
    chain: &VerifiedHandoverChain,
    witness_epoch: u64,
) -> Result<(), HandoverError> {
    verify_opened_genesis(genesis)?;
    verify_opened_checkpoint_envelope(checkpoint)?;
    if chain.journal_id != genesis.id {
        return Err(HandoverError::JournalMismatch {
            expected: genesis.id,
            found: chain.journal_id,
        });
    }
    if checkpoint.checkpoint.journal_id != genesis.id {
        return Err(HandoverError::JournalMismatch {
            expected: genesis.id,
            found: checkpoint.checkpoint.journal_id,
        });
    }
    let policy =
        chain.check_epoch_authority_at_seq(witness_epoch, checkpoint.checkpoint.checkpoint_seq)?;
    verify_checkpoint_attestations_against_policy(checkpoint, policy)
}

/// Verify an [`OpenedJournalCheckpoint`] against the authoritative witness
/// epoch(s) in `chain` for `checkpoint.checkpoint.checkpoint_seq`, returning
/// the matched authoritative epoch number.
///
/// Checks authoritative epochs from newest down to oldest so rotated witnesses
/// take precedence at handover boundaries while retired witnesses remain valid
/// strictly at or below their `handover_out_seq` and fail closed above it.
pub fn verify_checkpoint_against_chain(
    checkpoint: &OpenedJournalCheckpoint,
    genesis: &OpenedJournalGenesis,
    chain: &VerifiedHandoverChain,
) -> Result<u64, HandoverError> {
    verify_opened_genesis(genesis)?;
    verify_opened_checkpoint_envelope(checkpoint)?;
    if chain.journal_id != genesis.id {
        return Err(HandoverError::JournalMismatch {
            expected: genesis.id,
            found: chain.journal_id,
        });
    }
    if checkpoint.checkpoint.journal_id != genesis.id {
        return Err(HandoverError::JournalMismatch {
            expected: genesis.id,
            found: checkpoint.checkpoint.journal_id,
        });
    }
    let seq = checkpoint.checkpoint.checkpoint_seq;
    let mut last_err: Option<HandoverError> = None;
    for (&epoch, policy) in chain.epoch_policies.iter().rev() {
        // Epoch `epoch > 0` only begins at `handover_out_seq(epoch - 1)`.
        if epoch > 0
            && let Some(start_seq) = chain.handover_out_seq(epoch - 1)
            && seq < start_seq
        {
            continue;
        }
        // Retired epoch `epoch < active_epoch` cannot attest strictly past its handover seq.
        if epoch < chain.active_epoch
            && let Some(out_seq) = chain.handover_out_seq(epoch)
            && seq > out_seq
        {
            continue;
        }
        match verify_checkpoint_attestations_against_policy(checkpoint, policy) {
            Ok(()) => return Ok(epoch),
            Err(err) => {
                last_err = Some(err);
            }
        }
    }
    Err(last_err.unwrap_or(HandoverError::InsufficientQuorum {
        required: 1,
        verified: 0,
    }))
}

fn verify_checkpoint_attestations_against_policy(
    checkpoint: &OpenedJournalCheckpoint,
    policy: &JournalCheckpointPolicy,
) -> Result<(), HandoverError> {
    if policy.quorum_m == 0 {
        return Err(HandoverError::InsufficientQuorum {
            required: 1,
            verified: 0,
        });
    }
    validate_checkpoint_policy(policy, "checkpoint_policy")?;

    let digest = checkpoint.checkpoint.attestation_digest();
    let preimage = witness_preimage(&digest);
    let mut seen_keys = BTreeSet::new();
    let mut batch_items = Vec::with_capacity(checkpoint.checkpoint.witness_sigs.len());

    for att in &checkpoint.checkpoint.witness_sigs {
        verify_handover_public_key(&att.key, "checkpoint.witness_sigs")?;
        if !policy.witness_keys.contains(&att.key) {
            return Err(HandoverError::UnauthorizedWitness {
                field: "checkpoint.witness_sigs",
            });
        }
        if !seen_keys.insert(att.key) {
            return Err(HandoverError::DuplicateWitness);
        }
        batch_items.push(Ed25519BatchItem {
            message: preimage.as_slice(),
            signature: &att.signature,
            public_key: &att.key,
        });
    }

    if seen_keys.len() < usize::from(policy.quorum_m) {
        return Err(HandoverError::InsufficientQuorum {
            required: policy.quorum_m,
            verified: seen_keys.len(),
        });
    }

    verify_ed25519_batch(&batch_items).map_err(|failure| match failure.kind {
        BatchVerifyFailureKind::WeakKey => HandoverError::WeakKey {
            field: "checkpoint.witness_sigs",
        },
        BatchVerifyFailureKind::BadKey => HandoverError::InvalidPublicKey {
            field: "checkpoint.witness_sigs",
        },
        BatchVerifyFailureKind::BadSignature => HandoverError::InvalidSignature {
            field: "checkpoint.witness_sigs",
            index: failure.index,
        },
    })
}

/// Verify end-to-end continuity of a compacted `StrictChain` journal from
/// `genesis` across `handovers`, `tombstone`, optional `anchor_checkpoint`, and
/// `retained_suffix`, enforcing `trust_policy` and `local_high_water`.
pub fn verify_pruned_journal_continuity(
    genesis: &OpenedJournalGenesis,
    handovers: &[WitnessHandoverCheckpoint],
    tombstone: &PrefixPruneTombstone,
    retained_suffix: &[OpenedJournalEntry],
    anchor_checkpoint: Option<&OpenedJournalCheckpoint>,
    local_high_water: Option<&JournalHighWater>,
    trust_policy: CheckpointTrustPolicy,
    active_writer_set: Option<&WriterSetSpec>,
) -> Result<VerifiedPrunedJournal, HandoverError> {
    verify_opened_genesis(genesis)?;
    if genesis.genesis.mode != JournalMode::StrictChain {
        return Err(HandoverError::UnsupportedMode {
            detail: "prefix pruning continuity requires StrictChain mode".to_owned(),
        });
    }
    if trust_policy != CheckpointTrustPolicy::TrustedQuorum {
        return Err(HandoverError::TrustPolicyRefusesPrunedPrefix {
            pruned_through_seq: tombstone.payload.pruned_through_seq,
        });
    }

    let writer_set = active_writer_set.unwrap_or(&genesis.genesis.initial_writer_set);
    writer_set.validate(JournalMode::StrictChain)?;

    let chain = verify_handover_chain(genesis, handovers)?;
    tombstone.payload.validate()?;
    if tombstone.payload.journal_id != genesis.id {
        return Err(HandoverError::JournalMismatch {
            expected: genesis.id,
            found: tombstone.payload.journal_id,
        });
    }

    let tombstone_policy = chain.check_epoch_authority_at_seq(
        tombstone.payload.witness_epoch,
        tombstone.payload.pruned_through_seq,
    )?;
    tombstone.verify_against_policy(tombstone.payload.witness_epoch, tombstone_policy)?;
    let tombstone_id = tombstone.tombstone_id()?;

    // Cross-check any handover whose anchor_seq lands directly on pruned_through_seq.
    for anchor in &chain.anchors {
        if anchor.anchor_seq == tombstone.payload.pruned_through_seq
            && (anchor.anchor_entry_id != tombstone.payload.anchor_entry_id
                || anchor.anchor_chain_acc_hash != tombstone.payload.anchor_chain_acc_hash)
        {
            return Err(HandoverError::AnchorMismatch {
                seq: anchor.anchor_seq,
                detail: "handover anchor at pruned_through_seq disagrees with prune tombstone"
                    .to_owned(),
            });
        }
    }

    // Bind optional anchor_checkpoint strictly against tombstone and witness epoch.
    if let Some(cp) = anchor_checkpoint {
        verify_checkpoint_at_epoch(cp, genesis, &chain, tombstone.payload.witness_epoch)?;
        if cp.checkpoint.checkpoint_seq != tombstone.payload.pruned_through_seq
            || cp.checkpoint.entry_id != tombstone.payload.anchor_entry_id
            || cp.checkpoint.chain_acc_hash != tombstone.payload.anchor_chain_acc_hash
            || cp.checkpoint.attestation_digest() != tombstone.payload.anchor_checkpoint_digest
        {
            return Err(HandoverError::CheckpointAnchorMismatch {
                detail: "anchor checkpoint fields or attestation digest disagree with tombstone"
                    .to_owned(),
            });
        }
        if let Some(expected_cp_id) = tombstone.payload.anchor_checkpoint_id
            && cp.id != expected_cp_id
        {
            return Err(HandoverError::CheckpointAnchorMismatch {
                detail: "anchor checkpoint envelope ID disagrees with tombstone".to_owned(),
            });
        }
    }

    // Cryptographically re-verify every retained suffix entry in batch.
    verify_opened_entries_batch(retained_suffix)?;

    // Index suffix entries by sequence number, rejecting pruned-prefix, wrong-journal,
    // unauthorized, duplicate, or equivocating entries.
    let mut suffix_by_seq: BTreeMap<u64, &OpenedJournalEntry> = BTreeMap::new();
    for opened in retained_suffix {
        if opened.entry.journal_id != genesis.id {
            return Err(HandoverError::JournalMismatch {
                expected: genesis.id,
                found: opened.entry.journal_id,
            });
        }
        if opened.entry.seq <= tombstone.payload.pruned_through_seq {
            return Err(HandoverError::EntryInsidePrunedPrefix {
                seq: opened.entry.seq,
                pruned_through_seq: tombstone.payload.pruned_through_seq,
            });
        }
        if !writer_set.contains(opened.signer_key())
            || opened.entry.writer_set_epoch != writer_set.epoch
        {
            return Err(HandoverError::UnauthorizedSuffixEntry {
                seq: opened.entry.seq,
                detail: "entry signer or writer_set_epoch is not authorized".to_owned(),
            });
        }
        opened
            .entry
            .validate_for_mode(JournalMode::StrictChain)
            .map_err(|err| HandoverError::InvalidField {
                field: "retained_suffix",
                detail: err.to_string(),
            })?;
        if let Some(existing) = suffix_by_seq.get(&opened.entry.seq) {
            if existing.id == opened.id {
                return Err(HandoverError::DuplicateSuffixEntry {
                    seq: opened.entry.seq,
                    entry_id: opened.id,
                });
            }
            let proof = JournalForkProof::canonical(
                genesis.id,
                *opened.signer_key(),
                opened.entry.seq,
                existing.id,
                opened.id,
            );
            return Err(HandoverError::SuffixEquivocation {
                proof: Box::new(proof),
            });
        }
        suffix_by_seq.insert(opened.entry.seq, opened);
    }

    // Walk contiguous suffix anchored at the prune tombstone.
    let mut cur_seq = tombstone.payload.pruned_through_seq;
    let mut cur_id = tombstone.payload.anchor_entry_id;
    let mut chain_acc = tombstone.payload.anchor_chain_acc_hash;
    let mut hw_matched = if let Some(hw) = local_high_water
        && hw.seq == cur_seq
    {
        if cur_id != hw.entry_id || chain_acc != hw.chain_acc_hash {
            return Err(HandoverError::RollbackDetected {
                pinned_seq: hw.seq,
                detail: "tombstone anchor at pinned high-water seq disagrees with local pin"
                    .to_owned(),
            });
        }
        true
    } else {
        false
    };

    let mut visited = 0usize;
    while visited < suffix_by_seq.len() {
        let Some(expected_seq) = cur_seq.checked_add(1) else {
            return Err(HandoverError::InvalidField {
                field: "retained_suffix",
                detail: "sequence number overflow while walking retained suffix".to_owned(),
            });
        };
        let Some(entry) = suffix_by_seq.get(&expected_seq).copied() else {
            let found_seq = suffix_by_seq
                .range((
                    std::ops::Bound::Excluded(cur_seq),
                    std::ops::Bound::Unbounded,
                ))
                .next()
                .map_or(expected_seq, |(&seq, _)| seq);
            return Err(HandoverError::SequenceGap {
                expected_seq,
                found_seq,
            });
        };
        if entry.entry.prev[0] != cur_id {
            return Err(HandoverError::UnanchoredSuffixEntry {
                seq: expected_seq,
                expected_prev: cur_id,
                found_prev: entry.entry.prev[0],
            });
        }

        cur_seq = expected_seq;
        cur_id = entry.id;
        chain_acc = advance_chain_acc(&chain_acc, &cur_id);
        visited += 1;

        for anchor in &chain.anchors {
            if anchor.anchor_seq == cur_seq
                && (anchor.anchor_entry_id != cur_id || anchor.anchor_chain_acc_hash != chain_acc)
            {
                return Err(HandoverError::AnchorMismatch {
                    seq: cur_seq,
                    detail: "handover anchor disagrees with verified retained suffix".to_owned(),
                });
            }
        }

        if let Some(hw) = local_high_water
            && hw.seq == cur_seq
        {
            if cur_id != hw.entry_id || chain_acc != hw.chain_acc_hash {
                return Err(HandoverError::RollbackDetected {
                    pinned_seq: hw.seq,
                    detail:
                        "retained suffix entry at pinned high-water seq disagrees with local pin"
                            .to_owned(),
                });
            }
            hw_matched = true;
        }
    }

    for anchor in &chain.anchors {
        if anchor.anchor_seq > cur_seq {
            return Err(HandoverError::HandoverBeyondHead {
                anchor_seq: anchor.anchor_seq,
                head_seq: cur_seq,
            });
        }
    }

    if let Some(hw) = local_high_water {
        if cur_seq < hw.seq {
            return Err(HandoverError::RollbackDetected {
                pinned_seq: hw.seq,
                detail: format!(
                    "verified head seq {cur_seq} is behind locally pinned high-water seq {}",
                    hw.seq
                ),
            });
        }
        if hw.seq >= tombstone.payload.pruned_through_seq && !hw_matched {
            return Err(HandoverError::RollbackDetected {
                pinned_seq: hw.seq,
                detail: "pinned high-water entry was not matched on verified suffix".to_owned(),
            });
        }
    }

    Ok(VerifiedPrunedJournal {
        journal_id: genesis.id,
        active_witness_epoch: chain.active_epoch,
        active_witness_policy: chain.active_policy,
        pruned_through_seq: tombstone.payload.pruned_through_seq,
        retained_from_seq: tombstone.payload.retained_from_seq,
        head_seq: cur_seq,
        head_entry_id: cur_id,
        head_chain_acc_hash: chain_acc,
        tombstone_id,
        verified_suffix_len: visited,
    })
}
