//! Closed canonical CBOR wire records for fork inspection reports, writer-key
//! fences, archived branch receipts, bijective branch reintegration plans, and
//! signed fork resolutions (`IDEA-0656`).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;

use crate::canonical_cbor::{Value, encode_canonical};
use crate::id_shape::DIGEST_BYTES;
use crate::signed_envelope::{EnvelopeId, LogicalGraphId};

use super::super::journal::{JournalForkProof, JournalId, JournalMode, WriterSetSpec};
use super::codec::{
    CborFields, approvals_from_cbor, approvals_to_cbor, cbor_map, check_bounded_label,
    check_raw_blake3_id, decode_fork_report_cbor, encode_cbor_map, encode_fork_report_cbor,
    envelope_id_from_bytes, validate_writer_set_intrinsic, writer_set_from_cbor,
    writer_set_to_cbor,
};
use super::{
    ARCHIVED_BRANCH_RECEIPT_DIGEST_DOMAIN, FORK_REPORT_DIGEST_DOMAIN,
    FORK_RESOLUTION_ID_DIGEST_DOMAIN, ForkBranchSelector, ForkResolutionId, ForkResolutionPolicy,
    JOURNAL_RECONCILE_WIRE_VERSION, MAX_INSPECTED_BRANCH_ENTRIES, MAX_RECONCILE_REASON_BYTES,
    PayloadKindTag, REINTEGRATION_PLAN_DIGEST_DOMAIN, ReconcileError, ResolutionApproval,
    blake3_domain_digest, compute_branch_digest, fork_proof_digest, sign_resolution_approvals,
    verify_reconcile_public_key, verify_resolution_approvals,
};

const WRITER_FENCE_KEYS: &[&str] = &[
    "journal_id",
    "scope_digest",
    "fenced_writer_key",
    "fenced_after_seq",
];

const ARCHIVED_RECEIPT_KEYS: &[&str] = &[
    "v",
    "journal_id",
    "fork_proof_digest",
    "archived_branch",
    "archived_entry_ids",
    "archived_branch_digest",
    "archive_blob_ref",
];

const REINTEGRATION_PLAN_KEYS: &[&str] = &[
    "v",
    "journal_id",
    "fork_proof_digest",
    "archived_branch_digest",
    "steps",
];

const RESOLUTION_PAYLOAD_KEYS: &[&str] = &[
    "v",
    "resolution_nonce",
    "journal_id",
    "fork_proof_digest",
    "common_ancestor_seq",
    "common_ancestor_id",
    "surviving_branch",
    "surviving_head_seq",
    "surviving_head_id",
    "surviving_head_chain_acc_hash",
    "surviving_branch_digest",
    "archived_branch_receipt",
    "writer_fence",
    "replacement_writer_set",
    "reintegration_plan",
    "reason",
];

const RESOLUTION_KEYS: &[&str] = &["payload", "approvals"];

/// Metadata describing one entry on a diverging fork branch for side-by-side inspection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DivergingEntryInfo {
    /// Entry envelope ID.
    pub entry_id: EnvelopeId,
    /// Entry sequence number (`>= 1`).
    pub seq: u64,
    /// Ed25519 verifying key that signed this entry.
    pub signer_key: [u8; 32],
    /// Inline CBOR vs `BlobObjectV1` payload tag.
    pub payload_kind: PayloadKindTag,
    /// BLAKE3 digest of inline CBOR bytes or referenced blob envelope digest.
    pub payload_digest: [u8; DIGEST_BYTES],
    /// Byte length of inline payload (or `32` for `BlobRef`).
    pub payload_byte_len: u64,
    /// Referenced `id.blob/v1` envelope ID when `payload_kind == PayloadKindTag::BlobRef`.
    pub referenced_blob_id: Option<EnvelopeId>,
}

impl DivergingEntryInfo {
    /// Validate field profiles, key validity, and payload-kind consistency.
    pub fn validate(&self) -> Result<(), ReconcileError> {
        check_raw_blake3_id(&self.entry_id, "diverging_entry.entry_id")?;
        if self.seq == 0 {
            return Err(ReconcileError::InvalidField {
                field: "diverging_entry.seq",
                detail: "entry seq must be >= 1".to_owned(),
            });
        }
        verify_reconcile_public_key(&self.signer_key, "diverging_entry.signer_key")?;
        match (self.payload_kind, self.referenced_blob_id) {
            (PayloadKindTag::BlobRef, Some(blob_id)) => {
                check_raw_blake3_id(&blob_id, "diverging_entry.referenced_blob_id")?;
            }
            (PayloadKindTag::InlineCbor, None) => {}
            _ => {
                return Err(ReconcileError::InvalidField {
                    field: "diverging_entry.referenced_blob_id",
                    detail: "referenced_blob_id must be Some iff payload_kind == blob_ref"
                        .to_owned(),
                });
            }
        }
        Ok(())
    }
}

/// Side-by-side diff entry pairing competing branches at a diverging step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SideBySideEntryDiff {
    /// Representative sequence number at this diff position.
    pub seq: u64,
    /// Entry from Branch A at this position, if Branch A reached this length.
    pub entry_a: Option<DivergingEntryInfo>,
    /// Entry from Branch B at this position, if Branch B reached this length.
    pub entry_b: Option<DivergingEntryInfo>,
    /// True iff both entries are present and carry identical payloads.
    pub payloads_identical: bool,
}

impl SideBySideEntryDiff {
    /// Validate that at least one branch entry is present and `payloads_identical` is accurate.
    pub fn validate(&self) -> Result<(), ReconcileError> {
        if self.seq == 0 {
            return Err(ReconcileError::InvalidField {
                field: "diverging_diff.seq",
                detail: "diff seq must be >= 1".to_owned(),
            });
        }
        if self.entry_a.is_none() && self.entry_b.is_none() {
            return Err(ReconcileError::InvalidField {
                field: "diverging_diff",
                detail: "at least one of entry_a or entry_b must be present".to_owned(),
            });
        }
        if let Some(a) = &self.entry_a {
            a.validate()?;
        }
        if let Some(b) = &self.entry_b {
            b.validate()?;
        }
        let expected_identical = match (&self.entry_a, &self.entry_b) {
            (Some(a), Some(b)) => {
                a.payload_kind == b.payload_kind
                    && a.payload_digest == b.payload_digest
                    && a.payload_byte_len == b.payload_byte_len
                    && a.referenced_blob_id == b.referenced_blob_id
            }
            _ => false,
        };
        if self.payloads_identical != expected_identical {
            return Err(ReconcileError::InvalidField {
                field: "diverging_diff.payloads_identical",
                detail: "payloads_identical flag disagrees with entry payloads".to_owned(),
            });
        }
        Ok(())
    }
}

/// Compact digest entry committed into a [`BranchSummary`] and [`compute_branch_digest`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchEntryDigest {
    /// Entry sequence number (`>= 1`).
    pub seq: u64,
    /// Entry envelope ID.
    pub entry_id: EnvelopeId,
    /// Entry Ed25519 signer verifying key.
    pub signer_key: [u8; 32],
    /// Entry payload digest.
    pub payload_digest: [u8; DIGEST_BYTES],
}

