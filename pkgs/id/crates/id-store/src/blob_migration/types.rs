//! Durable migration state, record, pin, and error types for
//! `id-store::blob_migration` (`IDEA-0654`, `IDEA-0450`, `IDEA-0519`).

use id_core::canonical_cbor::CborError;
use id_core::graph::blob_migration::{
    BlobMigrationError, BlobMigrationPlan, BlobMigrationReceipt, MigrationPlanId, ResidencyWaiver,
};
use id_core::id_shape::ContentId;
use id_core::signed_envelope::EnvelopeId;
use thiserror::Error;

use crate::blob_object_store::BlobObjectStoreError;
use crate::graph_gc::BlobGcBarrierError;

/// Maximum UTF-8 byte length for a migration abort reason (`1..=256`).
pub const MAX_ABORT_REASON_BYTES: usize = 256;

/// Lifecycle state of a durable blob migration plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MigrationState {
    /// Plan validated and persisted; source blob is pinned against GC.
    Planned,
    /// Target ciphertext, target envelope, `id/succeeds` edge, and receipt are
    /// staged in `blob_migration_staged_v1` (isolated from live blob tables);
    /// both source and target are pinned.
    Staged,
    /// Target envelope, payload, `id/succeeds` edge, and signed receipt have
    /// been atomically committed in one `redb::WriteTransaction`; both source
    /// and target remain pinned until post-commit unpin.
    Committed,
    /// Post-commit migration pins have been released while preserving the
    /// committed receipt forever for idempotent replay.
    SourceUnpinned,
    /// Migration aborted from `Planned` or `Staged`; staged data and migration
    /// pins are deleted while leaving source blob, ciphertext, and non-migration
    /// pins untouched.
    Aborted,
}

impl MigrationState {
    /// Canonical wire string representation stored in `redb`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Planned => "planned",
            Self::Staged => "staged",
            Self::Committed => "committed",
            Self::SourceUnpinned => "source_unpinned",
            Self::Aborted => "aborted",
        }
    }

    /// Parse a canonical wire state tag.
    #[must_use]
    pub fn from_str_tag(tag: &str) -> Option<Self> {
        match tag {
            "planned" => Some(Self::Planned),
            "staged" => Some(Self::Staged),
            "committed" => Some(Self::Committed),
            "source_unpinned" => Some(Self::SourceUnpinned),
            "aborted" => Some(Self::Aborted),
            _ => None,
        }
    }
}

/// Active migration retention pin stored durably in `blob_migration_pins_v1`
/// across `Planned`, `Staged`, and `Committed` states.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveMigrationPin {
    /// Migration plan identifier.
    pub plan_id: MigrationPlanId,
    /// Active state (`Planned`, `Staged`, or `Committed`).
    pub state: MigrationState,
    /// Pinned source blob envelope ID.
    pub source_blob_id: EnvelopeId,
    /// Pinned source payload content ID.
    pub source_content_id: ContentId,
    /// Pinned target blob envelope ID (`Some` in `Staged | Committed`).
    pub target_blob_id: Option<EnvelopeId>,
    /// Pinned target payload content ID (`Some` in `Staged | Committed`).
    pub target_content_id: Option<ContentId>,
    /// Caller monotonic timestamp (`ms`) of the last pin update.
    pub updated_mono_ms: u64,
}

