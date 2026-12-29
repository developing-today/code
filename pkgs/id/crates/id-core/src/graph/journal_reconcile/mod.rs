//! Operator-facing fork-proof inspection, writer-key fencing, non-destructive
//! branch archiving/reintegration, and signed fork reconciliation for
//! `id.journal/v1` (`IDEA-0656`).
//!
//! This module extends [`super::journal`] without mutating it and remains
//! unconditionally available under `--no-default-features`:
//!
//! - **Deterministic fork inspection** ([`inspect_fork`],
//!   [`inspect_fork_with_writer_set`]) validates canonical [`JournalForkProof`]
//!   (`entry_a < entry_b`), batch-verifies both competing branches, derives the
//!   exact common ancestor, computes side-by-side diffs and affected graph/blob
//!   summaries, and hashes them into a deterministic [`ForkInspectionReport`].
//! - **Explicit writer-key fencing** ([`WriterKeyFence`],
//!   [`evaluate_fenced_entry`]) binds the revoked equivocating writer key to the
//!   journal genesis, scope digest, and exact sequence cutoff, blocking both
//!   post-fence writes and losing/third-branch re-injections.
//! - **Non-LWW archival & bijective reintegration** ([`ArchivedBranchReceipt`],
//!   [`BranchReintegrationPlan`]) enforces that every entry on the losing branch
//!   is explicitly archived and (when a reintegration plan is supplied) mapped
//!   1-to-1 with zero silent drops.
//! - **Signed quorum fork resolution** ([`JournalForkResolution`],
//!   [`verify_fork_resolution`], [`verify_fork_resolution_at_epoch`]) requires
//!   authorized torsion-free approver quorum signatures (forbidding self-approval
//!   by the equivocating signer by default), recomputes the surviving branch's
//!   `chain_acc_hash`, and produces the `unfrozen_high_water` to unfreeze
//!   [`super::journal::JournalStatus::Forked`].

use std::collections::BTreeSet;
use std::fmt;

use ed25519_dalek::{Signer as _, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::canonical_cbor::CborError;
use crate::hex::hex_encode;
use crate::id_shape::DIGEST_BYTES;
use crate::signed_envelope::{EnvelopeError, EnvelopeId};

use super::journal::{
    JournalCheckpointPolicy, JournalError, JournalForkProof, JournalId, JournalScope,
};
use super::journal_batch::{
    BatchVerifyFailureKind, Ed25519BatchItem, validate_ed25519_public_key, verify_ed25519_batch,
};

mod codec;
mod records;
mod verify;

#[cfg(test)]
mod tests;

pub use records::{
    AffectedGraphSummary, ArchivedBranchReceipt, BranchEntryDigest, BranchReintegrationPlan,
    BranchSummary, DivergingEntryInfo, ForkInspectionReport, JournalForkResolution,
    JournalForkResolutionPayload, ReintegrationAction, SideBySideEntryDiff, WriterKeyFence,
};
pub use verify::{
    FencedEntryDecision, VerifiedForkResolution, build_archived_branch_receipt,
    compute_branch_digest, evaluate_fenced_entry, inspect_fork, inspect_fork_with_writer_set,
    verify_fork_resolution, verify_fork_resolution_at_epoch, verify_fork_resolution_from_entries,
};

/// Wire schema version for all `id.journal-reconcile.*` canonical CBOR records.
pub const JOURNAL_RECONCILE_WIRE_VERSION: u64 = 1;

/// Maximum UTF-8 byte length for bounded reconciliation reasons and rationales.
pub const MAX_RECONCILE_REASON_BYTES: usize = 256;

/// Maximum number of authorized operator/quorum approvers in a [`ForkResolutionPolicy`].
pub const MAX_RESOLUTION_APPROVERS: usize = 64;

/// Maximum entries accepted per branch in a single [`inspect_fork`] call.
pub const MAX_INSPECTED_BRANCH_ENTRIES: usize = 4_096;

/// BLAKE3 digest prefix for [`fork_proof_digest`].
pub const FORK_PROOF_DIGEST_DOMAIN: &[u8] = b"id.journal-reconcile.fork-proof-digest.v1\0";

/// BLAKE3 digest prefix for [`compute_branch_digest`].
pub const FORK_BRANCH_DIGEST_DOMAIN: &[u8] = b"id.journal-reconcile.branch-digest.v1\0";

/// BLAKE3 digest prefix for [`ForkInspectionReport::report_digest`].
pub const FORK_REPORT_DIGEST_DOMAIN: &[u8] = b"id.journal-reconcile.report-digest.v1\0";

/// BLAKE3 digest prefix for [`journal_scope_digest`] committed in [`WriterKeyFence`].
pub const WRITER_FENCE_SCOPE_DIGEST_DOMAIN: &[u8] = b"id.journal-reconcile.scope-digest.v1\0";

/// BLAKE3 digest prefix for [`ArchivedBranchReceipt::receipt_digest`].
pub const ARCHIVED_BRANCH_RECEIPT_DIGEST_DOMAIN: &[u8] =
    b"id.journal-reconcile.archived-receipt-digest.v1\0";

/// BLAKE3 digest prefix for [`BranchReintegrationPlan::plan_digest`].
pub const REINTEGRATION_PLAN_DIGEST_DOMAIN: &[u8] =
    b"id.journal-reconcile.reintegration-plan-digest.v1\0";

/// Ed25519 signing preimage prefix for [`JournalForkResolution`] approvals.
pub const FORK_RESOLUTION_SIGNING_DOMAIN: &[u8] = b"id.journal-reconcile.resolution.v1\0";

/// BLAKE3 digest prefix for [`ForkResolutionId`].
pub const FORK_RESOLUTION_ID_DIGEST_DOMAIN: &[u8] = b"id.journal-reconcile.resolution-id.v1\0";

/// Deterministic 32-byte digest identifying a signed [`JournalForkResolution`].
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ForkResolutionId([u8; DIGEST_BYTES]);

impl ForkResolutionId {
    /// Construct a [`ForkResolutionId`] from raw 32-byte digest bytes.
    #[must_use]
    pub const fn new(bytes: [u8; DIGEST_BYTES]) -> Self {
        Self(bytes)
    }

    /// Borrow the raw 32-byte digest.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; DIGEST_BYTES] {
        &self.0
    }

    /// Lowercase hexadecimal encoding of the 32-byte digest (64 ASCII bytes).
    #[must_use]
    pub fn to_hex(&self) -> String {
        hex_encode(&self.0)
    }
}

