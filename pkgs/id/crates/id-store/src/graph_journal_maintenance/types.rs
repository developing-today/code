//! Public types, outcomes, retention pins, archived fork entries, and errors
//! for [`super`].

use std::collections::BTreeSet;

use id_core::canonical_cbor::CborError;
use id_core::graph::journal::{JournalError, JournalHighWater, JournalId};
use id_core::graph::journal_handover::{HandoverError, HandoverId, PruneTombstoneId};
use id_core::graph::journal_reconcile::{
    ForkBranchSelector, ForkInspectionReport, ForkResolutionId, ReconcileError,
};
use id_core::id_shape::DIGEST_BYTES;
use id_core::signed_envelope::{EnvelopeError, EnvelopeId};
use thiserror::Error;

use crate::graph_gc::BlobGcBarrierError;
use crate::graph_journal_store::GraphJournalStoreError;

/// Maximum UTF-8 byte length for a retention pin identifier (`pin_id`).
pub const MAX_RETENTION_PIN_ID_BYTES: usize = 128;

/// Outcome returned by [`super::GraphJournalMaintenanceStore::apply_witness_handover`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HandoverOutcome {
    /// Handover checkpoint was newly verified and persisted.
    Applied {
        /// Deterministic handover identifier.
        handover_id: HandoverId,
        /// Newly active witness epoch (`to_epoch`).
        active_epoch: u64,
    },
    /// Identical canonical handover checkpoint was already stored (idempotent).
    AlreadyApplied {
        /// Deterministic handover identifier.
        handover_id: HandoverId,
        /// Witness epoch (`to_epoch`).
        active_epoch: u64,
    },
}

/// Reason a retention pin holds a journal prefix from pruning.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum JournalPinReason {
    /// Active read-replica cursor still needs historical entries.
    ReplicaCursor,
    /// Local rollback safety window.
    RollbackWindow,
    /// Compliance or forensic audit hold.
    AuditHold,
    /// Blob/graph GC barrier hold.
    GcBarrier,
    /// Explicit operator hold.
    OperatorHold,
}

impl JournalPinReason {
    /// Canonical wire string representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ReplicaCursor => "replica_cursor",
            Self::RollbackWindow => "rollback_window",
            Self::AuditHold => "audit_hold",
            Self::GcBarrier => "gc_barrier",
            Self::OperatorHold => "operator_hold",
        }
    }

    /// Parse canonical wire string representation.
    pub fn parse(s: &str) -> Result<Self, JournalMaintenanceError> {
        match s {
            "replica_cursor" => Ok(Self::ReplicaCursor),
            "rollback_window" => Ok(Self::RollbackWindow),
            "audit_hold" => Ok(Self::AuditHold),
            "gc_barrier" => Ok(Self::GcBarrier),
            "operator_hold" => Ok(Self::OperatorHold),
            other => Err(JournalMaintenanceError::CorruptRecord(format!(
                "unknown retention pin reason `{other}`"
            ))),
        }
    }
}

/// Durable retention pin preventing prefix pruning at or above `retain_from_seq`.
///
/// Uses strictly caller-supplied monotonic timestamps (`created_mono_ms` and
/// optional `expires_at_mono_ms`, zero wall-clock reads).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalRetentionPin {
    /// Journal genesis identifier.
    pub journal_id: JournalId,
    /// Unique non-blank control-free pin identifier (`1..=128` UTF-8 bytes).
    pub pin_id: String,
    /// Lowest sequence number that must remain unpruned (`>= 1`).
    pub retain_from_seq: u64,
    /// Machine-readable hold category.
    pub reason: JournalPinReason,
    /// Monotonic clock tick when this pin was created.
    pub created_mono_ms: u64,
    /// Optional monotonic expiry tick (`None` = indefinite until explicit unpin).
    pub expires_at_mono_ms: Option<u64>,
}

impl JournalRetentionPin {
    /// Validate pin fields (non-blank control-free `pin_id`, `retain_from_seq >= 1`,
    /// and non-regressive expiry `expires_at_mono_ms >= created_mono_ms`).
    pub fn validate(&self) -> Result<(), JournalMaintenanceError> {
        if self.pin_id.trim().is_empty()
            || self.pin_id.len() > MAX_RETENTION_PIN_ID_BYTES
            || self.pin_id.chars().any(char::is_control)
        {
            return Err(JournalMaintenanceError::InvalidPin(
                "pin_id must be 1..=128 non-blank control-free UTF-8 bytes".to_owned(),
            ));
        }
        if self.retain_from_seq == 0 {
            return Err(JournalMaintenanceError::InvalidPin(
                "retain_from_seq must be >= 1".to_owned(),
            ));
        }
        if let Some(exp) = self.expires_at_mono_ms
            && exp < self.created_mono_ms
        {
            return Err(JournalMaintenanceError::InvalidPin(
                "expires_at_mono_ms must be >= created_mono_ms".to_owned(),
            ));
        }
        Ok(())
    }