/// Decoded and verified durable migration record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MigrationRecord {
    /// Deterministic migration plan identifier.
    pub plan_id: MigrationPlanId,
    /// Current lifecycle state.
    pub state: MigrationState,
    /// Verified signed [`BlobMigrationPlan`].
    pub plan: BlobMigrationPlan,
    /// Optional verified signed [`ResidencyWaiver`].
    pub waiver: Option<ResidencyWaiver>,
    /// Source `id.blob/v1` envelope ID.
    pub source_blob_id: EnvelopeId,
    /// Source payload content ID.
    pub source_content_id: ContentId,
    /// Target `id.blob/v1` envelope ID (`Some` once staged/committed).
    pub target_blob_id: Option<EnvelopeId>,
    /// Target payload content ID (`Some` once staged/committed).
    pub target_content_id: Option<ContentId>,
    /// Signed [`BlobMigrationReceipt`] (`Some` in `Committed | SourceUnpinned`).
    pub receipt: Option<BlobMigrationReceipt>,
    /// Caller monotonic tick (`ms`) at creation.
    pub created_mono_ms: u64,
    /// Caller monotonic tick (`ms`) at last state transition.
    pub updated_mono_ms: u64,
    /// Human-readable abort reason (`Some` iff `Aborted`).
    pub abort_reason: Option<String>,
}

/// Outcome of calling [`super::BlobMigrationStore::unpin_source`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnpinSourceOutcome {
    /// Active migration pins were released and state moved `Committed -> SourceUnpinned`.
    Unpinned,
    /// Migration was already in `SourceUnpinned` (idempotent no-op).
    AlreadyUnpinned,
}

/// Typed fail-closed errors returned by [`super::BlobMigrationStore`].
#[derive(Debug, Error)]
pub enum BlobMigrationStoreError {
    /// Underlying `redb` storage error.
    #[error("blob migration storage error: {0}")]
    Storage(String),
    /// Underlying [`crate::blob_object_store::BlobObjectStore`] error.
    #[error("blob object store error: {0}")]
    Store(#[from] BlobObjectStoreError),
    /// Core cryptographic or policy migration contract error.
    #[error("blob migration error: {0}")]
    Migration(#[from] BlobMigrationError),
    /// Canonical CBOR decode/encode error on durable state.
    #[error("canonical CBOR error: {0}")]
    Cbor(#[from] CborError),
    /// Requested migration plan ID does not exist in durable storage.
    #[error("blob migration {0} not found")]
    MigrationNotFound(MigrationPlanId),
    /// Source blob envelope referenced by plan is absent from storage.
    #[error("source blob object {0:?} not found in store")]
    SourceBlobNotFound(EnvelopeId),
    /// Source payload bytes referenced by plan are absent from storage.
    #[error("source payload bytes {0:?} not found in store")]
    SourcePayloadNotFound(ContentId),
    /// Conflicting plan or staged artifact bytes observed for an existing `plan_id`.
    #[error("conflict on migration {plan_id}: {detail}")]
    Conflict {
        /// Plan identifier experiencing the conflict.
        plan_id: MigrationPlanId,
        /// Human-readable conflict detail.
        detail: String,
    },
    /// Attempted an illegal migration state machine transition.
    #[error("invalid state transition for {plan_id}: {from:?} -> {to:?}")]
    InvalidStateTransition {
        /// Plan identifier.
        plan_id: MigrationPlanId,
        /// Current persisted state.
        from: MigrationState,
        /// Attempted target state.
        to: MigrationState,
    },
    /// Another in-flight (`Planned` or `Staged`) migration already owns `source_blob_id`.
    #[error(
        "concurrent active migration {active_plan_id} already in flight for source {source_blob_id:?}"
    )]
    ConcurrentMigrationActive {
        /// Contested source blob envelope ID.
        source_blob_id: EnvelopeId,
        /// Already-active migration plan ID.
        active_plan_id: MigrationPlanId,
    },
    /// Abort reason was empty, whitespace-only, > 256 bytes, or carried control chars.
    #[error("abort reason must be 1..=256 non-blank control-free bytes")]
    InvalidAbortReason,
    /// On-disk migration record or staged artifact failed integrity validation.
    #[error("corrupt migration state on disk: {detail}")]
    CorruptRecord {
        /// Integrity check failure detail.
        detail: String,
    },
    /// GC barrier update error while syncing migration pins.
    #[error("GC barrier sync error: {0}")]
    Barrier(#[from] BlobGcBarrierError),
}