impl fmt::Debug for ForkResolutionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ForkResolutionId({})", self.to_hex())
    }
}

impl fmt::Display for ForkResolutionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

/// Identifies one of the two competing branches in a canonical [`JournalForkProof`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ForkBranchSelector {
    /// Branch rooted at `proof.entry_a` (lexicographically smaller entry ID).
    BranchA,
    /// Branch rooted at `proof.entry_b` (lexicographically larger entry ID).
    BranchB,
}

impl ForkBranchSelector {
    /// Return the competing opposite branch selector.
    #[must_use]
    pub const fn opposite(self) -> Self {
        match self {
            Self::BranchA => Self::BranchB,
            Self::BranchB => Self::BranchA,
        }
    }

    /// Canonical wire string representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BranchA => "branch_a",
            Self::BranchB => "branch_b",
        }
    }

    /// Parse canonical wire string representation.
    pub fn parse(s: &str) -> Result<Self, ReconcileError> {
        match s {
            "branch_a" => Ok(Self::BranchA),
            "branch_b" => Ok(Self::BranchB),
            other => Err(ReconcileError::InvalidField {
                field: "branch_selector",
                detail: format!("unknown fork branch selector `{other}`"),
            }),
        }
    }
}

/// Tag describing whether a diverging journal entry carried an inline CBOR
/// payload or a `BlobObjectV1` reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PayloadKindTag {
    /// Inline canonical CBOR payload bytes.
    InlineCbor,
    /// Reference to an `id.blob/v1` envelope ID.
    BlobRef,
}

impl PayloadKindTag {
    /// Canonical wire string representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InlineCbor => "inline_cbor",
            Self::BlobRef => "blob_ref",
        }
    }

    /// Parse canonical wire string representation.
    pub fn parse(s: &str) -> Result<Self, ReconcileError> {
        match s {
            "inline_cbor" => Ok(Self::InlineCbor),
            "blob_ref" => Ok(Self::BlobRef),
            other => Err(ReconcileError::InvalidField {
                field: "payload_kind",
                detail: format!("unknown payload kind `{other}`"),
            }),
        }
    }
}

