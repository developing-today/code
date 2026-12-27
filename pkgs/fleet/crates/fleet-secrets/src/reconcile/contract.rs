//! Reconciliation-only contracts (REC-01a, step 1 of the
//! fleet-reconciliation plan for #9159).
//!
//! This module **re-exports** the canonical model/provider types
//! from [`crate::model`] and [`crate::provider`]; it defines no
//! competing canonical Credential/provider model. What it adds is
//! reconciliation-specific: encrypted artifact references, the
//! verified item base vs the separate scope watermark, the
//! immutable plan and its approval, the public event/receipt schema
//! types, and the history/journal/checkpoint/outbox/restore ports
//! later steps implement behind these signatures.
//!
//! Everything here is a contract: no provider calls, no storage, no
//! live entrypoint. Synthetic fixtures only.

use sha2::{Digest, Sha256};

pub use crate::model::{
    FieldValue, GuardLevel, LogicalId, MappingVersion, NativeBinding, NativeId, Observation,
    PolicyVersion, Revision, ScopeEpoch, ScopeId,
};
pub use crate::provider::{
    FakeCall, FakeProvider, FaultHook, GenericPutPort, NativeUpdatePort, NativeUpdateRequest,
    ProviderError,
};

/// The AEAD suite pinned for encrypted reconciliation artifacts:
/// AES-256-GCM, via the workspace's existing audited `aes-gcm`
/// dependency (already locked for other fleet crates). Step 1 pins
/// the suite as a type so later steps cannot invent a different
/// backend; step 5 owns the journal implementation behind it.
pub type ArtifactCipher = aes_gcm::Aes256Gcm;

/// The stable name of the pinned artifact cipher suite.
pub const ARTIFACT_CIPHER_NAME: &str = "AES-256-GCM";

/// A reference to an encrypted artifact (a protected payload, a
/// history snapshot, a checkpoint). Carries identity and integrity
/// only: the artifact ID, the SHA-256 hex digest of the *ciphertext*
/// (hashes of plaintext values are forbidden in reconciliation
/// evidence), and the cipher suite name. Never a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncryptedArtifactRef {
    pub artifact_id: String,
    pub ciphertext_sha256: String,
    pub cipher: &'static str,
}

impl EncryptedArtifactRef {
    pub fn new(artifact_id: impl Into<String>, ciphertext_sha256: impl Into<String>) -> Self {
        EncryptedArtifactRef {
            artifact_id: artifact_id.into(),
            ciphertext_sha256: ciphertext_sha256.into(),
            cipher: ARTIFACT_CIPHER_NAME,
        }
    }
}

/// Proof that one peer's native item was read back and matched its
/// binding: exact native ID, the revision observed, and the field
/// catalog digest the readback projected. A readback proof is
/// evidence, not a guard upgrade.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadbackProof {
    pub binding: NativeBinding,
    pub field_catalog_digest: String,
}

/// A verified item base: the durable per-item baseline a plan is
/// made against. Binds the logical ID, **both** peers' native
/// ID/revision evidence, the scope epoch, mapping/policy versions,
/// the encrypted payload reference, the durable event prefix
/// length, and both peers' readback proofs.
///
/// Item identity and scope identity are separate invariants: the
/// base names a [`LogicalId`]; the scope watermark
/// ([`ScopeWatermark`]) names a [`ScopeId`] and advances on scope
/// completeness alone. Neither is constructible from the other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedItemBase {
    pub logical_id: LogicalId,
    pub source: NativeBinding,
    pub target: NativeBinding,
    pub scope_epoch: ScopeEpoch,
    pub mapping_version: MappingVersion,
    pub policy_version: PolicyVersion,
    pub payload_ref: EncryptedArtifactRef,
    /// Number of durable journal events this base rests on (the
    /// event prefix). Item-level: advances per item, never when a
    /// scope watermark moves.
    pub event_prefix_len: u64,
    pub source_readback: ReadbackProof,
    pub target_readback: ReadbackProof,
}

/// The scope completeness watermark: a *separate* object from any
/// item base. It advances only when the entire declared scope is
/// fully resolved (acceptance obligation P09); partial or per-item
/// progress never moves it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopeWatermark {
    pub scope_id: ScopeId,
    pub scope_epoch: ScopeEpoch,
    /// The durable event prefix the completeness claim rests on.
    pub complete_event_prefix_len: u64,
}

/// One exact effect a plan may perform. Effects are enumerated, not
/// free-form: a plan that cannot name its effects cannot be
/// approved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlannedEffect {
    /// Create the exact-ID counterpart for an approved new addition
    /// (additive; never a title-based upsert).
    CreateCounterpart { logical_id: LogicalId },
    /// Guarded in-place update of one field on one native item.
    UpdateNativeField {
        binding: NativeBinding,
        field_id: String,
    },
    /// Guarded in-place retirement, only after mirrored history is
    /// verified.
    RetireInPlace { binding: NativeBinding },
    /// Create only the missing required history replica.
    BackfillHistory {
        logical_id: LogicalId,
        destination: String,
    },
}