    /// Return `true` iff this pin actively blocks pruning at monotonic tick `now_mono_ms`.
    ///
    /// Fails closed on clock regression: whenever `now_mono_ms < created_mono_ms`,
    /// the pin is ALWAYS treated as active regardless of `expires_at_mono_ms`.
    #[must_use]
    pub const fn is_active_at(&self, now_mono_ms: u64) -> bool {
        if now_mono_ms < self.created_mono_ms {
            return true;
        }
        match self.expires_at_mono_ms {
            None => true,
            Some(exp) => now_mono_ms < exp,
        }
    }
}

/// Summary report returned after verifiable prefix pruning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PruneReport {
    /// Journal genesis identifier.
    pub journal_id: JournalId,
    /// Deterministic prune tombstone identifier.
    pub tombstone_id: PruneTombstoneId,
    /// Sequence through which entries were physically pruned (`1..=pruned_through_seq`).
    pub pruned_through_seq: u64,
    /// First retained sequence number (`pruned_through_seq + 1`).
    pub retained_from_seq: u64,
    /// Optional anchor `JournalCheckpoint` envelope ID.
    pub anchor_checkpoint_id: Option<EnvelopeId>,
    /// Entry envelope ID at `pruned_through_seq`.
    pub anchor_entry_id: EnvelopeId,
    /// Chain accumulator hash at `pruned_through_seq`.
    pub anchor_chain_acc_hash: [u8; DIGEST_BYTES],
    /// Authorizing witness epoch.
    pub witness_epoch: u64,
    /// Number of entries physically deleted from `gj_entries_v1`.
    pub entries_deleted: u64,
    /// Number of index rows physically deleted from `gj_by_writer_prev_v1`.
    pub index_rows_deleted: u64,
    /// Distinct `BlobObjectV1` envelope IDs referenced by physically deleted entries.
    pub pruned_blob_refs: Vec<EnvelopeId>,
}

/// Outcome returned by [`super::GraphJournalMaintenanceStore::prune_prefix_before_checkpoint`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PruneOutcome {
    /// Prefix was newly compacted and the tombstone committed atomically.
    Pruned(PruneReport),
    /// Identical canonical prune tombstone was already committed (idempotent).
    AlreadyPruned(PruneReport),
}

/// Detailed store-level fork inspection wrapping [`ForkInspectionReport`] with
/// local high-water compatibility and active writer fences.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreForkInspection {
    /// Pure `id-core` deterministic fork inspection report.
    pub report: ForkInspectionReport,
    /// Running `chain_acc_hash` at `report.common_ancestor_id` (needed by `verify_fork_resolution`).
    pub common_ancestor_chain_acc: [u8; DIGEST_BYTES],
    /// Local high-water pin stored for this journal, if any.
    pub local_high_water: Option<JournalHighWater>,
    /// True iff selecting Branch A is compatible with `local_high_water`.
    pub branch_a_compatible_with_hw: bool,
    /// True iff selecting Branch B is compatible with `local_high_water`.
    pub branch_b_compatible_with_hw: bool,
    /// Currently active writer-set epoch prior to reconciliation.
    pub active_writer_epoch: u64,
    /// Already-fenced writer keys for this journal.
    pub active_fenced_writers: BTreeSet<[u8; 32]>,
}

/// Byte-for-byte archived envelope preserved from the losing branch of a fork.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchivedForkEntry {
    /// Journal genesis identifier.
    pub journal_id: JournalId,
    /// Resolution identifier that archived this entry.
    pub resolution_id: ForkResolutionId,
    /// Canonical fork proof digest.
    pub fork_proof_digest: [u8; DIGEST_BYTES],
    /// Sequence number of the archived entry.
    pub seq: u64,
    /// Envelope ID of the archived entry.
    pub entry_id: EnvelopeId,
    /// Ed25519 verifying key that signed the archived entry.
    pub signer_key: [u8; 32],
    /// Verbatim signed canonical envelope bytes preserved for audit/reintegration.
    pub envelope_bytes: Vec<u8>,
}