/// One operator or witness Ed25519 approval signature on a [`JournalForkResolution`].
///
/// Arrays of [`ResolutionApproval`] are canonically sorted strictly ascending by
/// `key` bytes with zero duplicate keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolutionApproval {
    /// Approver Ed25519 verifying key bytes (32 bytes, torsion-free).
    pub key: [u8; 32],
    /// Raw Ed25519 signature bytes (`R || s`, 64 bytes).
    pub signature: [u8; 64],
}

/// Authorization policy governing who may sign a [`JournalForkResolution`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForkResolutionPolicy {
    /// Minimum distinct valid approver signatures required (`>= 1`).
    pub quorum_m: u16,
    /// Set of authorized approver Ed25519 public keys (`1..=MAX_RESOLUTION_APPROVERS`).
    pub authorized_keys: BTreeSet<[u8; 32]>,
    /// When `true` (default), rejects approvals signed by the equivocating
    /// writer key so a compromised writer cannot self-approve its own resolution.
    pub forbid_equivocating_signer: bool,
}

impl ForkResolutionPolicy {
    /// Construct a validated operator quorum policy with
    /// `forbid_equivocating_signer = true`.
    pub fn operator_quorum(
        quorum_m: u16,
        authorized_keys: BTreeSet<[u8; 32]>,
    ) -> Result<Self, ReconcileError> {
        let policy = Self {
            quorum_m,
            authorized_keys,
            forbid_equivocating_signer: true,
        };
        policy.validate()?;
        Ok(policy)
    }

    /// Derive a validated [`ForkResolutionPolicy`] from a witness
    /// [`JournalCheckpointPolicy`] with `forbid_equivocating_signer = true`.
    pub fn from_checkpoint_policy(
        policy: &JournalCheckpointPolicy,
    ) -> Result<Self, ReconcileError> {
        Self::operator_quorum(policy.quorum_m, policy.witness_keys.clone())
    }

    /// Validate policy quorum bounds, key count, and torsion-free Ed25519 keys.
    pub fn validate(&self) -> Result<(), ReconcileError> {
        if self.quorum_m == 0 {
            return Err(ReconcileError::InsufficientQuorum {
                required: 1,
                verified: 0,
            });
        }
        if self.authorized_keys.is_empty() {
            return Err(ReconcileError::InvalidField {
                field: "policy.authorized_keys",
                detail: "authorized_keys must contain at least one key".to_owned(),
            });
        }
        if self.authorized_keys.len() > MAX_RESOLUTION_APPROVERS {
            return Err(ReconcileError::InvalidField {
                field: "policy.authorized_keys",
                detail: format!(
                    "authorized_keys count {} exceeds maximum {MAX_RESOLUTION_APPROVERS}",
                    self.authorized_keys.len()
                ),
            });
        }
        if usize::from(self.quorum_m) > self.authorized_keys.len() {
            return Err(ReconcileError::InsufficientQuorum {
                required: self.quorum_m,
                verified: self.authorized_keys.len(),
            });
        }
        for key in &self.authorized_keys {
            verify_reconcile_public_key(key, "policy.authorized_keys")?;
        }
        Ok(())
    }
}