impl PlannedEffect {
    /// Canonical one-line rendering used by the plan digest. Field
    /// order is fixed here; the digest is over this rendering, so
    /// any effect drift changes the digest.
    fn canonical_line(&self) -> String {
        match self {
            PlannedEffect::CreateCounterpart { logical_id } => {
                format!("create-counterpart:{}", logical_id.as_str())
            }
            PlannedEffect::UpdateNativeField { binding, field_id } => format!(
                "update-native-field:{}:{}:{}",
                binding.native_id.as_str(),
                binding.revision.as_str(),
                field_id
            ),
            PlannedEffect::RetireInPlace { binding } => format!(
                "retire-in-place:{}:{}",
                binding.native_id.as_str(),
                binding.revision.as_str()
            ),
            PlannedEffect::BackfillHistory {
                logical_id,
                destination,
            } => format!("backfill-history:{}:{}", logical_id.as_str(), destination),
        }
    }
}

/// An immutable reconciliation plan. Fields are private and set
/// only at construction; there are no setters, so an approved plan
/// cannot drift — any change is a new plan with a new digest
/// (approval digest drift refuses apply, T07).
///
/// The plan binds: exact effects, source/target revisions (via the
/// effects' bindings plus the base revisions below), the field
/// catalog, required history destinations, an effect-count bound,
/// an expiry epoch, and the mapping/policy/scope versions. **No
/// timestamp is a truth-selection input** anywhere in the plan:
/// expiry is an epoch counter, and field winners are never chosen
/// by time (that decision lives in the step-3 planner's truth
/// table, which has no clock input).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    plan_id: String,
    logical_id: LogicalId,
    effects: Vec<PlannedEffect>,
    field_catalog: Vec<String>,
    history_destinations: Vec<String>,
    max_effects: u32,
    expires_at_epoch: u64,
    scope_epoch: ScopeEpoch,
    mapping_version: MappingVersion,
    policy_version: PolicyVersion,
}

impl Plan {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        plan_id: impl Into<String>,
        logical_id: LogicalId,
        effects: Vec<PlannedEffect>,
        field_catalog: Vec<String>,
        history_destinations: Vec<String>,
        max_effects: u32,
        expires_at_epoch: u64,
        scope_epoch: ScopeEpoch,
        mapping_version: MappingVersion,
        policy_version: PolicyVersion,
    ) -> Plan {
        Plan {
            plan_id: plan_id.into(),
            logical_id,
            effects,
            field_catalog,
            history_destinations,
            max_effects,
            expires_at_epoch,
            scope_epoch,
            mapping_version,
            policy_version,
        }
    }

    pub fn plan_id(&self) -> &str {
        &self.plan_id
    }

    pub fn effects(&self) -> &[PlannedEffect] {
        &self.effects
    }

    /// True when the plan's effect count exceeds its own bound.
    pub fn exceeds_bounds(&self) -> bool {
        self.effects.len() > self.max_effects as usize
    }

    /// The canonical byte rendering the approval digest is taken
    /// over. Deterministic: fixed field order, effects in plan
    /// order, catalog/destinations sorted (they are sets).
    pub fn canonical_bytes(&self) -> Vec<u8> {
        let mut out = String::new();
        out.push_str("fleet-recon-plan/1\n");
        out.push_str(&format!("plan:{}\n", self.plan_id));
        out.push_str(&format!("item:{}\n", self.logical_id.as_str()));
        for effect in &self.effects {
            out.push_str(&format!("effect:{}\n", effect.canonical_line()));
        }
        let mut catalog = self.field_catalog.clone();
        catalog.sort();
        for field in catalog {
            out.push_str(&format!("field:{field}\n"));
        }
        let mut dests = self.history_destinations.clone();
        dests.sort();
        for dest in dests {
            out.push_str(&format!("history:{dest}\n"));
        }
        out.push_str(&format!("max-effects:{}\n", self.max_effects));
        out.push_str(&format!("expires-at-epoch:{}\n", self.expires_at_epoch));
        out.push_str(&format!("scope-epoch:{}\n", self.scope_epoch.0));
        out.push_str(&format!("mapping:{}\n", self.mapping_version.0));
        out.push_str(&format!("policy:{}\n", self.policy_version.0));
        out.into_bytes()
    }

    /// SHA-256 hex digest of [`Plan::canonical_bytes`].
    pub fn digest(&self) -> String {
        let digest = Sha256::digest(self.canonical_bytes());
        let mut hex = String::with_capacity(64);
        for byte in digest.iter() {
            hex.push_str(&format!("{byte:02x}"));
        }
        hex
    }

    /// Verify an approval against this plan: the approval must name
    /// this plan's exact current digest. Any drift refuses.
    pub fn verify_approval(&self, approval: &PlanApproval) -> bool {
        approval.plan_digest == self.digest() && approval.plan_id == self.plan_id
    }
}

/// A reviewed approval of one exact plan digest. Approving a plan
/// approves its digest, not its topic: a changed plan needs a new
/// approval.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanApproval {
    pub plan_id: String,
    pub plan_digest: String,
    pub approver: String,
}

