//! Signed witness-set handover checkpoints and verifiable prefix-pruning
//! tombstones for `id.journal/v1` (`IDEA-0655`, `IDEA-0449`, `IDEA-0558`).
//!
//! This module extends [`super::journal`] without mutating it, remaining
//! unconditionally available under `--no-default-features`:
//!
//! - **Closed canonical CBOR wire records** ([`WitnessHandoverCheckpoint`],
//!   [`PrefixPruneTombstone`]) encoded via [`crate::canonical_cbor`] with zero
//!   wall-clock timestamps and seven globally disjoint NUL-terminated signing
//!   and digest domain tags.
//! - **Strict torsion-free Ed25519 verification** rejecting all 8 small-order
//!   torsion keys, mixed-order keys, non-canonical scalars `s >= L`, and
//!   non-canonical or non-torsion-free `R` points via
//!   [`super::journal_batch::validate_ed25519_public_key`] and
//!   [`super::journal_batch::verify_ed25519_batch`], plus `#6487` sign-time
//!   self-verification.
//! - **Dual-quorum witness-set rotation** requiring both the outgoing epoch
//!   quorum (under [`HANDOVER_OUTGOING_SIGNING_DOMAIN`]) and the incoming epoch
//!   quorum (under [`HANDOVER_INCOMING_SIGNING_DOMAIN`]), preventing cross-role
//!   signature replay on overlapping witness sets and forbidding rotation to
//!   quorum `0`.
//! - **Verifiable prefix pruning** tying [`PrefixPruneTombstone`] to an
//!   epoch-authorized witness quorum, anchor checkpoint digest, and running
//!   `chain_acc_hash` so year-5 cold joiners verify suffix continuity without
//!   full raw history while [`super::journal::CheckpointTrustPolicy::FullChainOnly`]
//!   fails closed.

use std::collections::BTreeSet;
use std::fmt;

use ed25519_dalek::{Signer as _, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::canonical_cbor::CborError;
use crate::hex::hex_encode;
use crate::id_shape::{DIGEST_BYTES, HashProfile};
use crate::signed_envelope::{EnvelopeError, EnvelopeId};

use super::journal::{
    JournalCheckpointPolicy, JournalError, JournalForkProof, JournalId, MAX_WITNESS_SIGS,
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
    PrefixPrunePayload, PrefixPruneTombstone, WitnessHandoverCheckpoint, WitnessHandoverPayload,
};
pub use verify::{
    HandoverAnchorSummary, VerifiedHandoverChain, VerifiedPrunedJournal,
    verify_checkpoint_against_chain, verify_checkpoint_at_epoch, verify_handover_chain,
    verify_pruned_journal_continuity,
};

/// Wire schema version for all `id.journal-handover.*` canonical CBOR records.
pub const JOURNAL_HANDOVER_WIRE_VERSION: u64 = 1;

/// Maximum UTF-8 byte length for bounded handover and prune reason labels.
pub const MAX_HANDOVER_REASON_BYTES: usize = 256;

/// Maximum number of handovers accepted in a single [`verify_handover_chain`] slice.
pub const MAX_HANDOVER_CHAIN_LEN: usize = 4_096;

/// Ed25519 signing preimage prefix for outgoing (`from_epoch`) witness quorum signatures.
pub const HANDOVER_OUTGOING_SIGNING_DOMAIN: &[u8] = b"id.journal-handover.outgoing-auth.v1\0";

/// Ed25519 signing preimage prefix for incoming (`to_epoch`) witness quorum acknowledgements.
///
/// Deliberately disjoint from [`HANDOVER_OUTGOING_SIGNING_DOMAIN`] so an outgoing
/// witness signature cannot be replayed as an incoming acknowledgement when
/// witness sets overlap across adjacent epochs.
pub const HANDOVER_INCOMING_SIGNING_DOMAIN: &[u8] = b"id.journal-handover.incoming-ack.v1\0";

/// Ed25519 signing preimage prefix for [`PrefixPruneTombstone`] witness signatures.
pub const PRUNE_TOMBSTONE_SIGNING_DOMAIN: &[u8] = b"id.journal-handover.prune-tombstone.v1\0";

/// BLAKE3 digest prefix for [`HandoverId`].
pub const HANDOVER_ID_DIGEST_DOMAIN: &[u8] = b"id.journal-handover.handover-id.v1\0";

/// BLAKE3 digest prefix for [`PruneTombstoneId`].
pub const PRUNE_TOMBSTONE_ID_DIGEST_DOMAIN: &[u8] = b"id.journal-handover.tombstone-id.v1\0";

/// BLAKE3 digest prefix for [`policy_digest`].
pub const HANDOVER_POLICY_DIGEST_DOMAIN: &[u8] = b"id.journal-handover.policy-digest.v1\0";

/// BLAKE3 digest prefix for [`compute_anchor_digest`].
pub const HANDOVER_ANCHOR_DIGEST_DOMAIN: &[u8] = b"id.journal-handover.anchor-digest.v1\0";

/// Deterministic 32-byte digest identifying a signed [`WitnessHandoverCheckpoint`].
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct HandoverId([u8; DIGEST_BYTES]);

impl HandoverId {
    /// Construct a [`HandoverId`] from raw 32-byte digest bytes.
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

impl fmt::Debug for HandoverId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "HandoverId({})", self.to_hex())
    }
}