/// Typed fail-closed errors returned by [`super::journal_reconcile`] operations.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum ReconcileError {
    /// Canonical CBOR encoding or strict decoding failed.
    #[error("reconcile CBOR error: {0}")]
    Cbor(#[from] CborError),

    /// Underlying `id.journal/v1` validation or verification failed.
    #[error("journal contract error: {0}")]
    Journal(#[from] JournalError),

    /// Underlying signed envelope verification failed.
    #[error("signed envelope error: {0}")]
    Envelope(#[from] EnvelopeError),

    /// Wire record schema version is unsupported.
    #[error(
        "unsupported reconcile wire version {found} (expected {JOURNAL_RECONCILE_WIRE_VERSION})"
    )]
    UnsupportedVersion {
        /// Encoded wire version.
        found: u64,
    },

    /// Required field missing from a closed canonical CBOR map.
    #[error("missing required reconcile field `{field}`")]
    MissingField {
        /// Missing field name.
        field: &'static str,
    },

    /// Unknown field encountered in a closed canonical CBOR map.
    #[error("unknown field `{field}` in closed reconcile record")]
    UnknownField {
        /// Unexpected field name.
        field: String,
    },

    /// Field failed semantic or structural validation.
    #[error("invalid reconcile field `{field}`: {detail}")]
    InvalidField {
        /// Field name.
        field: &'static str,
        /// Validation detail.
        detail: String,
    },

    /// Weak (small-order or non-torsion-free) Ed25519 public key rejected.
    #[error("weak Ed25519 public key in `{field}`")]
    WeakKey {
        /// Field carrying the weak key.
        field: &'static str,
    },

    /// Malformed or non-canonical Ed25519 public key bytes.
    #[error("invalid Ed25519 public key in `{field}`")]
    InvalidPublicKey {
        /// Field carrying the malformed key.
        field: &'static str,
    },

    /// Ed25519 signature failed strict verification or canonical `R`/`s` checks.
    #[error("invalid Ed25519 signature in `{field}` at index {index}")]
    InvalidSignature {
        /// Role or signature list field name.
        field: &'static str,
        /// Zero-based index of the first failing signature.
        index: usize,
    },

    /// Approver key is not authorized by [`ForkResolutionPolicy`].
    #[error("unauthorized resolution approver key")]
    UnauthorizedApprover,

    /// Duplicate approver key in resolution approvals.
    #[error("duplicate resolution approver signature")]
    DuplicateApprover,

    /// Equivocating writer attempted to self-approve its own fork resolution.
    #[error("equivocating writer key is forbidden from self-approving fork resolution")]
    EquivocatingSignerForbidden,

    /// Fewer distinct valid approver signatures than required `quorum_m`.
    #[error("insufficient resolution quorum: required {required}, verified {verified}")]
    InsufficientQuorum {
        /// Minimum required signatures (`>= 1`).
        required: u16,
        /// Verified distinct authorized approver signatures.
        verified: usize,
    },

    /// Record or entry belongs to a different journal than `genesis.id`.
    #[error("journal ID mismatch: expected {expected:?}, found {found:?}")]
    JournalMismatch {
        /// Expected genesis ID.
        expected: JournalId,
        /// Found journal ID.
        found: JournalId,
    },

    /// Fork proof is non-canonical (`entry_a >= entry_b`, self-fork, or `seq == 0`).
    #[error("invalid fork proof: {detail}")]
    InvalidForkProof {
        /// Reason the fork proof was rejected.
        detail: String,
    },

    /// Fork proof signer is not a member of the active authorized writer set.
    #[error("fork proof signer is not authorized in the active writer set")]
    UnauthorizedForkSigner,

    /// Supplied branch entries do not match the fork proof or fail chain continuity.
    #[error("invalid fork branch `{branch}`: {detail}")]
    InvalidBranch {
        /// Branch label (`branch_a` or `branch_b`).
        branch: &'static str,
        /// Continuity or root error detail.
        detail: String,
    },

    /// Competing fork root entries do not share a common parent ancestor.
    #[error("fork branches have disjoint parents and share no common ancestor")]
    DisjointForkParents,

    /// Competing branches share at least one overlapping entry envelope ID.
    #[error("fork branches overlap on entry {entry_id:?}")]
    OverlappingBranches {
        /// Overlapping envelope ID.
        entry_id: EnvelopeId,
    },

    /// Resolution `fork_proof_digest` or common ancestor disagrees with the inspected report.
    #[error("fork proof binding mismatch: {detail}")]
    ForkProofMismatch {
        /// Mismatch detail.
        detail: String,
    },

    /// Writer fence binds the wrong journal, scope, key, or sequence cutoff.
    #[error("invalid writer key fence: {detail}")]
    InvalidWriterFence {
        /// Fence validation detail.
        detail: String,
    },

    /// Replacement writer set still authorizes the fenced equivocating key or fails epoch advance.
    #[error(
        "fenced writer key is still authorized or replacement writer set epoch did not advance: {detail}"
    )]
    FencedKeyStillAuthorized {
        /// Failure detail.
        detail: String,
    },

    /// Surviving or archived branch digest, head, or selector disagrees with the inspected report.
    #[error("branch digest or selection mismatch: {detail}")]
    BranchMismatch {
        /// Mismatch detail.
        detail: String,
    },

    /// Recomputed `surviving_head_chain_acc_hash` disagreed with the resolution payload.
    #[error("surviving branch chain_acc_hash mismatch")]
    ChainAccMismatch,

    /// Archived branch receipt or reintegration plan violated non-LWW bijection invariants.
    #[error("reintegration plan or archive receipt mismatch: {detail}")]
    ReintegrationMismatch {
        /// Bijection or binding detail.
        detail: String,
    },
}