/// Durable receipt returned by [`super::GraphJournalMaintenanceStore::reconcile_fork`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReconcileReceipt {
    /// Journal genesis identifier.
    pub journal_id: JournalId,
    /// Deterministic resolution identifier.
    pub resolution_id: ForkResolutionId,
    /// Canonical fork proof digest.
    pub fork_proof_digest: [u8; DIGEST_BYTES],
    /// Fork sequence number.
    pub fork_seq: u64,
    /// Branch selected to survive.
    pub surviving_branch: ForkBranchSelector,
    /// Root entry ID of the winning branch.
    pub winning_entry_id: EnvelopeId,
    /// Head entry ID of the winning branch before reintegration entries.
    pub winning_head_id: EnvelopeId,
    /// Head sequence number of the winning branch before reintegration entries.
    pub winning_head_seq: u64,
    /// Chain accumulator hash at `winning_head_id`.
    pub winning_chain_acc_hash: [u8; DIGEST_BYTES],
    /// Root entry ID of the archived losing branch.
    pub losing_entry_id: EnvelopeId,
    /// Fenced equivocating writer key.
    pub fenced_signer: [u8; 32],
    /// Active writer-set epoch after reconciliation.
    pub successor_epoch: u64,
    /// Entry IDs archived byte-for-byte into `gj_fork_archive_v1`.
    pub archived_entry_ids: Vec<EnvelopeId>,
    /// Reintegration successor entry IDs newly committed into active replay.
    pub reintegration_entry_ids: Vec<EnvelopeId>,
}

/// Outcome returned by [`super::GraphJournalMaintenanceStore::reconcile_fork`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReconcileOutcome {
    /// Fork was newly reconciled, losing branch archived, writer fenced, and journal unfrozen.
    Reconciled(ReconcileReceipt),
    /// Identical canonical resolution and reintegration entries were already committed.
    AlreadyReconciled(ReconcileReceipt),
}

/// Typed fail-closed error returned by [`super::GraphJournalMaintenanceStore`].
#[derive(Debug, Error)]
pub enum JournalMaintenanceError {
    /// Underlying `GraphJournalStore` error.
    #[error("journal store error: {0}")]
    Store(#[from] GraphJournalStoreError),

    /// Underlying `id.journal/v1` contract error.
    #[error("journal contract error: {0}")]
    Journal(#[from] JournalError),

    /// Underlying signed envelope error.
    #[error("signed envelope error: {0}")]
    Envelope(#[from] EnvelopeError),

    /// Underlying witness handover / prefix prune error.
    #[error("handover/prune verification error: {0}")]
    Handover(#[from] HandoverError),

    /// Underlying fork reconciliation error.
    #[error("fork reconciliation error: {0}")]
    Reconcile(#[from] ReconcileError),

    /// Canonical CBOR encoding or decoding error.
    #[error("canonical CBOR error: {0}")]
    Cbor(#[from] CborError),

    /// Blob GC barrier registration error.
    #[error("blob GC barrier error: {0}")]
    GcBarrier(#[from] BlobGcBarrierError),

    /// Referenced journal genesis was not found in the store.
    #[error("journal genesis not found: {0:?}")]
    GenesisNotFound(JournalId),

    /// Operation is unsupported for the journal's [`id_core::graph::journal::JournalMode`].
    #[error("journal mode mismatch: {0}")]
    ModeMismatch(String),

    /// Conflicting maintenance record already exists at the same epoch, seq, or fork proof.
    #[error("conflicting maintenance record: {0}")]
    Conflict(String),

    /// Handover or prune was refused because the journal is currently forked.
    #[error("journal {journal_id:?} is currently forked at seq {fork_seq}; reconcile first")]
    JournalForked {
        /// Journal genesis identifier.
        journal_id: JournalId,
        /// Sequence number of the unresolved fork.
        fork_seq: u64,
    },

    /// Fork inspection or reconciliation was called on a journal that is not forked.
    #[error("journal {0:?} is not forked")]
    JournalNotForked(JournalId),

    /// Active retention pin blocks pruning the requested prefix.
    #[error(
        "prefix through seq {requested_prune_seq} is pinned by `{pin_id}` ({reason:?}, retain_from_seq={retain_from_seq})"
    )]
    PrefixPinned {
        /// Blocking pin identifier.
        pin_id: String,
        /// Blocking pin hold reason.
        reason: JournalPinReason,
        /// Lowest sequence number held by the pin.
        retain_from_seq: u64,
        /// Requested `pruned_through_seq`.
        requested_prune_seq: u64,
    },

    /// Requested prune sequence regresses behind an already committed prune tombstone.
    #[error(
        "prune regression: requested pruned_through_seq {requested_seq} < existing {existing_seq}"
    )]
    PruneRegression {
        /// Already committed prune boundary.
        existing_seq: u64,
        /// Regressive requested prune boundary.
        requested_seq: u64,
    },

    /// Requested prune prefix lacks a verified anchor checkpoint or chain coverage.
    #[error("uncheckpointed or unverified prune prefix: {0}")]
    UncheckpointedPrefix(String),

    /// Retention pin parameters failed validation.
    #[error("invalid retention pin: {0}")]
    InvalidPin(String),

    /// Supplied reintegration entries failed validation against the resolution or writer set.
    #[error("invalid reintegration entries: {0}")]
    InvalidReintegration(String),

    /// On-disk maintenance record failed canonical decode or key-matches-body tamper check.
    #[error("corrupt maintenance record: {0}")]
    CorruptRecord(String),
}