/// The public event schema version for reconciliation journal
/// events. Step 5 implements the journal behind this schema; the
/// version is pinned here so every step agrees on it.
pub const EVENT_SCHEMA_VERSION: u32 = 1;

/// The kinds of public reconciliation events (schema v1). The
/// allowlist is closed: an event kind not listed here cannot be
/// journaled, and no kind carries a secret value — payloads are
/// artifact references and digests only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    RunCreated,
    ItemObserved,
    PlanApproved,
    HistoryIntent,
    HistoryCreated,
    HistoryVerified,
    WriteIntent,
    WriteAccepted,
    ReadbackVerified,
    ItemCheckpointed,
    OutboxDelivered,
    RunCompleted,
}

impl EventKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            EventKind::RunCreated => "run_created",
            EventKind::ItemObserved => "item_observed",
            EventKind::PlanApproved => "plan_approved",
            EventKind::HistoryIntent => "history_intent",
            EventKind::HistoryCreated => "history_created",
            EventKind::HistoryVerified => "history_verified",
            EventKind::WriteIntent => "write_intent",
            EventKind::WriteAccepted => "write_accepted",
            EventKind::ReadbackVerified => "readback_verified",
            EventKind::ItemCheckpointed => "item_checkpointed",
            EventKind::OutboxDelivered => "outbox_delivered",
            EventKind::RunCompleted => "run_completed",
        }
    }
}

/// One public journal event (schema v1 shape). Value-free: the only
/// payload is an optional encrypted artifact reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventRecord {
    pub event_id: String,
    pub run_id: String,
    pub kind: EventKind,
    pub item: Option<LogicalId>,
    pub artifact_ref: Option<EncryptedArtifactRef>,
}

/// How one external operation ended, as recorded in its receipt.
/// `UnknownOutcome` is a first-class terminal-for-now state: it is
/// reconciled by lookup, never by blind retry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceiptOutcome {
    Accepted,
    Verified,
    UnknownOutcome,
    Refused,
}

impl ReceiptOutcome {
    pub fn as_str(&self) -> &'static str {
        match self {
            ReceiptOutcome::Accepted => "accepted",
            ReceiptOutcome::Verified => "verified",
            ReceiptOutcome::UnknownOutcome => "unknown_outcome",
            ReceiptOutcome::Refused => "refused",
        }
    }
}

/// The public receipt for one operation: binds the operation's
/// deterministic key to its outcome and, where one exists, the
/// native binding the effect landed on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperationReceipt {
    pub operation_id: String,
    pub outcome: ReceiptOutcome,
    pub binding: Option<NativeBinding>,
}

/// A value-free port failure for the reconciliation storage ports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortError(pub String);

impl std::fmt::Display for PortError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "reconciliation port error: {}", self.0)
    }
}

impl std::error::Error for PortError {}

/// The append-only journal port (implemented by step 5). Appending
/// returns the durable prefix length the event landed at; an append
/// failure must prevent the effect it precedes.
pub trait JournalPort {
    fn append(&self, event: &EventRecord) -> Result<u64, PortError>;
    fn prefix_len(&self) -> Result<u64, PortError>;
}

/// The mirrored-history port (implemented by step 7). Creating a
/// history copy is per-destination and deterministic-keyed; the
/// port never overwrites an existing verified copy.
pub trait HistoryPort {
    fn create_history_copy(
        &self,
        item: &LogicalId,
        destination: &str,
        snapshot: &EncryptedArtifactRef,
    ) -> Result<OperationReceipt, PortError>;
    fn verify_history_copy(
        &self,
        item: &LogicalId,
        destination: &str,
    ) -> Result<Option<ReadbackProof>, PortError>;
}

/// The per-item checkpoint port (implemented by step 9). A
/// checkpoint commits an item base against a durable event prefix;
/// orphaned artifacts are not authority — only a committed
/// checkpoint is.
pub trait CheckpointPort {
    fn commit_item_base(&self, base: &VerifiedItemBase) -> Result<(), PortError>;
    fn load_item_base(&self, item: &LogicalId) -> Result<Option<VerifiedItemBase>, PortError>;
}

/// The metadata outbox port (implemented by step 5). Delivery is
/// deduplicated by event ID at the sink; outbox lag never replays
/// provider effects.
pub trait OutboxPort {
    fn enqueue(&self, event: &EventRecord) -> Result<(), PortError>;
    fn pending_count(&self) -> Result<u64, PortError>;
}

/// The isolated-restore port (implemented by step 10). Restore is
/// into an isolated synthetic target only; this port has no live
/// provider handle by construction.
pub trait RestorePort {
    fn verify_backup_manifest(
        &self,
        manifest: &EncryptedArtifactRef,
    ) -> Result<ReadbackProof, PortError>;
    fn restore_isolated(
        &self,
        manifest: &EncryptedArtifactRef,
    ) -> Result<ScopeWatermark, PortError>;
}