impl ReconcileError {
    /// Stable machine-readable error class.
    #[must_use]
    pub fn class(&self) -> &'static str {
        match self {
            Self::Cbor(_)
            | Self::MissingField { .. }
            | Self::UnknownField { .. }
            | Self::InvalidField { .. } => "malformed",
            Self::Journal(err) => err.class(),
            Self::Envelope(err) => err.class(),
            Self::UnsupportedVersion { .. } => "unsupported",
            Self::WeakKey { .. } => "weak_key",
            Self::InvalidPublicKey { .. }
            | Self::InvalidSignature { .. }
            | Self::UnauthorizedApprover
            | Self::DuplicateApprover => "bad_approver",
            Self::EquivocatingSignerForbidden => "self_approval_forbidden",
            Self::InsufficientQuorum { .. } => "insufficient_quorum",
            Self::JournalMismatch { .. } => "journal_mismatch",
            Self::InvalidForkProof { .. }
            | Self::UnauthorizedForkSigner
            | Self::InvalidBranch { .. }
            | Self::DisjointForkParents
            | Self::OverlappingBranches { .. } => "invalid_fork",
            Self::ForkProofMismatch { .. }
            | Self::BranchMismatch { .. }
            | Self::ChainAccMismatch => "resolution_mismatch",
            Self::InvalidWriterFence { .. } | Self::FencedKeyStillAuthorized { .. } => {
                "invalid_fence"
            }
            Self::ReintegrationMismatch { .. } => "reintegration_mismatch",
        }
    }
}

/// Validate a 32-byte Ed25519 public key for fork reconciliation use.
pub fn verify_reconcile_public_key(
    bytes: &[u8; 32],
    field: &'static str,
) -> Result<VerifyingKey, ReconcileError> {
    validate_ed25519_public_key(bytes, field).map_err(|err| match err {
        JournalError::WeakKey { field } => ReconcileError::WeakKey { field },
        _ => ReconcileError::InvalidPublicKey { field },
    })
}

/// Compute the canonical domain-separated BLAKE3 digest of a validated
/// [`JournalForkProof`] (`FORK_PROOF_DIGEST_DOMAIN`).
///
/// Rejects self-forks (`entry_a == entry_b`), non-canonical order
/// (`entry_a > entry_b`), `seq == 0`, non-`raw-blake3-256` profiles, and weak
/// or malformed signer keys.
pub fn fork_proof_digest(proof: &JournalForkProof) -> Result<[u8; DIGEST_BYTES], ReconcileError> {
    validate_fork_proof(proof)?;
    let bytes = codec::encode_fork_proof_bytes(proof)?;
    Ok(blake3_domain_digest(FORK_PROOF_DIGEST_DOMAIN, &bytes))
}

/// Compute the canonical domain-separated BLAKE3 digest of a validated
/// [`JournalScope`] (`WRITER_FENCE_SCOPE_DIGEST_DOMAIN`).
pub fn journal_scope_digest(scope: &JournalScope) -> Result<[u8; DIGEST_BYTES], ReconcileError> {
    let bytes = codec::encode_journal_scope_bytes(scope)?;
    Ok(blake3_domain_digest(
        WRITER_FENCE_SCOPE_DIGEST_DOMAIN,
        &bytes,
    ))
}

pub(crate) fn validate_fork_proof(proof: &JournalForkProof) -> Result<(), ReconcileError> {
    codec::check_raw_blake3_id(&proof.journal_id, "fork_proof.journal_id")?;
    codec::check_raw_blake3_id(&proof.entry_a, "fork_proof.entry_a")?;
    codec::check_raw_blake3_id(&proof.entry_b, "fork_proof.entry_b")?;
    if proof.seq == 0 {
        return Err(ReconcileError::InvalidForkProof {
            detail: "fork_proof.seq must be >= 1".to_owned(),
        });
    }
    verify_reconcile_public_key(&proof.signer, "fork_proof.signer")?;
    let a = proof.entry_a.content_id().digest();
    let b = proof.entry_b.content_id().digest();
    if a == b {
        return Err(ReconcileError::InvalidForkProof {
            detail: "entry_a and entry_b must be distinct (self-fork rejected)".to_owned(),
        });
    }
    if a > b {
        return Err(ReconcileError::InvalidForkProof {
            detail: "fork proof must be canonically ordered with entry_a < entry_b".to_owned(),
        });
    }
    Ok(())
}