impl fmt::Display for HandoverId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

/// Deterministic 32-byte digest identifying a signed [`PrefixPruneTombstone`].
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PruneTombstoneId([u8; DIGEST_BYTES]);

impl PruneTombstoneId {
    /// Construct a [`PruneTombstoneId`] from raw 32-byte digest bytes.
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

impl fmt::Debug for PruneTombstoneId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PruneTombstoneId({})", self.to_hex())
    }
}

impl fmt::Display for PruneTombstoneId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

/// One witness Ed25519 signature over a handover or prune tombstone payload.
///
/// Arrays of [`HandoverWitnessSig`] are canonically ordered strictly ascending
/// by `key` bytes with zero duplicate keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HandoverWitnessSig {
    /// Witness Ed25519 verifying key bytes (32 bytes, torsion-free).
    pub key: [u8; 32],
    /// Raw Ed25519 signature bytes (`R || s`, 64 bytes).
    pub signature: [u8; 64],
}

/// Typed fail-closed errors returned by [`super::journal_handover`] operations.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum HandoverError {
    /// Canonical CBOR encoding or strict decoding failed.
    #[error("handover CBOR error: {0}")]
    Cbor(#[from] CborError),

    /// Underlying `id.journal/v1` validation or verification failed.
    #[error("journal contract error: {0}")]
    Journal(#[from] JournalError),

    /// Underlying signed envelope verification failed.
    #[error("signed envelope error: {0}")]
    Envelope(#[from] EnvelopeError),

    /// Wire record version is unsupported.
    #[error("unsupported handover wire version {found} (expected {JOURNAL_HANDOVER_WIRE_VERSION})")]
    UnsupportedVersion {
        /// Encoded wire version found in record.
        found: u64,
    },

    /// Journal mode does not support linear witness-handover prefix pruning.
    #[error("unsupported journal mode for handover prefix pruning: {detail}")]
    UnsupportedMode {
        /// Reason the mode is rejected.
        detail: String,
    },

    /// Required field missing from a closed canonical CBOR map.
    #[error("missing required handover field `{field}`")]
    MissingField {
        /// Missing field name.
        field: &'static str,
    },

    /// Unknown field encountered in a closed canonical CBOR map.
    #[error("unknown field `{field}` in closed handover record")]
    UnknownField {
        /// Unexpected field name.
        field: String,
    },

    /// Field failed semantic or structural validation.
    #[error("invalid handover field `{field}`: {detail}")]
    InvalidField {
        /// Field name.
        field: &'static str,
        /// Validation failure detail.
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

    /// Witness key is not a member of the authorized witness policy.
    #[error("unauthorized witness key in `{field}`")]
    UnauthorizedWitness {
        /// Role or signature list field name.
        field: &'static str,
    },

    /// Duplicate witness key encountered in a signature list.
    #[error("duplicate witness signature")]
    DuplicateWitness,

    /// Fewer distinct valid witness signatures than required `quorum_m`.
    #[error("insufficient witness quorum: required {required}, verified {verified}")]
    InsufficientQuorum {
        /// Minimum required signatures (`>= 1`).
        required: u16,
        /// Count of verified distinct authorized witness signatures.
        verified: usize,
    },

    /// Record belongs to a different journal than `genesis.id`.
    #[error("journal ID mismatch: expected {expected:?}, found {found:?}")]
    JournalMismatch {
        /// Expected genesis journal ID.
        expected: JournalId,
        /// Found journal ID.
        found: JournalId,
    },

    /// Handover `prev_policy_digest` or tombstone `witness_policy_digest` did not match the epoch policy.
    #[error("witness policy digest mismatch at epoch {epoch}")]
    PolicyDigestMismatch {
        /// Witness epoch whose policy digest mismatched.
        epoch: u64,
    },

    /// Handover epoch regressed relative to the verified chain.
    #[error("non-monotonic witness epoch: expected {expected}, found {found}")]
    NonMonotonicEpoch {
        /// Expected next `from_epoch`.
        expected: u64,
        /// Found `from_epoch`.
        found: u64,
    },

    /// Handover chain skipped one or more witness epochs.
    #[error("witness epoch gap: expected {expected}, found {found}")]
    EpochGap {
        /// Expected next `from_epoch`.
        expected: u64,
        /// Found `from_epoch`.
        found: u64,
    },

    /// Handover `anchor_seq` regressed below a previous handover's `anchor_seq`.
    #[error("non-monotonic handover anchor_seq: previous {prev_seq}, found {found_seq}")]
    NonMonotonicSeq {
        /// Prior handover anchor sequence number.
        prev_seq: u64,
        /// Regressive anchor sequence number.
        found_seq: u64,
    },

    /// Handover `prev_handover_id` did not link to the immediately preceding handover.
    #[error("broken handover chain at epoch {epoch}: {detail}")]
    BrokenHandoverChain {
        /// Epoch where linkage failed.
        epoch: u64,
        /// Failure detail.
        detail: String,
    },

    /// Two distinct handovers claimed the same `from_epoch` (witness-set equivocation).
    #[error("witness-set equivocation at epoch {epoch}: {handover_a} vs {handover_b}")]
    WitnessSetEquivocation {
        /// Epoch where conflicting handovers were observed.
        epoch: u64,
        /// Lexicographically smaller conflicting handover ID.
        handover_a: HandoverId,
        /// Lexicographically larger conflicting handover ID.
        handover_b: HandoverId,
    },

    /// Identical handover appeared more than once in a handover chain slice.
    #[error("duplicate handover {handover_id} at epoch {epoch}")]
    DuplicateHandover {
        /// Epoch of the duplicate handover.
        epoch: u64,
        /// Duplicate handover identifier.
        handover_id: HandoverId,
    },

    /// Prune tombstone boundary failed `retained_from_seq == pruned_through_seq + 1`.
    #[error(
        "invalid prune boundary: pruned_through_seq={pruned_through_seq}, retained_from_seq={retained_from_seq}"
    )]
    InvalidPruneBoundary {
        /// Sequence through which entries were pruned.
        pruned_through_seq: u64,
        /// Claimed first retained sequence number.
        retained_from_seq: u64,
    },

    /// Referenced witness epoch does not exist in the verified handover chain.
    #[error("unknown witness epoch {epoch} (active epoch is {active_epoch})")]
    UnknownWitnessEpoch {
        /// Requested witness epoch.
        epoch: u64,
        /// Current active witness epoch.
        active_epoch: u64,
    },

    /// Retired witness epoch attempted to attest a checkpoint or prune past its handover seq.
    #[error(
        "stale witness epoch {epoch} cannot attest seq {attested_seq} past handover_out_seq {handover_out_seq}"
    )]
    StaleWitnessEpoch {
        /// Retired witness epoch.
        epoch: u64,
        /// Sequence number attested by the retired epoch.
        attested_seq: u64,
        /// Last sequence number authorized for `epoch`.
        handover_out_seq: u64,
    },

    /// Handover or tombstone anchor entry ID or `chain_acc_hash` disagreed with the verified chain.
    #[error("anchor mismatch at seq {seq}: {detail}")]
    AnchorMismatch {
        /// Sequence number where anchor state diverged.
        seq: u64,
        /// Mismatch detail.
        detail: String,
    },

    /// Supplied `anchor_checkpoint` disagreed with the prune tombstone anchor fields.
    #[error("anchor checkpoint mismatch: {detail}")]
    CheckpointAnchorMismatch {
        /// Mismatch detail.
        detail: String,
    },

    /// A handover in the chain referenced an `anchor_seq` beyond the verified journal head.
    #[error("handover anchor_seq {anchor_seq} exceeds verified head_seq {head_seq}")]
    HandoverBeyondHead {
        /// Handover anchor sequence number.
        anchor_seq: u64,
        /// Verified journal head sequence number.
        head_seq: u64,
    },

    /// Caller requested `FullChainOnly` trust policy on a pruned journal prefix.
    #[error("FullChainOnly trust policy refuses pruned prefix through seq {pruned_through_seq}")]
    TrustPolicyRefusesPrunedPrefix {
        /// Last pruned sequence number.
        pruned_through_seq: u64,
    },

    /// Retained suffix contained an entry whose `seq <= pruned_through_seq`.
    #[error("suffix entry at seq {seq} lies inside pruned prefix <= {pruned_through_seq}")]
    EntryInsidePrunedPrefix {
        /// Entry sequence number.
        seq: u64,
        /// Last pruned sequence number.
        pruned_through_seq: u64,
    },

    /// Retained suffix contained an entry from an unauthorized signer or wrong writer-set epoch.
    #[error("unauthorized suffix entry at seq {seq}: {detail}")]
    UnauthorizedSuffixEntry {
        /// Entry sequence number.
        seq: u64,
        /// Failure detail.
        detail: String,
    },

    /// Retained suffix contained a duplicate identical entry at the same sequence number.
    #[error("duplicate suffix entry {entry_id:?} at seq {seq}")]
    DuplicateSuffixEntry {
        /// Duplicate sequence number.
        seq: u64,
        /// Duplicate entry ID.
        entry_id: EnvelopeId,
    },

    /// Retained suffix contained equivocating distinct entries at the same sequence number.
    #[error("equivocating suffix entries at seq {}", proof.seq)]
    SuffixEquivocation {
        /// Canonical cryptographic fork proof (`entry_a < entry_b`).
        proof: Box<JournalForkProof>,
    },

    /// Retained suffix skipped one or more sequence numbers.
    #[error("suffix sequence gap: expected seq {expected_seq}, found {found_seq}")]
    SequenceGap {
        /// Next expected contiguous sequence number.
        expected_seq: u64,
        /// First sequence number actually present after the gap.
        found_seq: u64,
    },

    /// Retained suffix entry did not chain its `prev[0]` to the expected predecessor.
    #[error(
        "unanchored suffix entry at seq {seq}: expected prev {expected_prev:?}, found {found_prev:?}"
    )]
    UnanchoredSuffixEntry {
        /// Entry sequence number.
        seq: u64,
        /// Expected predecessor envelope ID.
        expected_prev: EnvelopeId,
        /// Found `prev[0]` envelope ID.
        found_prev: EnvelopeId,
    },

    /// Local high-water pin detected a rollback or divergent anchor/suffix history.
    #[error("rollback detected against local high-water seq {pinned_seq}: {detail}")]
    RollbackDetected {
        /// Locally pinned high-water sequence number.
        pinned_seq: u64,
        /// Conflict explanation.
        detail: String,
    },

    /// Handover chain exceeded [`MAX_HANDOVER_CHAIN_LEN`].
    #[error("handover chain length {len} exceeds maximum {max}")]
    ChainTooLong {
        /// Supplied handover count.
        len: usize,
        /// Maximum allowed count.
        max: usize,
    },
}

