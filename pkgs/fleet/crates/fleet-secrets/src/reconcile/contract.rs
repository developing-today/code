//! Reconciliation-specific contracts (REC-01), owned by REC step 1
//! (#18363). This module re-exports the canonical [`crate::model`]
//! and [`crate::provider`] types — it defines no competing model —
//! and adds only what is reconciliation-specific: encrypted artifact
//! references in plan/event shapes, the immutable plan/approval
//! binding, the public event/receipt schema types, the
//! history/journal/checkpoint/outbox/restore ports (signatures only;
//! step 5 implements validation/storage behind them), and the
//! bounded fake fault hooks later steps inject through.

use sha2::{Digest, Sha256};

pub use crate::model::{
    EncryptedRef, FieldState, FieldValue, GuardLevel, ItemSnapshot, LogicalId, MappingVersion,
    NativeBinding, Observation, Peer, PolicyVersion, ReadbackProof, Revision, ScopeEpoch, ScopeId,
    ScopeWatermark, VerifiedItemBase,
};
pub use crate::provider::{Call, FakeProvider, NativeProvider, ProviderError};

/// Why a contract-level operation refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContractError {
    /// The plan's recomputed digest differs from the approved one:
    /// approval drift refuses apply, always.
    ApprovalDigestDrift,
    /// A required observation was inaccessible/unknown/unsupported.
    Held,
    /// The port is a step-1 signature only; its owning step has not
    /// implemented it yet.
    NotImplemented,
}

impl std::fmt::Display for ContractError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ContractError::ApprovalDigestDrift => {
                f.write_str("plan digest differs from the approved digest")
            }
            ContractError::Held => f.write_str("held on an unresolved observation"),
            ContractError::NotImplemented => {
                f.write_str("port not implemented by its owning step yet")
            }
        }
    }
}

impl std::error::Error for ContractError {}

/// The authority a plan's effects rest on. Deletion authority is a
/// typed, explicit, reviewed decision — never an inferred scan
/// property (no absence, error, or ACL filtering creates it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Authority {
    /// Two records paired by strong native/global binding evidence.
    StrongNativeBinding,
    /// A human/agent-reviewed explicit match of two records.
    ReviewedMatch,
    /// A reviewed, explicit deletion confirmation for one item.
    ReviewedDeletion { logical_id: LogicalId },
}

/// One exact effect a plan binds. Plans bind effects exhaustively:
/// anything not listed does not happen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Create the counterpart of a genuinely new item (additive).
    CreateCounterpart { logical_id: LogicalId },
    /// Update one catalogued field on the target peer, in place.
    UpdateField {
        logical_id: LogicalId,
        field_id: String,
    },
    /// Retire an item in place into mirrored dated history. Never a
    /// physical delete; no such operation exists in these contracts.
    RetireInPlace { logical_id: LogicalId },
    /// Create only the missing replica of an existing history entry.
    BackfillHistory { logical_id: LogicalId },
}

/// An immutable plan: exact effects, source/target revisions, field
/// catalog IDs, required history destinations, counts/bounds,
/// expiry, authority, mapping/policy versions and scope. No
/// timestamp is a truth-selection input anywhere in a plan; the
/// expiry is a logical step bound, not a clock reading. Approval
/// binds the plan's digest: any drift refuses apply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub id: String,
    pub scope: ScopeId,
    pub scope_epoch: ScopeEpoch,
    pub mapping_version: MappingVersion,
    pub policy_version: PolicyVersion,
    pub authority: Authority,
    pub effects: Vec<Effect>,
    pub source_revision: Revision,
    pub target_revision: Revision,
    pub field_ids: Vec<String>,
    pub history_destinations: Vec<String>,
    pub max_effects: u32,
    pub expires_after_step: u64,
}