pub(crate) fn blake3_domain_digest(domain: &[u8], bytes: &[u8]) -> [u8; DIGEST_BYTES] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(domain);
    hasher.update(bytes);
    *hasher.finalize().as_bytes()
}

pub(crate) fn signing_preimage(domain: &[u8], payload_cbor: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(domain.len() + payload_cbor.len());
    out.extend_from_slice(domain);
    out.extend_from_slice(payload_cbor);
    out
}

pub(crate) fn sign_resolution_approvals(
    payload_cbor: &[u8],
    approver_keys: &[&SigningKey],
) -> Result<Vec<ResolutionApproval>, ReconcileError> {
    if approver_keys.len() > MAX_RESOLUTION_APPROVERS {
        return Err(ReconcileError::InvalidField {
            field: "approvals",
            detail: format!(
                "approvals count {} exceeds maximum {MAX_RESOLUTION_APPROVERS}",
                approver_keys.len()
            ),
        });
    }
    let preimage = signing_preimage(FORK_RESOLUTION_SIGNING_DOMAIN, payload_cbor);
    let mut seen = BTreeSet::new();
    let mut approvals = Vec::with_capacity(approver_keys.len());
    for signer in approver_keys {
        let key = signer.verifying_key().to_bytes();
        verify_reconcile_public_key(&key, "approvals.key")?;
        if !seen.insert(key) {
            return Err(ReconcileError::DuplicateApprover);
        }
        let signature = signer.sign(&preimage).to_bytes();
        approvals.push(ResolutionApproval { key, signature });
    }
    approvals.sort_by_key(|approval| approval.key);
    Ok(approvals)
}

pub(crate) fn verify_resolution_approvals(
    policy: &ForkResolutionPolicy,
    fenced_writer_key: &[u8; 32],
    payload_cbor: &[u8],
    approvals: &[ResolutionApproval],
) -> Result<BTreeSet<[u8; 32]>, ReconcileError> {
    policy.validate()?;
    if approvals.len() > MAX_RESOLUTION_APPROVERS {
        return Err(ReconcileError::InvalidField {
            field: "approvals",
            detail: format!(
                "approvals count {} exceeds maximum {MAX_RESOLUTION_APPROVERS}",
                approvals.len()
            ),
        });
    }

    let mut seen = BTreeSet::new();
    for approval in approvals {
        verify_reconcile_public_key(&approval.key, "approvals.key")?;
        if policy.forbid_equivocating_signer && approval.key == *fenced_writer_key {
            return Err(ReconcileError::EquivocatingSignerForbidden);
        }
        if !policy.authorized_keys.contains(&approval.key) {
            return Err(ReconcileError::UnauthorizedApprover);
        }
        if !seen.insert(approval.key) {
            return Err(ReconcileError::DuplicateApprover);
        }
    }

    if seen.len() < usize::from(policy.quorum_m) {
        return Err(ReconcileError::InsufficientQuorum {
            required: policy.quorum_m,
            verified: seen.len(),
        });
    }

    let preimage = signing_preimage(FORK_RESOLUTION_SIGNING_DOMAIN, payload_cbor);
    let batch_items: Vec<Ed25519BatchItem<'_>> = approvals
        .iter()
        .map(|approval| Ed25519BatchItem {
            message: preimage.as_slice(),
            signature: &approval.signature,
            public_key: &approval.key,
        })
        .collect();
    verify_ed25519_batch(&batch_items).map_err(|failure| match failure.kind {
        BatchVerifyFailureKind::WeakKey => ReconcileError::WeakKey {
            field: "approvals.key",
        },
        BatchVerifyFailureKind::BadKey => ReconcileError::InvalidPublicKey {
            field: "approvals.key",
        },
        BatchVerifyFailureKind::BadSignature => ReconcileError::InvalidSignature {
            field: "approvals",
            index: failure.index,
        },
    })?;
    Ok(seen)
}