impl BranchEntryDigest {
    /// Validate entry profile, positive seq, and torsion-free signer key.
    pub fn validate(&self) -> Result<(), ReconcileError> {
        if self.seq == 0 {
            return Err(ReconcileError::InvalidField {
                field: "branch_entry.seq",
                detail: "entry seq must be >= 1".to_owned(),
            });
        }
        check_raw_blake3_id(&self.entry_id, "branch_entry.entry_id")?;
        verify_reconcile_public_key(&self.signer_key, "branch_entry.signer_key")?;
        Ok(())
    }
}

/// Deterministic summary of one competing branch in a [`ForkInspectionReport`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchSummary {
    /// Which branch (`BranchA` or `BranchB`).
    pub selector: ForkBranchSelector,
    /// Highest sequence number observed on this branch.
    pub head_seq: u64,
    /// Envelope ID of the final entry in `entries`.
    pub head_entry_id: EnvelopeId,
    /// Number of entries in `entries`.
    pub entry_count: u64,
    /// Canonical [`compute_branch_digest`] committing all entries on this branch.
    pub branch_digest: [u8; DIGEST_BYTES],
    /// Ordered entries on this branch starting at `proof.entry_a` or `proof.entry_b`.
    pub entries: Vec<BranchEntryDigest>,
}

impl BranchSummary {
    /// Validate internal consistency and recompute `branch_digest` against
    /// `(journal_id, proof_digest)`.
    pub fn validate(
        &self,
        journal_id: &JournalId,
        proof_digest: &[u8; DIGEST_BYTES],
    ) -> Result<(), ReconcileError> {
        if self.entries.is_empty() || self.entries.len() > MAX_INSPECTED_BRANCH_ENTRIES {
            return Err(ReconcileError::InvalidField {
                field: "branch_summary.entries",
                detail: format!("branch entry count must be 1..={MAX_INSPECTED_BRANCH_ENTRIES}"),
            });
        }
        if self.entry_count != self.entries.len() as u64 {
            return Err(ReconcileError::InvalidField {
                field: "branch_summary.entry_count",
                detail: "entry_count does not match entries.len()".to_owned(),
            });
        }
        check_raw_blake3_id(&self.head_entry_id, "branch_summary.head_entry_id")?;
        let mut seen = BTreeSet::new();
        let mut max_seq = 0u64;
        for entry in &self.entries {
            entry.validate()?;
            if !seen.insert(*entry.entry_id.content_id().digest()) {
                return Err(ReconcileError::InvalidField {
                    field: "branch_summary.entries",
                    detail: "duplicate entry ID within branch".to_owned(),
                });
            }
            if entry.seq > max_seq {
                max_seq = entry.seq;
            }
        }
        if let Some(last) = self.entries.last()
            && self.head_entry_id != last.entry_id
        {
            return Err(ReconcileError::InvalidField {
                field: "branch_summary.head_entry_id",
                detail: "head_entry_id must match last entry in branch".to_owned(),
            });
        }
        if self.head_seq != max_seq {
            return Err(ReconcileError::InvalidField {
                field: "branch_summary.head_seq",
                detail: "head_seq must match maximum seq in branch".to_owned(),
            });
        }
        let expected_digest =
            compute_branch_digest(journal_id, proof_digest, self.selector, &self.entries)?;
        if self.branch_digest != expected_digest {
            return Err(ReconcileError::BranchMismatch {
                detail: "branch_digest disagrees with recomputed branch entries".to_owned(),
            });
        }
        Ok(())
    }
}

/// Aggregate summary of entries, blobs, logical graphs, and signers affected by a fork.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AffectedGraphSummary {
    /// Total count of diverging entries across both branches (`branch_a + branch_b`).
    pub total_diverging_entries: u64,
    /// Number of entries on Branch A.
    pub branch_a_entry_count: u64,
    /// Number of entries on Branch B.
    pub branch_b_entry_count: u64,
    /// Distinct payload digests observed across both branches.
    pub distinct_payload_digests: u64,
    /// Sorted unique `id.blob/v1` envelope IDs referenced by diverging entries.
    pub affected_blob_refs: Vec<EnvelopeId>,
    /// Sorted unique logical graphs referenced by diverging entry envelopes.
    pub affected_graphs: Vec<LogicalGraphId>,
    /// Sorted unique Ed25519 signer keys across both branches.
    pub affected_signers: BTreeSet<[u8; 32]>,
}

impl AffectedGraphSummary {
    /// Validate summary counts, strict ascending ordering, profiles, and torsion-free signer keys.
    pub fn validate(&self) -> Result<(), ReconcileError> {
        let sum = self
            .branch_a_entry_count
            .checked_add(self.branch_b_entry_count)
            .ok_or_else(|| ReconcileError::InvalidField {
                field: "affected_summary.total_diverging_entries",
                detail: "entry count sum overflow".to_owned(),
            })?;
        if self.total_diverging_entries != sum {
            return Err(ReconcileError::InvalidField {
                field: "affected_summary.total_diverging_entries",
                detail: "total_diverging_entries must equal branch_a + branch_b".to_owned(),
            });
        }
        let mut prev_blob: Option<[u8; DIGEST_BYTES]> = None;
        for blob_id in &self.affected_blob_refs {
            check_raw_blake3_id(blob_id, "affected_summary.affected_blob_refs")?;
            let d = *blob_id.content_id().digest();
            if prev_blob.is_some_and(|p| d <= p) {
                return Err(ReconcileError::InvalidField {
                    field: "affected_summary.affected_blob_refs",
                    detail: "affected_blob_refs must be strictly sorted and unique".to_owned(),
                });
            }
            prev_blob = Some(d);
        }
        let mut prev_graph: Option<[u8; DIGEST_BYTES]> = None;
        for graph_id in &self.affected_graphs {
            let d = *graph_id.as_bytes();
            if prev_graph.is_some_and(|p| d <= p) {
                return Err(ReconcileError::InvalidField {
                    field: "affected_summary.affected_graphs",
                    detail: "affected_graphs must be strictly sorted and unique".to_owned(),
                });
            }
            prev_graph = Some(d);
        }
        for signer in &self.affected_signers {
            verify_reconcile_public_key(signer, "affected_summary.affected_signers")?;
        }
        Ok(())
    }
}

/// Deterministic inspection report over a [`JournalForkProof`] and its two
/// competing branches (`IDEA-0656`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForkInspectionReport {
    /// Wire schema version (must equal [`JOURNAL_RECONCILE_WIRE_VERSION`]).
    pub v: u64,
    /// Journal genesis identifier.
    pub journal_id: JournalId,
    /// Journal ordering mode (`StrictChain` or `CausalDag`).
    pub mode: JournalMode,
    /// Canonical fork proof (`entry_a < entry_b`).
    pub fork_proof: JournalForkProof,
    /// Recomputed [`fork_proof_digest`] of `fork_proof`.
    pub fork_proof_digest: [u8; DIGEST_BYTES],
    /// Equivocating writer public key (equals `fork_proof.signer`).
    pub equivocating_writer_key: [u8; 32],
    /// Sequence number of the shared common ancestor (`0` if fork at `seq == 1`).
    pub common_ancestor_seq: u64,
    /// Envelope ID of the shared common ancestor (`genesis.id` if `seq == 0`).
    pub common_ancestor_id: EnvelopeId,
    /// Summary of Branch A (rooted at `fork_proof.entry_a`).
    pub branch_a: BranchSummary,
    /// Summary of Branch B (rooted at `fork_proof.entry_b`).
    pub branch_b: BranchSummary,
    /// Side-by-side diff entries across both branches.
    pub diverging_diffs: Vec<SideBySideEntryDiff>,
    /// Affected blobs, graphs, and signers across both branches.
    pub affected_summary: AffectedGraphSummary,
}