impl HandoverError {
    /// Stable machine-readable error class.
    #[must_use]
    pub fn class(&self) -> &'static str {
        match self {
            Self::Cbor(_)
            | Self::MissingField { .. }
            | Self::UnknownField { .. }
            | Self::InvalidField { .. }
            | Self::InvalidPruneBoundary { .. } => "malformed",
            Self::Journal(err) => err.class(),
            Self::Envelope(err) => err.class(),
            Self::UnsupportedVersion { .. } | Self::UnsupportedMode { .. } => "unsupported",
            Self::WeakKey { .. } => "weak_key",
            Self::InvalidPublicKey { .. }
            | Self::InvalidSignature { .. }
            | Self::UnauthorizedWitness { .. }
            | Self::DuplicateWitness => "bad_witness",
            Self::InsufficientQuorum { .. } => "insufficient_quorum",
            Self::JournalMismatch { .. } => "journal_mismatch",
            Self::PolicyDigestMismatch { .. } => "policy_mismatch",
            Self::NonMonotonicEpoch { .. }
            | Self::EpochGap { .. }
            | Self::NonMonotonicSeq { .. }
            | Self::BrokenHandoverChain { .. }
            | Self::DuplicateHandover { .. } => "broken_handover_chain",
            Self::WitnessSetEquivocation { .. } | Self::SuffixEquivocation { .. } => "equivocation",
            Self::UnknownWitnessEpoch { .. } | Self::StaleWitnessEpoch { .. } => "stale_epoch",
            Self::AnchorMismatch { .. }
            | Self::CheckpointAnchorMismatch { .. }
            | Self::HandoverBeyondHead { .. }
            | Self::EntryInsidePrunedPrefix { .. }
            | Self::DuplicateSuffixEntry { .. }
            | Self::SequenceGap { .. }
            | Self::UnanchoredSuffixEntry { .. } => "anchor_continuity",
            Self::TrustPolicyRefusesPrunedPrefix { .. } => "trust_policy_refused",
            Self::UnauthorizedSuffixEntry { .. } => "unauthorized_signer",
            Self::RollbackDetected { .. } => "rollback_detected",
            Self::ChainTooLong { .. } => "limit_exceeded",
        }
    }
}

