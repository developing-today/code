//! Inspection, verification, and writer-key fencing engines for journal fork
//! reconciliation (`IDEA-0656`).

use std::collections::{BTreeMap, BTreeSet};

use crate::hash_profile::ProfileDispatch;
use crate::id_shape::{DIGEST_BYTES, HashProfile};
use crate::signed_envelope::{EnvelopeId, LogicalGraphId};

use super::super::journal::{
    JOURNAL_ENTRY_DOMAIN, JOURNAL_GENESIS_DOMAIN, JournalEntry, JournalError, JournalForkProof,
    JournalGenesis, JournalHighWater, JournalId, JournalMode, JournalPayload, OpenedJournalEntry,
    OpenedJournalGenesis, WriterSetSpec, advance_chain_acc,
};
use super::super::journal_batch::{BatchVerifyFailureKind, Ed25519BatchItem, verify_ed25519_batch};
use super::codec::check_raw_blake3_id;
use super::{
    AffectedGraphSummary, ArchivedBranchReceipt, BranchEntryDigest, BranchReintegrationPlan,
    BranchSummary, DivergingEntryInfo, FORK_BRANCH_DIGEST_DOMAIN, ForkBranchSelector,
    ForkInspectionReport, ForkResolutionId, ForkResolutionPolicy, JOURNAL_RECONCILE_WIRE_VERSION,
    JournalForkResolution, MAX_INSPECTED_BRANCH_ENTRIES, PayloadKindTag, ReconcileError,
    ReintegrationAction, SideBySideEntryDiff, WriterKeyFence, fork_proof_digest,
    journal_scope_digest, verify_reconcile_public_key,
};

/// Verified result returned by [`verify_fork_resolution`] and
/// [`verify_fork_resolution_at_epoch`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedForkResolution {
    /// Deterministic identifier of the verified [`JournalForkResolution`].
    pub resolution_id: ForkResolutionId,
    /// Journal genesis identifier.
    pub journal_id: JournalId,
    /// Canonical [`fork_proof_digest`] of the resolved fork.
    pub fork_proof_digest: [u8; DIGEST_BYTES],
    /// Branch selected as surviving.
    pub surviving_branch: ForkBranchSelector,
    /// Digest of the archived opposite branch.
    pub archived_branch_digest: [u8; DIGEST_BYTES],
    /// Unfrozen monotonic [`JournalHighWater`] at the surviving branch tip.
    pub unfrozen_high_water: JournalHighWater,
    /// Verified writer-key fence blocking the equivocating signer.
    pub writer_fence: WriterKeyFence,
    /// Optional validated replacement writer set at a higher epoch.
    pub replacement_writer_set: Option<WriterSetSpec>,
    /// Optional validated bijective reintegration plan.
    pub reintegration_plan: Option<BranchReintegrationPlan>,
    /// Set of distinct authorized approver keys whose signatures verified.
    pub verified_approvers: BTreeSet<[u8; 32]>,
}

/// Admission outcome returned by [`evaluate_fenced_entry`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FencedEntryDecision {
    /// Entry is allowed (clean pre-fork prefix, non-fenced writer, or explicitly
    /// committed surviving-branch entry).
    Allowed,
    /// Entry was authored by the fenced writer strictly after `fenced_after_seq`.
    RejectedFenced,
    /// Entry was authored by the fenced writer in `(common_ancestor_seq,
    /// fenced_after_seq]` but is NOT in the committed surviving branch (losing
    /// branch or third equivocation).
    RejectedArchivedOrUnselected,
}

/// Compute the deterministic domain-separated BLAKE3 digest of a fork branch
/// (`FORK_BRANCH_DIGEST_DOMAIN`).
pub fn compute_branch_digest(
    journal_id: &JournalId,
    proof_digest: &[u8; DIGEST_BYTES],
    selector: ForkBranchSelector,
    entries: &[BranchEntryDigest],
) -> Result<[u8; DIGEST_BYTES], ReconcileError> {
    check_raw_blake3_id(journal_id, "branch.journal_id")?;
    if entries.is_empty() {
        return Err(ReconcileError::InvalidBranch {
            branch: selector.as_str(),
            detail: "branch entries must be non-empty".to_owned(),
        });
    }
    let selector_tag: u8 = match selector {
        ForkBranchSelector::BranchA => 0,
        ForkBranchSelector::BranchB => 1,
    };
    let mut hasher = blake3::Hasher::new();
    hasher.update(FORK_BRANCH_DIGEST_DOMAIN);
    hasher.update(journal_id.content_id().digest());
    hasher.update(proof_digest);
    hasher.update(&[selector_tag]);
    hasher.update(&(entries.len() as u64).to_be_bytes());
    for entry in entries {
        entry.validate()?;
        hasher.update(&entry.seq.to_be_bytes());
        hasher.update(entry.entry_id.content_id().digest());
        hasher.update(&entry.signer_key);
        hasher.update(&entry.payload_digest);
    }
    Ok(*hasher.finalize().as_bytes())
}