impl ForkInspectionReport {
    /// Validate every cross-field invariant and recompute all digests.
    pub fn validate(&self) -> Result<(), ReconcileError> {
        if self.v != JOURNAL_RECONCILE_WIRE_VERSION {
            return Err(ReconcileError::UnsupportedVersion { found: self.v });
        }
        check_raw_blake3_id(&self.journal_id, "report.journal_id")?;
        check_raw_blake3_id(&self.common_ancestor_id, "report.common_ancestor_id")?;
        let computed_proof_digest = fork_proof_digest(&self.fork_proof)?;
        if self.fork_proof.journal_id != self.journal_id {
            return Err(ReconcileError::JournalMismatch {
                expected: self.journal_id,
                found: self.fork_proof.journal_id,
            });
        }
        if self.fork_proof_digest != computed_proof_digest {
            return Err(ReconcileError::ForkProofMismatch {
                detail: "report fork_proof_digest disagrees with fork_proof".to_owned(),
            });
        }
        if self.equivocating_writer_key != self.fork_proof.signer {
            return Err(ReconcileError::ForkProofMismatch {
                detail: "equivocating_writer_key disagrees with fork_proof.signer".to_owned(),
            });
        }
        if self.common_ancestor_seq >= self.fork_proof.seq {
            return Err(ReconcileError::InvalidField {
                field: "report.common_ancestor_seq",
                detail: format!(
                    "common_ancestor_seq {} must be strictly less than fork_proof.seq {}",
                    self.common_ancestor_seq, self.fork_proof.seq
                ),
            });
        }
        if self.mode == JournalMode::StrictChain
            && self.common_ancestor_seq != self.fork_proof.seq - 1
        {
            return Err(ReconcileError::InvalidField {
                field: "report.common_ancestor_seq",
                detail: format!(
                    "StrictChain common_ancestor_seq {} must equal fork_proof.seq - 1 ({})",
                    self.common_ancestor_seq,
                    self.fork_proof.seq - 1
                ),
            });
        }
        if (self.common_ancestor_seq == 0) != (self.common_ancestor_id == self.journal_id) {
            return Err(ReconcileError::InvalidField {
                field: "report.common_ancestor_id",
                detail: "common_ancestor_id must equal journal_id iff common_ancestor_seq == 0"
                    .to_owned(),
            });
        }
        if self.branch_a.selector != ForkBranchSelector::BranchA
            || self.branch_b.selector != ForkBranchSelector::BranchB
        {
            return Err(ReconcileError::BranchMismatch {
                detail: "branch_a and branch_b must carry BranchA and BranchB selectors".to_owned(),
            });
        }
        self.branch_a
            .validate(&self.journal_id, &self.fork_proof_digest)?;
        self.branch_b
            .validate(&self.journal_id, &self.fork_proof_digest)?;
        if self.branch_a.entries[0].entry_id != self.fork_proof.entry_a
            || self.branch_b.entries[0].entry_id != self.fork_proof.entry_b
            || self.branch_a.entries[0].seq != self.fork_proof.seq
            || self.branch_b.entries[0].seq != self.fork_proof.seq
            || self.branch_a.entries[0].signer_key != self.fork_proof.signer
            || self.branch_b.entries[0].signer_key != self.fork_proof.signer
        {
            return Err(ReconcileError::BranchMismatch {
                detail: "branch roots must match fork_proof entry IDs, seq, and signer".to_owned(),
            });
        }
        if self.mode == JournalMode::StrictChain {
            for branch in [&self.branch_a, &self.branch_b] {
                for entry in &branch.entries {
                    if entry.signer_key != self.fork_proof.signer {
                        return Err(ReconcileError::InvalidBranch {
                            branch: branch.selector.as_str(),
                            detail: format!(
                                "StrictChain branch entry at seq {} signer disagrees with fork_proof.signer",
                                entry.seq
                            ),
                        });
                    }
                }
                for pair in branch.entries.windows(2) {
                    if pair[0].seq.checked_add(1) != Some(pair[1].seq) {
                        return Err(ReconcileError::InvalidBranch {
                            branch: branch.selector.as_str(),
                            detail: format!(
                                "StrictChain branch entries must have contiguous seqs ({} -> {})",
                                pair[0].seq, pair[1].seq
                            ),
                        });
                    }
                }
            }
        }

        // Enforce strict disjointness across Branch A and Branch B entry IDs.
        let a_ids: BTreeSet<[u8; DIGEST_BYTES]> = self
            .branch_a
            .entries
            .iter()
            .map(|e| *e.entry_id.content_id().digest())
            .collect();
        for b_entry in &self.branch_b.entries {
            if a_ids.contains(b_entry.entry_id.content_id().digest()) {
                return Err(ReconcileError::OverlappingBranches {
                    entry_id: b_entry.entry_id,
                });
            }
        }

        let expected_diffs = self.branch_a.entries.len().max(self.branch_b.entries.len());
        if self.diverging_diffs.len() != expected_diffs {
            return Err(ReconcileError::InvalidField {
                field: "report.diverging_diffs",
                detail: "diverging_diffs length must equal max(branch_a.len(), branch_b.len())"
                    .to_owned(),
            });
        }
        for diff in &self.diverging_diffs {
            diff.validate()?;
        }
        self.affected_summary.validate()?;
        if self.affected_summary.branch_a_entry_count != self.branch_a.entry_count
            || self.affected_summary.branch_b_entry_count != self.branch_b.entry_count
        {
            return Err(ReconcileError::InvalidField {
                field: "report.affected_summary",
                detail: "affected_summary branch counts disagree with branch summaries".to_owned(),
            });
        }
        Ok(())
    }

    /// Borrow the [`BranchSummary`] selected by `selector`.
    #[must_use]
    pub const fn branch(&self, selector: ForkBranchSelector) -> &BranchSummary {
        match selector {
            ForkBranchSelector::BranchA => &self.branch_a,
            ForkBranchSelector::BranchB => &self.branch_b,
        }
    }

    /// Encode this validated report as closed canonical CBOR bytes.
    pub fn to_canonical_cbor(&self) -> Result<Vec<u8>, ReconcileError> {
        encode_fork_report_cbor(self)
    }

    /// Strictly decode and validate a [`ForkInspectionReport`] from canonical CBOR bytes.
    pub fn decode_canonical(bytes: &[u8]) -> Result<Self, ReconcileError> {
        decode_fork_report_cbor(bytes)
    }

    /// Compute the deterministic BLAKE3 digest over this report's canonical CBOR
    /// (`FORK_REPORT_DIGEST_DOMAIN`).
    pub fn report_digest(&self) -> Result<[u8; DIGEST_BYTES], ReconcileError> {
        let cbor = self.to_canonical_cbor()?;
        Ok(blake3_domain_digest(FORK_REPORT_DIGEST_DOMAIN, &cbor))
    }
}

/// Cryptographic fence revoking an equivocating writer key after `fenced_after_seq`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriterKeyFence {
    /// Journal genesis identifier.
    pub journal_id: JournalId,
    /// Domain-separated [`super::journal_scope_digest`] of the journal's scope.
    pub scope_digest: [u8; DIGEST_BYTES],
    /// Equivocating writer Ed25519 verifying key being fenced.
    pub fenced_writer_key: [u8; 32],
    /// Highest sequence number at which surviving entries by `fenced_writer_key`
    /// may remain committed (`max_surviving_seq_of_fenced_writer <= fenced_after_seq <= surviving_head_seq`).
    pub fenced_after_seq: u64,
}