impl Plan {
    /// The canonical digest approval binds. Field order is fixed by
    /// this function; two plans with different effects, revisions,
    /// versions, authority, or bounds digest differently.
    pub fn digest(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(self.id.as_bytes());
        hasher.update(self.scope.0.as_bytes());
        hasher.update(self.scope_epoch.0.to_be_bytes());
        hasher.update(self.mapping_version.0.to_be_bytes());
        hasher.update(self.policy_version.0.to_be_bytes());
        hasher.update(format!("{:?}", self.authority).as_bytes());
        for effect in &self.effects {
            hasher.update(format!("{effect:?}").as_bytes());
        }
        hasher.update(self.source_revision.0.as_bytes());
        hasher.update(self.target_revision.0.as_bytes());
        for field in &self.field_ids {
            hasher.update(field.as_bytes());
        }
        for dest in &self.history_destinations {
            hasher.update(dest.as_bytes());
        }
        hasher.update(self.max_effects.to_be_bytes());
        hasher.update(self.expires_after_step.to_be_bytes());
        format!("{:x}", hasher.finalize())
    }

    /// Verify an approval against this plan. Approval is the digest
    /// a reviewer signed off on; drift refuses.
    pub fn verify_approval(&self, approved_digest: &str) -> Result<(), ContractError> {
        if self.digest() == approved_digest {
            Ok(())
        } else {
            Err(ContractError::ApprovalDigestDrift)
        }
    }

    /// A plan whose effects exceed its own bound is not executable.
    pub fn within_bounds(&self) -> bool {
        self.effects.len() <= self.max_effects as usize
    }
}

/// The public event schema type: metadata and encrypted references
/// only. Secret values, and hashes of secret values, never appear in
/// an event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventEnvelope {
    pub id: String,
    pub run_id: String,
    pub logical_id: LogicalId,
    pub kind: String,
    pub payload_ref: Option<EncryptedRef>,
}

/// The outcome recorded for one operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReceiptOutcome {
    /// Effect applied and read back at the recorded revision.
    Verified,
    /// Outcome unknown or observation unresolved: held, not retried
    /// blindly and never reported as success.
    Held,
    /// Refused before any provider request.
    Refused,
}

/// A receipt: the durable record that an operation was attempted and
/// exactly how it ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub operation_id: String,
    pub outcome: ReceiptOutcome,
    pub native_id: String,
    pub revision: Option<Revision>,
}

/// Bounded fault-injection points the fake seams expose to later
/// steps' tests. Deliberately a closed set: faults are injected at
/// contract boundaries, never by patching internals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaultHook {
    BeforeJournalAppend,
    BeforeEffect,
    BeforeReadback,
}

/// Journal port (signature only in step 1; step 5 owns the encrypted
/// frame/journal/anchor implementation behind it).
pub trait JournalPort {
    fn append(&mut self, event: &EventEnvelope) -> Result<(), ContractError>;
    fn prefix_len(&self, run_id: &str) -> u64;
}

/// Per-item checkpoint port (signature only; steps 2/9 own storage).
pub trait CheckpointPort {
    fn load(&self, logical_id: &LogicalId) -> Result<Option<VerifiedItemBase>, ContractError>;
    fn store(&mut self, base: &VerifiedItemBase) -> Result<(), ContractError>;
}

/// Mirrored-history port (signature only; step 7 owns it).
pub trait HistoryPort {
    fn destinations(&self, logical_id: &LogicalId) -> Vec<String>;
    fn has_verified_copy(&self, logical_id: &LogicalId, destination: &str) -> bool;
}

/// Metadata outbox port (signature only; step 5 owns it).
pub trait OutboxPort {
    fn enqueue(&mut self, event: &EventEnvelope) -> Result<(), ContractError>;
    fn pending(&self) -> u64;
}

/// Isolated-restore port (signature only; step 10 owns it).
pub trait RestorePort {
    fn verify_backup(&self, backup_ref: &EncryptedRef) -> Result<(), ContractError>;
}