fn verify_opened_genesis(genesis: &OpenedJournalGenesis) -> Result<(), ReconcileError> {
    let dispatch = ProfileDispatch::default();
    if genesis.envelope.body.domain != JOURNAL_GENESIS_DOMAIN {
        return Err(ReconcileError::Journal(JournalError::WrongDomain(
            genesis.envelope.body.domain.clone(),
        )));
    }
    verify_reconcile_public_key(&genesis.envelope.body.key, "genesis.body.key")?;
    genesis.envelope.verify(&dispatch)?;
    let recomputed_id = genesis.envelope.id(HashProfile::RawBlake3_256)?;
    if recomputed_id != genesis.id {
        return Err(ReconcileError::InvalidField {
            field: "genesis.id",
            detail: "genesis envelope ID does not match verified envelope".to_owned(),
        });
    }
    let decoded = JournalGenesis::from_payload(&genesis.envelope.payload)?;
    if decoded != genesis.genesis {
        return Err(ReconcileError::InvalidField {
            field: "genesis.payload",
            detail: "genesis payload struct disagrees with verified envelope payload".to_owned(),
        });
    }
    genesis.genesis.validate()?;
    Ok(())
}

fn verify_opened_entries_batch(entries: &[OpenedJournalEntry]) -> Result<(), ReconcileError> {
    if entries.is_empty() {
        return Ok(());
    }
    let dispatch = ProfileDispatch::default();
    let mut preimages: Vec<Vec<u8>> = Vec::with_capacity(entries.len());

    for opened in entries {
        if opened.envelope.body.domain != JOURNAL_ENTRY_DOMAIN {
            return Err(ReconcileError::Journal(JournalError::WrongDomain(
                opened.envelope.body.domain.clone(),
            )));
        }
        verify_reconcile_public_key(&opened.envelope.body.key, "entry.body.key")?;
        opened.envelope.verify_metadata_and_payload(&dispatch)?;
        let recomputed_id = opened.envelope.id(HashProfile::RawBlake3_256)?;
        if recomputed_id != opened.id {
            return Err(ReconcileError::InvalidField {
                field: "entry.id",
                detail: "entry envelope ID does not match verified envelope".to_owned(),
            });
        }
        let decoded = JournalEntry::from_payload(&opened.envelope.payload)?;
        if decoded != opened.entry {
            return Err(ReconcileError::InvalidField {
                field: "entry.payload",
                detail: "entry payload struct disagrees with verified envelope payload".to_owned(),
            });
        }
        if opened.envelope.body.subject != Some(*opened.entry.journal_id.content_id()) {
            return Err(ReconcileError::InvalidField {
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
        BatchVerifyFailureKind::WeakKey => ReconcileError::WeakKey {
            field: "entry.body.key",
        },
        BatchVerifyFailureKind::BadKey => ReconcileError::InvalidPublicKey {
            field: "entry.body.key",
        },
        BatchVerifyFailureKind::BadSignature => ReconcileError::InvalidSignature {
            field: "entry.signature",
            index: failure.index,
        },
    })?;
    Ok(())
}

fn entry_payload_info(opened: &OpenedJournalEntry) -> DivergingEntryInfo {
    let (payload_kind, payload_digest, payload_byte_len, referenced_blob_id) =
        match &opened.entry.payload {
            JournalPayload::InlineCbor(bytes) => (
                PayloadKindTag::InlineCbor,
                *blake3::hash(bytes).as_bytes(),
                bytes.len() as u64,
                None,
            ),
            JournalPayload::BlobRef(blob_id) => (
                PayloadKindTag::BlobRef,
                *blob_id.content_id().digest(),
                DIGEST_BYTES as u64,
                Some(*blob_id),
            ),
        };
    DivergingEntryInfo {
        entry_id: opened.id,
        seq: opened.entry.seq,
        signer_key: *opened.signer_key(),
        payload_kind,
        payload_digest,
        payload_byte_len,
        referenced_blob_id,
    }
}

fn validate_and_summarize_branch(
    genesis: &OpenedJournalGenesis,
    active_writer_set: &WriterSetSpec,
    proof: &JournalForkProof,
    proof_digest: &[u8; DIGEST_BYTES],
    selector: ForkBranchSelector,
    expected_root: EnvelopeId,
    entries: &[OpenedJournalEntry],
) -> Result<(BranchSummary, Vec<DivergingEntryInfo>), ReconcileError> {
    let label = selector.as_str();
    if entries.is_empty() || entries.len() > MAX_INSPECTED_BRANCH_ENTRIES {
        return Err(ReconcileError::InvalidBranch {
            branch: label,
            detail: format!("branch entry count must be 1..={MAX_INSPECTED_BRANCH_ENTRIES}"),
        });
    }

    let first = &entries[0];
    if first.entry.journal_id != genesis.id {
        return Err(ReconcileError::JournalMismatch {
            expected: genesis.id,
            found: first.entry.journal_id,
        });
    }
    if first.id != expected_root {
        return Err(ReconcileError::InvalidBranch {
            branch: label,
            detail: "first entry in branch does not match fork_proof root".to_owned(),
        });
    }
    if first.entry.seq != proof.seq || *first.signer_key() != proof.signer {
        return Err(ReconcileError::InvalidBranch {
            branch: label,
            detail: "fork root entry seq or signer does not match fork_proof".to_owned(),
        });
    }
    if first.entry.writer_set_epoch != active_writer_set.epoch {
        return Err(ReconcileError::InvalidBranch {
            branch: label,
            detail: "fork root writer_set_epoch does not match active writer set".to_owned(),
        });
    }
    first
        .entry
        .validate_for_mode(genesis.genesis.mode)
        .map_err(|err| ReconcileError::InvalidBranch {
            branch: label,
            detail: err.to_string(),
        })?;

    let mut seen_in_branch: BTreeMap<[u8; DIGEST_BYTES], u64> = BTreeMap::new();
    let mut branch_digests = Vec::with_capacity(entries.len());
    let mut diverging_infos = Vec::with_capacity(entries.len());
    let mut max_seq = 0u64;
    let mut head_entry_id = first.id;

    for (idx, opened) in entries.iter().enumerate() {
        if opened.entry.journal_id != genesis.id {
            return Err(ReconcileError::JournalMismatch {
                expected: genesis.id,
                found: opened.entry.journal_id,
            });
        }
        if !active_writer_set.contains(opened.signer_key())
            || opened.entry.writer_set_epoch != active_writer_set.epoch
        {
            return Err(ReconcileError::InvalidBranch {
                branch: label,
                detail: format!(
                    "entry at index {idx} is not authorized in active writer set epoch {}",
                    active_writer_set.epoch
                ),
            });
        }
        opened
            .entry
            .validate_for_mode(genesis.genesis.mode)
            .map_err(|err| ReconcileError::InvalidBranch {
                branch: label,
                detail: err.to_string(),
            })?;

        let id_bytes = *opened.id.content_id().digest();
        if idx > 0 {
            match genesis.genesis.mode {
                JournalMode::StrictChain => {
                    let prev_entry = &entries[idx - 1];
                    let Some(expected_seq) = prev_entry.entry.seq.checked_add(1) else {
                        return Err(ReconcileError::InvalidBranch {
                            branch: label,
                            detail: "branch sequence number overflow".to_owned(),
                        });
                    };
                    if opened.entry.seq != expected_seq || opened.entry.prev[0] != prev_entry.id {
                        return Err(ReconcileError::InvalidBranch {
                            branch: label,
                            detail: format!(
                                "StrictChain branch discontinuity at index {idx} (expected seq {expected_seq}, prev {:?})",
                                prev_entry.id
                            ),
                        });
                    }
                }
                JournalMode::CausalDag => {
                    let links_advancing_prior = opened.entry.prev.iter().any(|p| {
                        seen_in_branch
                            .get(p.content_id().digest())
                            .is_some_and(|parent_seq| opened.entry.seq > *parent_seq)
                    });
                    if !links_advancing_prior {
                        return Err(ReconcileError::InvalidBranch {
                            branch: label,
                            detail: format!(
                                "CausalDag branch entry at index {idx} must link a prior branch entry with strictly lower seq"
                            ),
                        });
                    }
                }
            }
        }

        if seen_in_branch.insert(id_bytes, opened.entry.seq).is_some() {
            return Err(ReconcileError::InvalidBranch {
                branch: label,
                detail: format!("duplicate entry {:?} within branch", opened.id),
            });
        }
        if opened.entry.seq >= max_seq {
            max_seq = opened.entry.seq;
            head_entry_id = opened.id;
        }
        let info = entry_payload_info(opened);
        branch_digests.push(BranchEntryDigest {
            seq: info.seq,
            entry_id: info.entry_id,
            signer_key: info.signer_key,
            payload_digest: info.payload_digest,
        });
        diverging_infos.push(info);
    }

    let branch_digest =
        compute_branch_digest(&genesis.id, proof_digest, selector, &branch_digests)?;
    let summary = BranchSummary {
        selector,
        head_seq: max_seq,
        head_entry_id,
        entry_count: branch_digests.len() as u64,
        branch_digest,
        entries: branch_digests,
    };
    Ok((summary, diverging_infos))
}

fn derive_common_ancestor(
    genesis: &OpenedJournalGenesis,
    proof: &JournalForkProof,
    root_a: &OpenedJournalEntry,
    root_b: &OpenedJournalEntry,
) -> Result<(u64, EnvelopeId), ReconcileError> {
    match genesis.genesis.mode {
        JournalMode::StrictChain => {
            if proof.seq == 1 {
                if root_a.entry.prev[0] != genesis.id || root_b.entry.prev[0] != genesis.id {
                    return Err(ReconcileError::DisjointForkParents);
                }
                Ok((0, genesis.id))
            } else {
                if root_a.entry.prev[0] != root_b.entry.prev[0] {
                    return Err(ReconcileError::DisjointForkParents);
                }
                Ok((proof.seq - 1, root_a.entry.prev[0]))
            }
        }
        JournalMode::CausalDag => {
            let parents_a: BTreeMap<[u8; DIGEST_BYTES], EnvelopeId> = root_a
                .entry
                .prev
                .iter()
                .map(|p| (*p.content_id().digest(), *p))
                .collect();
            let parents_b: BTreeSet<[u8; DIGEST_BYTES]> = root_b
                .entry
                .prev
                .iter()
                .map(|p| *p.content_id().digest())
                .collect();
            let shared: Vec<EnvelopeId> = parents_a
                .iter()
                .filter_map(|(d, id)| parents_b.contains(d).then_some(*id))
                .collect();
            if shared.is_empty() {
                return Err(ReconcileError::DisjointForkParents);
            }
            if proof.seq == 1 {
                if !shared.contains(&genesis.id) {
                    return Err(ReconcileError::DisjointForkParents);
                }
                return Ok((0, genesis.id));
            }
            let ancestor_id = shared[0];
            let ancestor_seq = if ancestor_id == genesis.id {
                0
            } else {
                proof.seq - 1
            };
            Ok((ancestor_seq, ancestor_id))
        }
    }
}

/// Inspect two competing branches rooted at `proof` against `genesis`'s
/// `initial_writer_set` and produce a deterministic [`ForkInspectionReport`].
pub fn inspect_fork(
    genesis: &OpenedJournalGenesis,
    proof: &JournalForkProof,
    first_branch: &[OpenedJournalEntry],
    second_branch: &[OpenedJournalEntry],
) -> Result<ForkInspectionReport, ReconcileError> {
    inspect_fork_with_writer_set(
        genesis,
        &genesis.genesis.initial_writer_set,
        proof,
        first_branch,
        second_branch,
    )
}

/// Inspect two competing branches rooted at `proof` against an explicit
/// `active_writer_set`.
///
/// Use this entry point for journals that have previously undergone writer-set
/// replacement and produce a deterministic [`ForkInspectionReport`].
pub fn inspect_fork_with_writer_set(
    genesis: &OpenedJournalGenesis,
    active_writer_set: &WriterSetSpec,
    proof: &JournalForkProof,
    first_branch: &[OpenedJournalEntry],
    second_branch: &[OpenedJournalEntry],
) -> Result<ForkInspectionReport, ReconcileError> {
    verify_opened_genesis(genesis)?;
    active_writer_set.validate(genesis.genesis.mode)?;
    let proof_digest = fork_proof_digest(proof)?;
    if proof.journal_id != genesis.id {
        return Err(ReconcileError::JournalMismatch {
            expected: genesis.id,
            found: proof.journal_id,
        });
    }
    if !active_writer_set.contains(&proof.signer) {
        return Err(ReconcileError::UnauthorizedForkSigner);
    }
    if first_branch.is_empty() || first_branch.len() > MAX_INSPECTED_BRANCH_ENTRIES {
        return Err(ReconcileError::InvalidBranch {
            branch: "branch_a",
            detail: format!("branch_a length must be 1..={MAX_INSPECTED_BRANCH_ENTRIES}"),
        });
    }
    if second_branch.is_empty() || second_branch.len() > MAX_INSPECTED_BRANCH_ENTRIES {
        return Err(ReconcileError::InvalidBranch {
            branch: "branch_b",
            detail: format!("branch_b length must be 1..={MAX_INSPECTED_BRANCH_ENTRIES}"),
        });
    }

    // Batch-verify all envelopes across both branches up front.
    let mut combined = Vec::with_capacity(first_branch.len() + second_branch.len());
    combined.extend_from_slice(first_branch);
    combined.extend_from_slice(second_branch);
    verify_opened_entries_batch(&combined)?;

    let (branch_a, infos_a) = validate_and_summarize_branch(
        genesis,
        active_writer_set,
        proof,
        &proof_digest,
        ForkBranchSelector::BranchA,
        proof.entry_a,
        first_branch,
    )?;
    let (branch_b, infos_b) = validate_and_summarize_branch(
        genesis,
        active_writer_set,
        proof,
        &proof_digest,
        ForkBranchSelector::BranchB,
        proof.entry_b,
        second_branch,
    )?;

    // Enforce disjoint branch entry sets.
    let a_ids: BTreeSet<[u8; DIGEST_BYTES]> = branch_a
        .entries
        .iter()
        .map(|e| *e.entry_id.content_id().digest())
        .collect();
    for entry_b in &branch_b.entries {
        if a_ids.contains(entry_b.entry_id.content_id().digest()) {
            return Err(ReconcileError::OverlappingBranches {
                entry_id: entry_b.entry_id,
            });
        }
    }

    let (common_ancestor_seq, common_ancestor_id) =
        derive_common_ancestor(genesis, proof, &first_branch[0], &second_branch[0])?;

    let max_len = infos_a.len().max(infos_b.len());
    let mut diverging_diffs = Vec::with_capacity(max_len);
    for idx in 0..max_len {
        let ea = infos_a.get(idx).cloned();
        let eb = infos_b.get(idx).cloned();
        let seq = ea
            .as_ref()
            .map(|e| e.seq)
            .or_else(|| eb.as_ref().map(|e| e.seq))
            .unwrap_or(proof.seq);
        let payloads_identical = match (&ea, &eb) {
            (Some(a), Some(b)) => {
                a.payload_kind == b.payload_kind
                    && a.payload_digest == b.payload_digest
                    && a.payload_byte_len == b.payload_byte_len
                    && a.referenced_blob_id == b.referenced_blob_id
            }
            _ => false,
        };
        diverging_diffs.push(SideBySideEntryDiff {
            seq,
            entry_a: ea,
            entry_b: eb,
            payloads_identical,
        });
    }

    let mut distinct_payloads = BTreeSet::new();
    let mut blob_map: BTreeMap<[u8; DIGEST_BYTES], EnvelopeId> = BTreeMap::new();
    let mut graph_map: BTreeMap<[u8; DIGEST_BYTES], LogicalGraphId> = BTreeMap::new();
    let mut affected_signers = BTreeSet::new();
    for (opened, info) in first_branch
        .iter()
        .zip(infos_a.iter())
        .chain(second_branch.iter().zip(infos_b.iter()))
    {
        distinct_payloads.insert(info.payload_digest);
        if let Some(blob_id) = info.referenced_blob_id {
            blob_map.insert(*blob_id.content_id().digest(), blob_id);
        }
        if let Some(graph_id) = opened.envelope.body.graph {
            graph_map.insert(*graph_id.as_bytes(), graph_id);
        }
        affected_signers.insert(info.signer_key);
    }

    let affected_summary = AffectedGraphSummary {
        total_diverging_entries: branch_a.entry_count + branch_b.entry_count,
        branch_a_entry_count: branch_a.entry_count,
        branch_b_entry_count: branch_b.entry_count,
        distinct_payload_digests: distinct_payloads.len() as u64,
        affected_blob_refs: blob_map.into_values().collect(),
        affected_graphs: graph_map.into_values().collect(),
        affected_signers,
    };

    let report = ForkInspectionReport {
        v: JOURNAL_RECONCILE_WIRE_VERSION,
        journal_id: genesis.id,
        mode: genesis.genesis.mode,
        fork_proof: *proof,
        fork_proof_digest: proof_digest,
        equivocating_writer_key: proof.signer,
        common_ancestor_seq,
        common_ancestor_id,
        branch_a,
        branch_b,
        diverging_diffs,
        affected_summary,
    };
    report.validate()?;
    Ok(report)
}

/// Build a validated [`ArchivedBranchReceipt`] for the opposite branch of
/// `surviving_branch` directly from a [`ForkInspectionReport`].
pub fn build_archived_branch_receipt(
    report: &ForkInspectionReport,
    surviving_branch: ForkBranchSelector,
    archive_blob_ref: Option<EnvelopeId>,
) -> Result<ArchivedBranchReceipt, ReconcileError> {
    report.validate()?;
    let archived_selector = surviving_branch.opposite();
    let archived = report.branch(archived_selector);
    let receipt = ArchivedBranchReceipt {
        v: JOURNAL_RECONCILE_WIRE_VERSION,
        journal_id: report.journal_id,
        fork_proof_digest: report.fork_proof_digest,
        archived_branch: archived_selector,
        archived_entry_ids: archived.entries.iter().map(|e| e.entry_id).collect(),
        archived_branch_digest: archived.branch_digest,
        archive_blob_ref,
    };
    receipt.validate()?;
    Ok(receipt)
}

/// Strictly verify a signed [`JournalForkResolution`] against `genesis`
/// (initial writer set), `report`, `common_ancestor_chain_acc`, and `policy`.
pub fn verify_fork_resolution(
    genesis: &OpenedJournalGenesis,
    report: &ForkInspectionReport,
    common_ancestor_chain_acc: [u8; DIGEST_BYTES],
    resolution: &JournalForkResolution,
    policy: &ForkResolutionPolicy,
) -> Result<VerifiedForkResolution, ReconcileError> {
    verify_fork_resolution_at_epoch(
        genesis,
        &genesis.genesis.initial_writer_set,
        report,
        common_ancestor_chain_acc,
        resolution,
        policy,
    )
}

/// Strictly verify a signed [`JournalForkResolution`] against an explicit
/// `prior_writer_set` epoch, `report`, `common_ancestor_chain_acc`, and `policy`.
pub fn verify_fork_resolution_at_epoch(
    genesis: &OpenedJournalGenesis,
    prior_writer_set: &WriterSetSpec,
    report: &ForkInspectionReport,
    common_ancestor_chain_acc: [u8; DIGEST_BYTES],
    resolution: &JournalForkResolution,
    policy: &ForkResolutionPolicy,
) -> Result<VerifiedForkResolution, ReconcileError> {
    verify_opened_genesis(genesis)?;
    prior_writer_set.validate(genesis.genesis.mode)?;
    policy.validate()?;
    report.validate()?;

    if report.journal_id != genesis.id {
        return Err(ReconcileError::JournalMismatch {
            expected: genesis.id,
            found: report.journal_id,
        });
    }
    if report.mode != genesis.genesis.mode {
        return Err(ReconcileError::ForkProofMismatch {
            detail: "report.mode disagrees with genesis.mode".to_owned(),
        });
    }
    if !prior_writer_set.contains(&report.fork_proof.signer) {
        return Err(ReconcileError::UnauthorizedForkSigner);
    }
    for branch in [&report.branch_a, &report.branch_b] {
        for entry in &branch.entries {
            if !prior_writer_set.contains(&entry.signer_key) {
                return Err(ReconcileError::InvalidBranch {
                    branch: branch.selector.as_str(),
                    detail: format!(
                        "branch entry at seq {} signer is not authorized in prior_writer_set epoch {}",
                        entry.seq, prior_writer_set.epoch
                    ),
                });
            }
        }
    }

    resolution.payload.validate()?;
    let payload = &resolution.payload;

    if payload.journal_id != genesis.id {
        return Err(ReconcileError::JournalMismatch {
            expected: genesis.id,
            found: payload.journal_id,
        });
    }
    if payload.fork_proof_digest != report.fork_proof_digest {
        return Err(ReconcileError::ForkProofMismatch {
            detail: "resolution fork_proof_digest disagrees with inspected report".to_owned(),
        });
    }
    if payload.common_ancestor_seq != report.common_ancestor_seq
        || payload.common_ancestor_id != report.common_ancestor_id
    {
        return Err(ReconcileError::ForkProofMismatch {
            detail: "resolution common_ancestor disagrees with inspected report".to_owned(),
        });
    }

    let surviving = report.branch(payload.surviving_branch);
    let archived = report.branch(payload.surviving_branch.opposite());

    // Validate writer fence binding to genesis, scope digest, equivocating signer, and bounds.
    let expected_scope_digest = journal_scope_digest(&genesis.genesis.scope)?;
    let fence = &payload.writer_fence;
    if fence.journal_id != genesis.id {
        return Err(ReconcileError::InvalidWriterFence {
            detail: "writer_fence.journal_id does not match genesis".to_owned(),
        });
    }
    if fence.scope_digest != expected_scope_digest {
        return Err(ReconcileError::InvalidWriterFence {
            detail: "writer_fence.scope_digest does not match genesis scope".to_owned(),
        });
    }
    if fence.fenced_writer_key != report.fork_proof.signer {
        return Err(ReconcileError::InvalidWriterFence {
            detail: "writer_fence.fenced_writer_key must match fork_proof.signer".to_owned(),
        });
    }
    let min_fence_seq = surviving
        .entries
        .iter()
        .filter(|e| e.signer_key == fence.fenced_writer_key)
        .fold(report.common_ancestor_seq, |acc, e| acc.max(e.seq));
    if fence.fenced_after_seq < min_fence_seq || fence.fenced_after_seq > surviving.head_seq {
        return Err(ReconcileError::InvalidWriterFence {
            detail: format!(
                "writer_fence.fenced_after_seq {} out of range {min_fence_seq}..={}",
                fence.fenced_after_seq, surviving.head_seq
            ),
        });
    }

    // Validate optional replacement writer set against journal mode, epoch monotonicity, and fence.
    if let Some(ws) = &payload.replacement_writer_set {
        ws.validate(genesis.genesis.mode)?;
        if ws.epoch <= prior_writer_set.epoch {
            return Err(ReconcileError::FencedKeyStillAuthorized {
                detail: format!(
                    "replacement_writer_set epoch {} must exceed prior epoch {}",
                    ws.epoch, prior_writer_set.epoch
                ),
            });
        }
        if ws.contains(&fence.fenced_writer_key) {
            return Err(ReconcileError::FencedKeyStillAuthorized {
                detail: "replacement_writer_set must exclude fenced_writer_key".to_owned(),
            });
        }
    }

    // Verify surviving branch metadata and recompute chain_acc_hash from common ancestor.
    if payload.surviving_head_seq != surviving.head_seq
        || payload.surviving_head_id != surviving.head_entry_id
        || payload.surviving_branch_digest != surviving.branch_digest
    {
        return Err(ReconcileError::BranchMismatch {
            detail: "resolution surviving branch head or digest disagrees with report".to_owned(),
        });
    }
    let expected_acc = surviving
        .entries
        .iter()
        .fold(common_ancestor_chain_acc, |acc, entry| {
            advance_chain_acc(&acc, &entry.entry_id)
        });
    if payload.surviving_head_chain_acc_hash != expected_acc {
        return Err(ReconcileError::ChainAccMismatch);
    }

    // Verify archived branch receipt and optional bijective reintegration plan.
    let expected_archived_ids: Vec<EnvelopeId> =
        archived.entries.iter().map(|e| e.entry_id).collect();
    if payload.archived_branch_receipt.archived_branch != payload.surviving_branch.opposite()
        || payload.archived_branch_receipt.archived_branch_digest != archived.branch_digest
        || payload.archived_branch_receipt.archived_entry_ids != expected_archived_ids
    {
        return Err(ReconcileError::BranchMismatch {
            detail: "archived_branch_receipt disagrees with inspected losing branch".to_owned(),
        });
    }
    if let Some(plan) = &payload.reintegration_plan {
        if plan.archived_branch_digest != archived.branch_digest {
            return Err(ReconcileError::ReintegrationMismatch {
                detail: "reintegration_plan.archived_branch_digest disagrees with archived branch"
                    .to_owned(),
            });
        }
        plan.validate_bijection(&expected_archived_ids)?;
        let archived_payload_digests: BTreeMap<_, _> = archived
            .entries
            .iter()
            .map(|e| (*e.entry_id.content_id().digest(), e.payload_digest))
            .collect();
        for step in &plan.steps {
            if let ReintegrationAction::ReplayAsSuccessor {
                source_entry_id,
                source_payload_digest,
                ..
            } = step
                && archived_payload_digests.get(source_entry_id.content_id().digest())
                    != Some(source_payload_digest)
            {
                return Err(ReconcileError::ReintegrationMismatch {
                    detail: format!(
                        "replay source_payload_digest disagrees with archived entry {source_entry_id:?}"
                    ),
                });
            }
        }
    }

    let verified_approvers = resolution.verify_signatures(policy)?;
    let resolution_id = resolution.resolution_id()?;

    Ok(VerifiedForkResolution {
        resolution_id,
        journal_id: genesis.id,
        fork_proof_digest: report.fork_proof_digest,
        surviving_branch: payload.surviving_branch,
        archived_branch_digest: archived.branch_digest,
        unfrozen_high_water: JournalHighWater {
            seq: surviving.head_seq,
            entry_id: surviving.head_entry_id,
            chain_acc_hash: expected_acc,
        },
        writer_fence: fence.clone(),
        replacement_writer_set: payload.replacement_writer_set.clone(),
        reintegration_plan: payload.reintegration_plan.clone(),
        verified_approvers,
    })
}

/// Convenience helper that runs [`inspect_fork`] and [`verify_fork_resolution`]
/// in a single step.
pub fn verify_fork_resolution_from_entries(
    genesis: &OpenedJournalGenesis,
    proof: &JournalForkProof,
    first_branch: &[OpenedJournalEntry],
    second_branch: &[OpenedJournalEntry],
    common_ancestor_chain_acc: [u8; DIGEST_BYTES],
    resolution: &JournalForkResolution,
    policy: &ForkResolutionPolicy,
) -> Result<VerifiedForkResolution, ReconcileError> {
    let report = inspect_fork(genesis, proof, first_branch, second_branch)?;
    verify_fork_resolution(
        genesis,
        &report,
        common_ancestor_chain_acc,
        resolution,
        policy,
    )
}

/// Deterministic admission guard enforcing a committed [`WriterKeyFence`].
///
/// - Entries authored by any non-fenced writer are [`FencedEntryDecision::Allowed`].
/// - Entries authored by `fence.fenced_writer_key` with `seq <= common_ancestor_seq`
///   belong to the clean pre-fork prefix and are [`FencedEntryDecision::Allowed`].
/// - Entries authored by `fence.fenced_writer_key` with `seq > fence.fenced_after_seq`
///   are [`FencedEntryDecision::RejectedFenced`].
/// - Entries authored by `fence.fenced_writer_key` in `(common_ancestor_seq,
///   fence.fenced_after_seq]` are allowed **only** if their ID is in
///   `committed_surviving_ids`; otherwise they return
///   [`FencedEntryDecision::RejectedArchivedOrUnselected`] (blocking losing-branch
///   re-injection and any third equivocation).
pub fn evaluate_fenced_entry(
    fence: &WriterKeyFence,
    committed_surviving_ids: &[EnvelopeId],
    common_ancestor_seq: u64,
    entry: &OpenedJournalEntry,
) -> Result<FencedEntryDecision, ReconcileError> {
    fence.validate()?;
    if common_ancestor_seq > fence.fenced_after_seq {
        return Err(ReconcileError::InvalidWriterFence {
            detail: format!(
                "common_ancestor_seq {common_ancestor_seq} exceeds fenced_after_seq {}",
                fence.fenced_after_seq
            ),
        });
    }
    if entry.entry.journal_id != fence.journal_id {
        return Err(ReconcileError::JournalMismatch {
            expected: fence.journal_id,
            found: entry.entry.journal_id,
        });
    }
    if *entry.signer_key() != fence.fenced_writer_key {
        return Ok(FencedEntryDecision::Allowed);
    }
    if entry.entry.seq <= common_ancestor_seq {
        return Ok(FencedEntryDecision::Allowed);
    }
    if entry.entry.seq > fence.fenced_after_seq {
        return Ok(FencedEntryDecision::RejectedFenced);
    }
    if committed_surviving_ids.contains(&entry.id) {
        Ok(FencedEntryDecision::Allowed)
    } else {
        Ok(FencedEntryDecision::RejectedArchivedOrUnselected)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod verify_hardening_tests {
    use super::*;
    use crate::id_shape::ContentId;

    fn raw_id(byte: u8) -> EnvelopeId {
        EnvelopeId::from_content_id(ContentId::new(
            HashProfile::RawBlake3_256,
            [byte; DIGEST_BYTES],
        ))
    }

    #[test]
    fn compute_branch_digest_rejects_empty_branch() {
        let err = compute_branch_digest(
            &raw_id(1),
            &[2u8; DIGEST_BYTES],
            ForkBranchSelector::BranchA,
            &[],
        )
        .expect_err("empty branch must fail closed");
        assert!(matches!(err, ReconcileError::InvalidBranch { .. }));
    }

    #[test]
    fn compute_branch_digest_distinguishes_branch_selectors() {
        let entry = BranchEntryDigest {
            seq: 1,
            entry_id: raw_id(3),
            signer_key: ed25519_dalek::SigningKey::from_bytes(&[4u8; 32])
                .verifying_key()
                .to_bytes(),
            payload_digest: [5u8; DIGEST_BYTES],
        };
        let da = compute_branch_digest(
            &raw_id(1),
            &[2u8; DIGEST_BYTES],
            ForkBranchSelector::BranchA,
            std::slice::from_ref(&entry),
        )
        .unwrap();
        let db = compute_branch_digest(
            &raw_id(1),
            &[2u8; DIGEST_BYTES],
            ForkBranchSelector::BranchB,
            &[entry],
        )
        .unwrap();
        assert_ne!(da, db);
    }
}