impl WriterKeyFence {
    /// Validate intrinsic fence fields (`RawBlake3_256` journal ID, non-zero
    /// `scope_digest`, torsion-free `fenced_writer_key`).
    pub fn validate(&self) -> Result<(), ReconcileError> {
        check_raw_blake3_id(&self.journal_id, "writer_fence.journal_id")?;
        if self.scope_digest == [0u8; DIGEST_BYTES] {
            return Err(ReconcileError::InvalidWriterFence {
                detail: "scope_digest must be non-zero".to_owned(),
            });
        }
        verify_reconcile_public_key(&self.fenced_writer_key, "writer_fence.fenced_writer_key")?;
        Ok(())
    }

    pub(crate) fn to_value(&self) -> Result<Value, ReconcileError> {
        self.validate()?;
        Ok(cbor_map(vec![
            (
                "journal_id",
                Value::Bytes(self.journal_id.content_id().digest().to_vec()),
            ),
            ("scope_digest", Value::Bytes(self.scope_digest.to_vec())),
            (
                "fenced_writer_key",
                Value::Bytes(self.fenced_writer_key.to_vec()),
            ),
            ("fenced_after_seq", Value::UInt(self.fenced_after_seq)),
        ]))
    }

    pub(crate) fn from_value(value: Value) -> Result<Self, ReconcileError> {
        let mut fields = CborFields::from_value(value, WRITER_FENCE_KEYS)?;
        let journal_id = envelope_id_from_bytes(fields.req_bytes::<DIGEST_BYTES>("journal_id")?);
        let scope_digest = fields.req_bytes::<DIGEST_BYTES>("scope_digest")?;
        let fenced_writer_key = fields.req_bytes::<32>("fenced_writer_key")?;
        let fenced_after_seq = fields.req_u64("fenced_after_seq")?;
        fields.finish()?;
        let fence = Self {
            journal_id,
            scope_digest,
            fenced_writer_key,
            fenced_after_seq,
        };
        fence.validate()?;
        Ok(fence)
    }

    /// Encode this validated writer fence as closed canonical CBOR bytes.
    pub fn to_canonical_cbor(&self) -> Result<Vec<u8>, ReconcileError> {
        encode_canonical(&self.to_value()?).map_err(ReconcileError::Cbor)
    }

    /// Strictly decode and validate a [`WriterKeyFence`] from canonical CBOR bytes.
    pub fn decode_canonical(bytes: &[u8]) -> Result<Self, ReconcileError> {
        let value = crate::canonical_cbor::decode_canonical(bytes).map_err(ReconcileError::Cbor)?;
        Self::from_value(value)
    }
}

/// Non-destructive receipt committing the losing branch's entry IDs and digest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchivedBranchReceipt {
    /// Wire schema version (must equal [`JOURNAL_RECONCILE_WIRE_VERSION`]).
    pub v: u64,
    /// Journal genesis identifier.
    pub journal_id: JournalId,
    /// Digest of the canonical [`JournalForkProof`].
    pub fork_proof_digest: [u8; DIGEST_BYTES],
    /// Branch archived (must equal `surviving_branch.opposite()`).
    pub archived_branch: ForkBranchSelector,
    /// Ordered unique entry envelope IDs preserved from the archived branch.
    pub archived_entry_ids: Vec<EnvelopeId>,
    /// Canonical [`compute_branch_digest`] of the archived branch.
    pub archived_branch_digest: [u8; DIGEST_BYTES],
    /// Optional `id.blob/v1` archive envelope storing serialized losing-branch data.
    pub archive_blob_ref: Option<EnvelopeId>,
}

impl ArchivedBranchReceipt {
    /// Validate intrinsic receipt invariants (non-empty unique entry IDs, profiles).
    pub fn validate(&self) -> Result<(), ReconcileError> {
        if self.v != JOURNAL_RECONCILE_WIRE_VERSION {
            return Err(ReconcileError::UnsupportedVersion { found: self.v });
        }
        check_raw_blake3_id(&self.journal_id, "archived_branch_receipt.journal_id")?;
        if self.archived_entry_ids.is_empty()
            || self.archived_entry_ids.len() > MAX_INSPECTED_BRANCH_ENTRIES
        {
            return Err(ReconcileError::ReintegrationMismatch {
                detail: format!(
                    "archived_entry_ids count must be 1..={MAX_INSPECTED_BRANCH_ENTRIES}"
                ),
            });
        }
        let mut seen = BTreeSet::new();
        for id in &self.archived_entry_ids {
            check_raw_blake3_id(id, "archived_branch_receipt.archived_entry_ids")?;
            if !seen.insert(*id.content_id().digest()) {
                return Err(ReconcileError::ReintegrationMismatch {
                    detail: "duplicate entry ID in archived_entry_ids".to_owned(),
                });
            }
        }
        if let Some(blob_ref) = &self.archive_blob_ref {
            check_raw_blake3_id(blob_ref, "archived_branch_receipt.archive_blob_ref")?;
        }
        Ok(())
    }

    pub(crate) fn to_value(&self) -> Result<Value, ReconcileError> {
        self.validate()?;
        let mut entries = vec![
            ("v", Value::UInt(self.v)),
            (
                "journal_id",
                Value::Bytes(self.journal_id.content_id().digest().to_vec()),
            ),
            (
                "fork_proof_digest",
                Value::Bytes(self.fork_proof_digest.to_vec()),
            ),
            (
                "archived_branch",
                Value::Text(self.archived_branch.as_str().to_owned()),
            ),
            (
                "archived_entry_ids",
                Value::Array(
                    self.archived_entry_ids
                        .iter()
                        .map(|id| Value::Bytes(id.content_id().digest().to_vec()))
                        .collect(),
                ),
            ),
            (
                "archived_branch_digest",
                Value::Bytes(self.archived_branch_digest.to_vec()),
            ),
        ];
        if let Some(blob_ref) = self.archive_blob_ref {
            entries.push((
                "archive_blob_ref",
                Value::Bytes(blob_ref.content_id().digest().to_vec()),
            ));
        }
        Ok(cbor_map(entries))
    }

    pub(crate) fn from_value(value: Value) -> Result<Self, ReconcileError> {
        let mut fields = CborFields::from_value(value, ARCHIVED_RECEIPT_KEYS)?;
        let v = fields.req_u64("v")?;
        if v != JOURNAL_RECONCILE_WIRE_VERSION {
            return Err(ReconcileError::UnsupportedVersion { found: v });
        }
        let journal_id = envelope_id_from_bytes(fields.req_bytes::<DIGEST_BYTES>("journal_id")?);
        let proof_digest = fields.req_bytes::<DIGEST_BYTES>("fork_proof_digest")?;
        let archived_branch = ForkBranchSelector::parse(&fields.req_text("archived_branch")?)?;
        let raw_ids = fields.req_array("archived_entry_ids")?;
        let archived_branch_digest = fields.req_bytes::<DIGEST_BYTES>("archived_branch_digest")?;
        let archive_blob_ref = fields
            .opt_bytes::<DIGEST_BYTES>("archive_blob_ref")?
            .map(envelope_id_from_bytes);
        fields.finish()?;

        let mut archived_entry_ids = Vec::with_capacity(raw_ids.len());
        for item in raw_ids {
            let Value::Bytes(bytes) = item else {
                return Err(ReconcileError::InvalidField {
                    field: "archived_entry_ids",
                    detail: "expected 32-byte envelope ID".to_owned(),
                });
            };
            let len = bytes.len();
            let arr: [u8; DIGEST_BYTES] =
                bytes
                    .try_into()
                    .map_err(|_err| ReconcileError::InvalidField {
                        field: "archived_entry_ids",
                        detail: format!("expected {DIGEST_BYTES} bytes, got {len}"),
                    })?;
            archived_entry_ids.push(envelope_id_from_bytes(arr));
        }
        let receipt = Self {
            v,
            journal_id,
            fork_proof_digest: proof_digest,
            archived_branch,
            archived_entry_ids,
            archived_branch_digest,
            archive_blob_ref,
        };
        receipt.validate()?;
        Ok(receipt)
    }