/// Validate a 32-byte Ed25519 public key for handover/tombstone use.
///
/// Rejects all 8 small-order torsion keys, mixed-order keys, and non-canonical
/// curve encodings via [`validate_ed25519_public_key`].
pub fn verify_handover_public_key(
    bytes: &[u8; 32],
    field: &'static str,
) -> Result<VerifyingKey, HandoverError> {
    validate_ed25519_public_key(bytes, field).map_err(|err| match err {
        JournalError::WeakKey { field } => HandoverError::WeakKey { field },
        _ => HandoverError::InvalidPublicKey { field },
    })
}

/// Compute the canonical domain-separated BLAKE3 digest of a validated
/// [`JournalCheckpointPolicy`] (`HANDOVER_POLICY_DIGEST_DOMAIN`).
pub fn policy_digest(
    policy: &JournalCheckpointPolicy,
) -> Result<[u8; DIGEST_BYTES], HandoverError> {
    validate_checkpoint_policy(policy, "policy")?;
    let cbor = codec::encode_checkpoint_policy_bytes(policy)?;
    Ok(blake3_domain_digest(HANDOVER_POLICY_DIGEST_DOMAIN, &cbor))
}

/// Compute a canonical domain-separated BLAKE3 anchor digest binding
/// `(journal_id, anchor_seq, anchor_entry_id, anchor_chain_acc_hash)` under
/// [`HANDOVER_ANCHOR_DIGEST_DOMAIN`].
pub fn compute_anchor_digest(
    journal_id: &JournalId,
    anchor_seq: u64,
    anchor_entry_id: &EnvelopeId,
    anchor_chain_acc_hash: &[u8; DIGEST_BYTES],
) -> Result<[u8; DIGEST_BYTES], HandoverError> {
    if journal_id.content_id().profile() != HashProfile::RawBlake3_256 {
        return Err(HandoverError::InvalidField {
            field: "journal_id",
            detail: "journal_id must use raw-blake3-256 profile".to_owned(),
        });
    }
    if anchor_entry_id.content_id().profile() != HashProfile::RawBlake3_256 {
        return Err(HandoverError::InvalidField {
            field: "anchor_entry_id",
            detail: "anchor_entry_id must use raw-blake3-256 profile".to_owned(),
        });
    }
    if anchor_seq == 0 {
        return Err(HandoverError::InvalidField {
            field: "anchor_seq",
            detail: "anchor_seq must be >= 1".to_owned(),
        });
    }
    if anchor_entry_id == journal_id {
        return Err(HandoverError::InvalidField {
            field: "anchor_entry_id",
            detail: "anchor_entry_id must not equal journal_id".to_owned(),
        });
    }
    let mut hasher = blake3::Hasher::new();
    hasher.update(HANDOVER_ANCHOR_DIGEST_DOMAIN);
    hasher.update(journal_id.content_id().digest());
    hasher.update(&anchor_seq.to_be_bytes());
    hasher.update(anchor_entry_id.content_id().digest());
    hasher.update(anchor_chain_acc_hash);
    Ok(*hasher.finalize().as_bytes())
}