    /// Encode this validated receipt as closed canonical CBOR bytes.
    pub fn to_canonical_cbor(&self) -> Result<Vec<u8>, ReconcileError> {
        encode_canonical(&self.to_value()?).map_err(ReconcileError::Cbor)
    }

    /// Strictly decode and validate an [`ArchivedBranchReceipt`] from canonical CBOR bytes.
    pub fn decode_canonical(bytes: &[u8]) -> Result<Self, ReconcileError> {
        let value = crate::canonical_cbor::decode_canonical(bytes).map_err(ReconcileError::Cbor)?;
        Self::from_value(value)
    }

    /// Compute the deterministic BLAKE3 receipt digest (`ARCHIVED_BRANCH_RECEIPT_DIGEST_DOMAIN`).
    pub fn receipt_digest(&self) -> Result<[u8; DIGEST_BYTES], ReconcileError> {
        let cbor = self.to_canonical_cbor()?;
        Ok(blake3_domain_digest(
            ARCHIVED_BRANCH_RECEIPT_DIGEST_DOMAIN,
            &cbor,
        ))
    }
}

/// Explicit non-LWW disposition for one archived losing-branch entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReintegrationAction {
    /// Replay the archived entry's payload as a new successor entry at
    /// `surviving_head_seq + target_seq_offset`.
    ReplayAsSuccessor {
        /// Archived losing-branch entry ID being replayed.
        source_entry_id: EnvelopeId,
        /// Payload digest of the archived entry being replayed.
        source_payload_digest: [u8; DIGEST_BYTES],
        /// Contiguous 1-based offset (`1..=R`) after `surviving_head_seq`.
        target_seq_offset: u64,
    },
    /// Retain the entry strictly in the archive without replaying into active head.
    ArchiveOnly {
        /// Archived losing-branch entry ID.
        source_entry_id: EnvelopeId,
        /// Bounded operator rationale (`1..=256` UTF-8 bytes).
        rationale: String,
    },
    /// Replace the archived entry's effect with a manually merged payload.
    SupersedeWithManualPayload {
        /// Archived losing-branch entry ID.
        source_entry_id: EnvelopeId,
        /// Digest of the replacement manual payload.
        replacement_payload_digest: [u8; DIGEST_BYTES],
        /// Bounded operator rationale (`1..=256` UTF-8 bytes).
        rationale: String,
    },
}

impl ReintegrationAction {
    /// Return the archived `source_entry_id` handled by this step.
    #[must_use]
    pub const fn source_entry_id(&self) -> EnvelopeId {
        match self {
            Self::ReplayAsSuccessor {
                source_entry_id, ..
            }
            | Self::ArchiveOnly {
                source_entry_id, ..
            }
            | Self::SupersedeWithManualPayload {
                source_entry_id, ..
            } => *source_entry_id,
        }
    }

    /// Validate step fields.
    pub fn validate(&self) -> Result<(), ReconcileError> {
        match self {
            Self::ReplayAsSuccessor {
                source_entry_id,
                target_seq_offset,
                ..
            } => {
                check_raw_blake3_id(source_entry_id, "reintegration_step.source_entry_id")?;
                if *target_seq_offset == 0 {
                    return Err(ReconcileError::ReintegrationMismatch {
                        detail: "target_seq_offset must be >= 1".to_owned(),
                    });
                }
            }
            Self::ArchiveOnly {
                source_entry_id,
                rationale,
            }
            | Self::SupersedeWithManualPayload {
                source_entry_id,
                rationale,
                ..
            } => {
                check_raw_blake3_id(source_entry_id, "reintegration_step.source_entry_id")?;
                check_bounded_label(
                    rationale,
                    "reintegration_step.rationale",
                    MAX_RECONCILE_REASON_BYTES,
                )?;
            }
        }
        Ok(())
    }

    pub(crate) fn to_value(&self) -> Result<Value, ReconcileError> {
        self.validate()?;
        let val = match self {
            Self::ReplayAsSuccessor {
                source_entry_id,
                source_payload_digest,
                target_seq_offset,
            } => cbor_map(vec![
                ("kind", Value::Text("replay_as_successor".to_owned())),
                (
                    "source_entry_id",
                    Value::Bytes(source_entry_id.content_id().digest().to_vec()),
                ),
                (
                    "source_payload_digest",
                    Value::Bytes(source_payload_digest.to_vec()),
                ),
                ("target_seq_offset", Value::UInt(*target_seq_offset)),
            ]),
            Self::ArchiveOnly {
                source_entry_id,
                rationale,
            } => cbor_map(vec![
                ("kind", Value::Text("archive_only".to_owned())),
                (
                    "source_entry_id",
                    Value::Bytes(source_entry_id.content_id().digest().to_vec()),
                ),
                ("rationale", Value::Text(rationale.clone())),
            ]),
            Self::SupersedeWithManualPayload {
                source_entry_id,
                replacement_payload_digest,
                rationale,
            } => cbor_map(vec![
                (
                    "kind",
                    Value::Text("supersede_with_manual_payload".to_owned()),
                ),
                (
                    "source_entry_id",
                    Value::Bytes(source_entry_id.content_id().digest().to_vec()),
                ),
                (
                    "replacement_payload_digest",
                    Value::Bytes(replacement_payload_digest.to_vec()),
                ),
                ("rationale", Value::Text(rationale.clone())),
            ]),
        };
        Ok(val)
    }

    pub(crate) fn from_value(value: Value) -> Result<Self, ReconcileError> {
        let mut fields = CborFields::from_value(
            value,
            &[
                "kind",
                "source_entry_id",
                "source_payload_digest",
                "target_seq_offset",
                "replacement_payload_digest",
                "rationale",
            ],
        )?;
        let kind = fields.req_text("kind")?;
        let source_entry_id =
            envelope_id_from_bytes(fields.req_bytes::<DIGEST_BYTES>("source_entry_id")?);
        let step = match kind.as_str() {
            "replay_as_successor" => {
                let source_payload_digest =
                    fields.req_bytes::<DIGEST_BYTES>("source_payload_digest")?;
                let target_seq_offset = fields.req_u64("target_seq_offset")?;
                Self::ReplayAsSuccessor {
                    source_entry_id,
                    source_payload_digest,
                    target_seq_offset,
                }
            }
            "archive_only" => {
                let rationale = fields.req_text("rationale")?;
                Self::ArchiveOnly {
                    source_entry_id,
                    rationale,
                }
            }
            "supersede_with_manual_payload" => {
                let replacement_payload_digest =
                    fields.req_bytes::<DIGEST_BYTES>("replacement_payload_digest")?;
                let rationale = fields.req_text("rationale")?;
                Self::SupersedeWithManualPayload {
                    source_entry_id,
                    replacement_payload_digest,
                    rationale,
                }
            }
            other => {
                return Err(ReconcileError::InvalidField {
                    field: "reintegration_step.kind",
                    detail: format!("unknown reintegration action `{other}`"),
                });
            }
        };
        fields.finish()?;
        step.validate()?;
        Ok(step)
    }
}

/// Bijective, non-LWW disposition plan covering 100% of archived losing-branch entries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchReintegrationPlan {
    /// Wire schema version (must equal [`JOURNAL_RECONCILE_WIRE_VERSION`]).
    pub v: u64,
    /// Journal genesis identifier.
    pub journal_id: JournalId,
    /// Digest of the canonical [`JournalForkProof`].
    pub fork_proof_digest: [u8; DIGEST_BYTES],
    /// Digest of the archived losing branch (`ArchivedBranchReceipt::archived_branch_digest`).
    pub archived_branch_digest: [u8; DIGEST_BYTES],
    /// Explicit 1-to-1 disposition steps (zero silent drops, zero duplicates).
    pub steps: Vec<ReintegrationAction>,
}

impl BranchReintegrationPlan {
    /// Validate intrinsic plan invariants (non-empty, unique `source_entry_id`s,
    /// contiguous `1..=R` `target_seq_offset`s for `ReplayAsSuccessor` steps).
    pub fn validate(&self) -> Result<(), ReconcileError> {
        if self.v != JOURNAL_RECONCILE_WIRE_VERSION {
            return Err(ReconcileError::UnsupportedVersion { found: self.v });
        }
        check_raw_blake3_id(&self.journal_id, "reintegration_plan.journal_id")?;
        if self.steps.is_empty() || self.steps.len() > MAX_INSPECTED_BRANCH_ENTRIES {
            return Err(ReconcileError::ReintegrationMismatch {
                detail: format!(
                    "reintegration_plan.steps count must be 1..={MAX_INSPECTED_BRANCH_ENTRIES}"
                ),
            });
        }
        let mut seen_sources = BTreeSet::new();
        let mut replay_offsets = BTreeSet::new();
        for step in &self.steps {
            step.validate()?;
            let src = *step.source_entry_id().content_id().digest();
            if !seen_sources.insert(src) {
                return Err(ReconcileError::ReintegrationMismatch {
                    detail: "duplicate source_entry_id in reintegration_plan".to_owned(),
                });
            }
            if let ReintegrationAction::ReplayAsSuccessor {
                target_seq_offset, ..
            } = step
                && !replay_offsets.insert(*target_seq_offset)
            {
                return Err(ReconcileError::ReintegrationMismatch {
                    detail: format!("duplicate target_seq_offset {target_seq_offset}"),
                });
            }
        }
        for (idx, offset) in replay_offsets.iter().copied().enumerate() {
            let expected = (idx as u64) + 1;
            if offset != expected {
                return Err(ReconcileError::ReintegrationMismatch {
                    detail: format!(
                        "replay target_seq_offset must be contiguous 1..=R (expected {expected}, found {offset})"
                    ),
                });
            }
        }
        Ok(())
    }

    /// Enforce an exact 1-to-1 bijection between `self.steps` and `archived_entry_ids`
    /// (zero omitted entries, zero duplicates, zero extraneous IDs).
    pub fn validate_bijection(
        &self,
        archived_entry_ids: &[EnvelopeId],
    ) -> Result<(), ReconcileError> {
        self.validate()?;
        let expected: BTreeSet<[u8; DIGEST_BYTES]> = archived_entry_ids
            .iter()
            .map(|id| *id.content_id().digest())
            .collect();
        let covered: BTreeSet<[u8; DIGEST_BYTES]> = self
            .steps
            .iter()
            .map(|s| *s.source_entry_id().content_id().digest())
            .collect();
        if expected.len() != archived_entry_ids.len() {
            return Err(ReconcileError::ReintegrationMismatch {
                detail: "archived_entry_ids contains duplicate entries".to_owned(),
            });
        }
        if covered != expected {
            return Err(ReconcileError::ReintegrationMismatch {
                detail: format!(
                    "reintegration_plan must bijectively cover all {} archived entries (covered {})",
                    expected.len(),
                    covered.len()
                ),
            });
        }
        Ok(())
    }

    /// Count how many steps replay archived entries as new successors.
    #[must_use]
    pub fn replay_count(&self) -> usize {
        self.steps
            .iter()
            .filter(|s| matches!(s, ReintegrationAction::ReplayAsSuccessor { .. }))
            .count()
    }

    pub(crate) fn to_value(&self) -> Result<Value, ReconcileError> {
        self.validate()?;
        let mut encoded_steps = Vec::with_capacity(self.steps.len());
        for step in &self.steps {
            encoded_steps.push(step.to_value()?);
        }
        Ok(cbor_map(vec![
            ("v", Value::UInt(self.v)),
            (
                "journal_id",
                Value::Bytes(self.journal_id.content_id().digest().to_vec()),
            ),
            (
                "fork_proof_digest",
                Value::Bytes(self.fork_proof_digest.to_vec()),
            ),
            (
                "archived_branch_digest",
                Value::Bytes(self.archived_branch_digest.to_vec()),
            ),
            ("steps", Value::Array(encoded_steps)),
        ]))
    }

    pub(crate) fn from_value(value: Value) -> Result<Self, ReconcileError> {
        let mut fields = CborFields::from_value(value, REINTEGRATION_PLAN_KEYS)?;
        let v = fields.req_u64("v")?;
        if v != JOURNAL_RECONCILE_WIRE_VERSION {
            return Err(ReconcileError::UnsupportedVersion { found: v });
        }
        let journal_id = envelope_id_from_bytes(fields.req_bytes::<DIGEST_BYTES>("journal_id")?);
        let proof_digest = fields.req_bytes::<DIGEST_BYTES>("fork_proof_digest")?;
        let archived_branch_digest = fields.req_bytes::<DIGEST_BYTES>("archived_branch_digest")?;
        let raw_steps = fields.req_array("steps")?;
        fields.finish()?;
        let mut steps = Vec::with_capacity(raw_steps.len());
        for item in raw_steps {
            steps.push(ReintegrationAction::from_value(item)?);
        }
        let plan = Self {
            v,
            journal_id,
            fork_proof_digest: proof_digest,
            archived_branch_digest,
            steps,
        };
        plan.validate()?;
        Ok(plan)
    }

    /// Encode this validated plan as closed canonical CBOR bytes.
    pub fn to_canonical_cbor(&self) -> Result<Vec<u8>, ReconcileError> {
        encode_canonical(&self.to_value()?).map_err(ReconcileError::Cbor)
    }

    /// Strictly decode and validate a [`BranchReintegrationPlan`] from canonical CBOR bytes.
    pub fn decode_canonical(bytes: &[u8]) -> Result<Self, ReconcileError> {
        let value = crate::canonical_cbor::decode_canonical(bytes).map_err(ReconcileError::Cbor)?;
        Self::from_value(value)
    }