pub(crate) fn validate_checkpoint_policy(
    policy: &JournalCheckpointPolicy,
    field: &'static str,
) -> Result<(), HandoverError> {
    policy.validate().map_err(|err| match err {
        JournalError::WeakKey { field: weak_field } => HandoverError::WeakKey { field: weak_field },
        JournalError::InvalidField { detail, .. } => HandoverError::InvalidField { field, detail },
        other => HandoverError::Journal(other),
    })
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

pub(crate) fn sign_with_witnesses(
    domain: &[u8],
    payload_cbor: &[u8],
    signers: &[&SigningKey],
    role_field: &'static str,
) -> Result<Vec<HandoverWitnessSig>, HandoverError> {
    if signers.len() > MAX_WITNESS_SIGS {
        return Err(HandoverError::InvalidField {
            field: role_field,
            detail: format!(
                "witness signature count {} exceeds maximum {MAX_WITNESS_SIGS}",
                signers.len()
            ),
        });
    }
    let preimage = signing_preimage(domain, payload_cbor);
    let mut seen = BTreeSet::new();
    let mut sigs = Vec::with_capacity(signers.len());
    for signer in signers {
        let key = signer.verifying_key().to_bytes();
        verify_handover_public_key(&key, role_field)?;
        if !seen.insert(key) {
            return Err(HandoverError::DuplicateWitness);
        }
        let signature = signer.sign(&preimage).to_bytes();
        sigs.push(HandoverWitnessSig { key, signature });
    }
    sigs.sort_by_key(|sig| sig.key);
    Ok(sigs)
}

pub(crate) fn verify_quorum_signatures(
    policy: &JournalCheckpointPolicy,
    domain: &[u8],
    payload_cbor: &[u8],
    sigs: &[HandoverWitnessSig],
    role_field: &'static str,
) -> Result<BTreeSet<[u8; 32]>, HandoverError> {
    if policy.quorum_m == 0 {
        return Err(HandoverError::InsufficientQuorum {
            required: 1,
            verified: 0,
        });
    }
    validate_checkpoint_policy(policy, role_field)?;
    if sigs.len() > MAX_WITNESS_SIGS {
        return Err(HandoverError::InvalidField {
            field: role_field,
            detail: format!(
                "witness signature count {} exceeds maximum {MAX_WITNESS_SIGS}",
                sigs.len()
            ),
        });
    }
    let mut seen = BTreeSet::new();
    for sig in sigs {
        verify_handover_public_key(&sig.key, role_field)?;
        if !policy.witness_keys.contains(&sig.key) {
            return Err(HandoverError::UnauthorizedWitness { field: role_field });
        }
        if !seen.insert(sig.key) {
            return Err(HandoverError::DuplicateWitness);
        }
    }
    if seen.len() < usize::from(policy.quorum_m) {
        return Err(HandoverError::InsufficientQuorum {
            required: policy.quorum_m,
            verified: seen.len(),
        });
    }

    let preimage = signing_preimage(domain, payload_cbor);
    let batch_items: Vec<Ed25519BatchItem<'_>> = sigs
        .iter()
        .map(|sig| Ed25519BatchItem {
            message: preimage.as_slice(),
            signature: &sig.signature,
            public_key: &sig.key,
        })
        .collect();
    verify_ed25519_batch(&batch_items).map_err(|failure| match failure.kind {
        BatchVerifyFailureKind::WeakKey => HandoverError::WeakKey { field: role_field },
        BatchVerifyFailureKind::BadKey => HandoverError::InvalidPublicKey { field: role_field },
        BatchVerifyFailureKind::BadSignature => HandoverError::InvalidSignature {
            field: role_field,
            index: failure.index,
        },
    })?;
    Ok(seen)
}