    /// Compute the deterministic BLAKE3 plan digest (`REINTEGRATION_PLAN_DIGEST_DOMAIN`).
    pub fn plan_digest(&self) -> Result<[u8; DIGEST_BYTES], ReconcileError> {
        let cbor = self.to_canonical_cbor()?;
        Ok(blake3_domain_digest(
            REINTEGRATION_PLAN_DIGEST_DOMAIN,
            &cbor,
        ))
    }
}

/// Unsigned payload of a quorum-signed [`JournalForkResolution`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalForkResolutionPayload {
    /// Wire schema version (must equal [`JOURNAL_RECONCILE_WIRE_VERSION`]).
    pub v: u64,
    /// Non-zero 16-byte uniqueness nonce preventing replay of stale resolutions.
    pub resolution_nonce: [u8; 16],
    /// Journal genesis identifier.
    pub journal_id: JournalId,
    /// Canonical [`fork_proof_digest`] of the resolved [`JournalForkProof`].
    pub fork_proof_digest: [u8; DIGEST_BYTES],
    /// Sequence number of the shared common ancestor.
    pub common_ancestor_seq: u64,
    /// Envelope ID of the shared common ancestor.
    pub common_ancestor_id: EnvelopeId,
    /// Branch selected to survive.
    pub surviving_branch: ForkBranchSelector,
    /// Head sequence number of the surviving branch (`>= fork_proof.seq`).
    pub surviving_head_seq: u64,
    /// Head entry envelope ID of the surviving branch.
    pub surviving_head_id: EnvelopeId,
    /// Recomputed `CHAIN_ACC_DOMAIN` accumulator hash at `surviving_head_id`.
    pub surviving_head_chain_acc_hash: [u8; DIGEST_BYTES],
    /// Canonical [`compute_branch_digest`] of the surviving branch.
    pub surviving_branch_digest: [u8; DIGEST_BYTES],
    /// Non-destructive receipt committing the archived opposite branch.
    pub archived_branch_receipt: ArchivedBranchReceipt,
    /// Cryptographic fence revoking the equivocating writer key.
    pub writer_fence: WriterKeyFence,
    /// Optional replacement writer set at a strictly higher epoch excluding the fenced key.
    pub replacement_writer_set: Option<WriterSetSpec>,
    /// Optional explicit bijective reintegration plan for archived losing-branch entries.
    pub reintegration_plan: Option<BranchReintegrationPlan>,
    /// Bounded non-blank control-free human rationale (`1..=256` UTF-8 bytes).
    pub reason: String,
}

impl JournalForkResolutionPayload {
    /// Validate all intrinsic cross-field payload invariants (independent of
    /// inspection report and approval signatures).
    pub fn validate(&self) -> Result<(), ReconcileError> {
        if self.v != JOURNAL_RECONCILE_WIRE_VERSION {
            return Err(ReconcileError::UnsupportedVersion { found: self.v });
        }
        if self.resolution_nonce == [0u8; 16] {
            return Err(ReconcileError::InvalidField {
                field: "resolution_nonce",
                detail: "resolution_nonce must be non-zero".to_owned(),
            });
        }
        check_raw_blake3_id(&self.journal_id, "resolution.journal_id")?;
        check_raw_blake3_id(&self.common_ancestor_id, "resolution.common_ancestor_id")?;
        check_raw_blake3_id(&self.surviving_head_id, "resolution.surviving_head_id")?;
        if self.surviving_head_seq <= self.common_ancestor_seq {
            return Err(ReconcileError::InvalidField {
                field: "surviving_head_seq",
                detail: "surviving_head_seq must be strictly greater than common_ancestor_seq"
                    .to_owned(),
            });
        }

        self.archived_branch_receipt.validate()?;
        if self.archived_branch_receipt.journal_id != self.journal_id {
            return Err(ReconcileError::JournalMismatch {
                expected: self.journal_id,
                found: self.archived_branch_receipt.journal_id,
            });
        }
        if self.archived_branch_receipt.fork_proof_digest != self.fork_proof_digest {
            return Err(ReconcileError::ForkProofMismatch {
                detail: "archived_branch_receipt.fork_proof_digest disagrees with resolution"
                    .to_owned(),
            });
        }
        if self.archived_branch_receipt.archived_branch != self.surviving_branch.opposite() {
            return Err(ReconcileError::BranchMismatch {
                detail: "archived_branch must be the opposite of surviving_branch".to_owned(),
            });
        }

        self.writer_fence.validate()?;
        if self.writer_fence.journal_id != self.journal_id {
            return Err(ReconcileError::InvalidWriterFence {
                detail: "writer_fence.journal_id disagrees with resolution.journal_id".to_owned(),
            });
        }
        if self.writer_fence.fenced_after_seq < self.common_ancestor_seq
            || self.writer_fence.fenced_after_seq > self.surviving_head_seq
        {
            return Err(ReconcileError::InvalidWriterFence {
                detail: format!(
                    "fenced_after_seq {} must lie in common_ancestor_seq..=surviving_head_seq ({}..={})",
                    self.writer_fence.fenced_after_seq,
                    self.common_ancestor_seq,
                    self.surviving_head_seq
                ),
            });
        }

        if let Some(ws) = &self.replacement_writer_set {
            validate_writer_set_intrinsic(ws, "replacement_writer_set")?;
            if ws.contains(&self.writer_fence.fenced_writer_key) {
                return Err(ReconcileError::FencedKeyStillAuthorized {
                    detail: "replacement_writer_set must not contain fenced_writer_key".to_owned(),
                });
            }
        }

        if let Some(plan) = &self.reintegration_plan {
            plan.validate()?;
            if plan.journal_id != self.journal_id {
                return Err(ReconcileError::JournalMismatch {
                    expected: self.journal_id,
                    found: plan.journal_id,
                });
            }
            if plan.fork_proof_digest != self.fork_proof_digest {
                return Err(ReconcileError::ForkProofMismatch {
                    detail: "reintegration_plan.fork_proof_digest disagrees with resolution"
                        .to_owned(),
                });
            }
            if plan.archived_branch_digest != self.archived_branch_receipt.archived_branch_digest {
                return Err(ReconcileError::ReintegrationMismatch {
                    detail: "reintegration_plan.archived_branch_digest disagrees with receipt"
                        .to_owned(),
                });
            }
            plan.validate_bijection(&self.archived_branch_receipt.archived_entry_ids)?;
            if self
                .surviving_head_seq
                .checked_add(plan.replay_count() as u64)
                .is_none()
            {
                return Err(ReconcileError::ReintegrationMismatch {
                    detail: "surviving_head_seq + replay_count overflows u64::MAX".to_owned(),
                });
            }
        }

        check_bounded_label(&self.reason, "reason", MAX_RECONCILE_REASON_BYTES)?;
        Ok(())
    }

    pub(crate) fn to_value(&self) -> Result<Value, ReconcileError> {
        self.validate()?;
        let mut entries = vec![
            ("v", Value::UInt(self.v)),
            (
                "resolution_nonce",
                Value::Bytes(self.resolution_nonce.to_vec()),
            ),
            (
                "journal_id",
                Value::Bytes(self.journal_id.content_id().digest().to_vec()),
            ),
            (
                "fork_proof_digest",
                Value::Bytes(self.fork_proof_digest.to_vec()),
            ),
            ("common_ancestor_seq", Value::UInt(self.common_ancestor_seq)),
            (
                "common_ancestor_id",
                Value::Bytes(self.common_ancestor_id.content_id().digest().to_vec()),
            ),
            (
                "surviving_branch",
                Value::Text(self.surviving_branch.as_str().to_owned()),
            ),
            ("surviving_head_seq", Value::UInt(self.surviving_head_seq)),
            (
                "surviving_head_id",
                Value::Bytes(self.surviving_head_id.content_id().digest().to_vec()),
            ),
            (
                "surviving_head_chain_acc_hash",
                Value::Bytes(self.surviving_head_chain_acc_hash.to_vec()),
            ),
            (
                "surviving_branch_digest",
                Value::Bytes(self.surviving_branch_digest.to_vec()),
            ),
            (
                "archived_branch_receipt",
                self.archived_branch_receipt.to_value()?,
            ),
            ("writer_fence", self.writer_fence.to_value()?),
            ("reason", Value::Text(self.reason.clone())),
        ];
        if let Some(ws) = &self.replacement_writer_set {
            entries.push(("replacement_writer_set", writer_set_to_cbor(ws)?));
        }
        if let Some(plan) = &self.reintegration_plan {
            entries.push(("reintegration_plan", plan.to_value()?));
        }
        Ok(cbor_map(entries))
    }

    pub(crate) fn from_value(value: Value) -> Result<Self, ReconcileError> {
        let mut fields = CborFields::from_value(value, RESOLUTION_PAYLOAD_KEYS)?;
        let v = fields.req_u64("v")?;
        if v != JOURNAL_RECONCILE_WIRE_VERSION {
            return Err(ReconcileError::UnsupportedVersion { found: v });
        }
        let resolution_nonce = fields.req_bytes::<16>("resolution_nonce")?;
        let journal_id = envelope_id_from_bytes(fields.req_bytes::<DIGEST_BYTES>("journal_id")?);
        let proof_digest = fields.req_bytes::<DIGEST_BYTES>("fork_proof_digest")?;
        let common_ancestor_seq = fields.req_u64("common_ancestor_seq")?;
        let common_ancestor_id =
            envelope_id_from_bytes(fields.req_bytes::<DIGEST_BYTES>("common_ancestor_id")?);
        let surviving_branch = ForkBranchSelector::parse(&fields.req_text("surviving_branch")?)?;
        let surviving_head_seq = fields.req_u64("surviving_head_seq")?;
        let surviving_head_id =
            envelope_id_from_bytes(fields.req_bytes::<DIGEST_BYTES>("surviving_head_id")?);
        let surviving_head_chain_acc_hash =
            fields.req_bytes::<DIGEST_BYTES>("surviving_head_chain_acc_hash")?;
        let surviving_branch_digest =
            fields.req_bytes::<DIGEST_BYTES>("surviving_branch_digest")?;
        let archived_branch_receipt =
            ArchivedBranchReceipt::from_value(fields.req_value("archived_branch_receipt")?)?;
        let writer_fence = WriterKeyFence::from_value(fields.req_value("writer_fence")?)?;
        let replacement_writer_set = fields
            .opt_value("replacement_writer_set")?
            .map(|val| writer_set_from_cbor(val, "replacement_writer_set"))
            .transpose()?;
        let reintegration_plan = fields
            .opt_value("reintegration_plan")?
            .map(BranchReintegrationPlan::from_value)
            .transpose()?;
        let reason = fields.req_text("reason")?;
        fields.finish()?;

        let payload = Self {
            v,
            resolution_nonce,
            journal_id,
            fork_proof_digest: proof_digest,
            common_ancestor_seq,
            common_ancestor_id,
            surviving_branch,
            surviving_head_seq,
            surviving_head_id,
            surviving_head_chain_acc_hash,
            surviving_branch_digest,
            archived_branch_receipt,
            writer_fence,
            replacement_writer_set,
            reintegration_plan,
            reason,
        };
        payload.validate()?;
        Ok(payload)
    }

    /// Encode this validated payload as closed canonical CBOR bytes.
    pub fn to_canonical_cbor(&self) -> Result<Vec<u8>, ReconcileError> {
        encode_canonical(&self.to_value()?).map_err(ReconcileError::Cbor)
    }

    /// Strictly decode and validate a [`JournalForkResolutionPayload`] from canonical CBOR bytes.
    pub fn decode_canonical(bytes: &[u8]) -> Result<Self, ReconcileError> {
        let value = crate::canonical_cbor::decode_canonical(bytes).map_err(ReconcileError::Cbor)?;
        Self::from_value(value)
    }
}

/// Quorum-signed fork resolution unfreezing a [`super::journal::JournalStatus::Forked`]
/// journal (`IDEA-0656`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalForkResolution {
    /// Resolution payload committing surviving branch, archive receipt, and writer fence.
    pub payload: JournalForkResolutionPayload,
    /// Operator/quorum approval signatures sorted strictly ascending by key.
    pub approvals: Vec<ResolutionApproval>,
}

impl JournalForkResolution {
    /// Sign a [`JournalForkResolutionPayload`] with `approver_keys` under `policy`
    /// and immediately self-verify (`#6487`).
    pub fn sign(
        payload: JournalForkResolutionPayload,
        approver_keys: &[&SigningKey],
        policy: &ForkResolutionPolicy,
    ) -> Result<Self, ReconcileError> {
        payload.validate()?;
        let payload_cbor = payload.to_canonical_cbor()?;
        let approvals = sign_resolution_approvals(&payload_cbor, approver_keys)?;
        let resolution = Self { payload, approvals };
        resolution.verify_signatures(policy)?;
        Ok(resolution)
    }

    /// Strictly verify payload invariants and approval signatures against `policy`.
    pub fn verify_signatures(
        &self,
        policy: &ForkResolutionPolicy,
    ) -> Result<BTreeSet<[u8; 32]>, ReconcileError> {
        self.payload.validate()?;
        let payload_cbor = self.payload.to_canonical_cbor()?;
        verify_resolution_approvals(
            policy,
            &self.payload.writer_fence.fenced_writer_key,
            &payload_cbor,
            &self.approvals,
        )
    }

    /// Encode this signed resolution as closed canonical CBOR bytes.
    pub fn to_canonical_cbor(&self) -> Result<Vec<u8>, ReconcileError> {
        let payload_val = self.payload.to_value()?;
        let approvals_val = approvals_to_cbor(&self.approvals)?;
        encode_cbor_map(vec![("payload", payload_val), ("approvals", approvals_val)])
    }

    /// Strictly decode a [`JournalForkResolution`] from closed canonical CBOR bytes.
    ///
    /// Structural validation runs on decode; callers must call
    /// [`super::verify_fork_resolution`] before trusting.
    pub fn decode_canonical(bytes: &[u8]) -> Result<Self, ReconcileError> {
        let mut fields = CborFields::decode_closed(bytes, RESOLUTION_KEYS)?;
        let payload = JournalForkResolutionPayload::from_value(fields.req_value("payload")?)?;
        let approvals = approvals_from_cbor(fields.req_array("approvals")?)?;
        fields.finish()?;
        Ok(Self { payload, approvals })
    }

    /// Compute the deterministic [`ForkResolutionId`] (`FORK_RESOLUTION_ID_DIGEST_DOMAIN`).
    pub fn resolution_id(&self) -> Result<ForkResolutionId, ReconcileError> {
        let cbor = self.to_canonical_cbor()?;
        Ok(ForkResolutionId::new(blake3_domain_digest(
            FORK_RESOLUTION_ID_DIGEST_DOMAIN,
            &cbor,
        )))
    }
}
