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

/// Escape line-breaking characters (`\`, `\n`, `\r`) so no field can inject
/// synthetic `plan:`/`item:`/`field:`/`history:`/`effect:` lines into
/// [`Plan::canonical_bytes`], while leaving normal single-line values intact.
fn escape_line_value(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(ch),
        }
    }
    out
}

/// Escape both line-breaking characters and the `:` field separator inside
/// multi-field [`PlannedEffect::canonical_line`] renderings so adjacent
/// fields cannot shift boundaries and collide digests.
fn escape_colon_field(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            ':' => out.push_str("\\x3a"),
            _ => out.push(ch),
        }
    }
    out
}

fn constant_time_eq_bytes(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

impl PlannedEffect {
    /// Canonical one-line rendering used by the plan digest. Field
    /// order is fixed here; the digest is over this rendering, so
    /// any effect drift changes the digest.
    fn canonical_line(&self) -> String {
        match self {
            PlannedEffect::CreateCounterpart { logical_id } => {
                format!(
                    "create-counterpart:{}",
                    escape_colon_field(logical_id.as_str())
                )
            }
            PlannedEffect::UpdateNativeField { binding, field_id } => format!(
                "update-native-field:{}:{}:{}",
                escape_colon_field(binding.native_id.as_str()),
                escape_colon_field(binding.revision.as_str()),
                escape_colon_field(field_id)
            ),
            PlannedEffect::RetireInPlace { binding } => format!(
                "retire-in-place:{}:{}",
                escape_colon_field(binding.native_id.as_str()),
                escape_colon_field(binding.revision.as_str())
            ),
            PlannedEffect::BackfillHistory {
                logical_id,
                destination,
            } => format!(
                "backfill-history:{}:{}",
                escape_colon_field(logical_id.as_str()),
                escape_colon_field(destination)
            ),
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
    /// order, catalog/destinations sorted and deduplicated (they are
    /// sets), and line-breaking characters escaped.
    pub fn canonical_bytes(&self) -> Vec<u8> {
        let mut out = String::new();
        out.push_str("fleet-recon-plan/1\n");
        out.push_str(&format!("plan:{}\n", escape_line_value(&self.plan_id)));
        out.push_str(&format!(
            "item:{}\n",
            escape_line_value(self.logical_id.as_str())
        ));
        for effect in &self.effects {
            out.push_str(&format!("effect:{}\n", effect.canonical_line()));
        }
        let mut catalog = self.field_catalog.clone();
        catalog.sort();
        catalog.dedup();
        for field in catalog {
            out.push_str(&format!("field:{}\n", escape_line_value(&field)));
        }
        let mut dests = self.history_destinations.clone();
        dests.sort();
        dests.dedup();
        for dest in dests {
            out.push_str(&format!("history:{}\n", escape_line_value(&dest)));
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

    /// Verify an approval against this plan: the plan must be within
    /// bounds, carry non-empty plan/approver identities, and match
    /// this plan's exact current digest in constant time. Any drift
    /// refuses.
    pub fn verify_approval(&self, approval: &PlanApproval) -> bool {
        if self.exceeds_bounds()
            || self.plan_id.trim().is_empty()
            || approval.approver.trim().is_empty()
            || approval.plan_id != self.plan_id
        {
            return false;
        }
        let expected = self.digest();
        constant_time_eq_bytes(approval.plan_digest.as_bytes(), expected.as_bytes())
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
/// opaque references and digests only.
///
/// Each kind serializes as the `action` of the reviewed
/// `reconciliation-event-v1.schema.json` (the design artifact from
/// #9159 / draft PR #9245, vendored beside this crate as
/// `reconciliation-event-v1.schema.json`). The mapping is bijective
/// once `outcome` is taken into account: `PlanApproved` is the
/// `sync_started` action with outcome `planned` (a plan approval is
/// the planned outcome of the run lifecycle, and no producer emits
/// it — it is retained for the report projection), while
/// `RunCreated` is `sync_started` with any other outcome.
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
    /// The schema-v1 `action` this kind serializes as.
    pub fn as_str(&self) -> &'static str {
        match self {
            EventKind::RunCreated => "sync_started",
            EventKind::ItemObserved => "discovered",
            EventKind::PlanApproved => "sync_started",
            EventKind::HistoryIntent => "history_intent",
            EventKind::HistoryCreated => "history_receipt",
            EventKind::HistoryVerified => "backup_verified",
            EventKind::WriteIntent => "write_intent",
            EventKind::WriteAccepted => "write_receipt",
            EventKind::ReadbackVerified => "verification_passed",
            EventKind::ItemCheckpointed => "checkpoint_committed",
            EventKind::OutboxDelivered => "outbox_receipt",
            EventKind::RunCompleted => "sync_completed",
        }
    }

    /// True when the schema permits a null `plan_digest` for this
    /// kind's action (the schema's observational-action list).
    pub fn is_observational(&self) -> bool {
        matches!(
            self,
            EventKind::RunCreated
                | EventKind::ItemObserved
                | EventKind::PlanApproved
                | EventKind::HistoryVerified
        )
    }

    /// True when the schema's effect-action rule applies: the event
    /// must carry `operation_id`, `idempotency_key`, `item_ref`,
    /// `target_binding_ref`, `direction` and a non-null
    /// `plan_digest`.
    pub fn is_effect(&self) -> bool {
        matches!(
            self,
            EventKind::HistoryIntent
                | EventKind::HistoryCreated
                | EventKind::WriteIntent
                | EventKind::WriteAccepted
        )
    }
}

/// The schema-v1 `outcome` of a reconciliation event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventOutcome {
    Observed,
    Planned,
    Accepted,
    Verified,
    Partial,
    NeedsReview,
    UnknownOutcome,
    Failed,
    Pending,
}

impl EventOutcome {
    pub fn as_str(&self) -> &'static str {
        match self {
            EventOutcome::Observed => "observed",
            EventOutcome::Planned => "planned",
            EventOutcome::Accepted => "accepted",
            EventOutcome::Verified => "verified",
            EventOutcome::Partial => "partial",
            EventOutcome::NeedsReview => "needs_review",
            EventOutcome::UnknownOutcome => "unknown_outcome",
            EventOutcome::Failed => "failed",
            EventOutcome::Pending => "pending",
        }
    }

    pub fn parse(name: &str) -> Option<EventOutcome> {
        Some(match name {
            "observed" => EventOutcome::Observed,
            "planned" => EventOutcome::Planned,
            "accepted" => EventOutcome::Accepted,
            "verified" => EventOutcome::Verified,
            "partial" => EventOutcome::Partial,
            "needs_review" => EventOutcome::NeedsReview,
            "unknown_outcome" => EventOutcome::UnknownOutcome,
            "failed" => EventOutcome::Failed,
            "pending" => EventOutcome::Pending,
            _ => return None,
        })
    }
}

/// The schema-v1 `data_class` of a reconciliation event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataClass {
    Ordinary,
    CaRoot,
    Recovery,
    Transient,
    PublicArtifact,
}

impl DataClass {
    pub fn as_str(&self) -> &'static str {
        match self {
            DataClass::Ordinary => "ordinary",
            DataClass::CaRoot => "ca-root",
            DataClass::Recovery => "recovery",
            DataClass::Transient => "transient",
            DataClass::PublicArtifact => "public-artifact",
        }
    }

    pub fn parse(name: &str) -> Option<DataClass> {
        Some(match name {
            "ordinary" => DataClass::Ordinary,
            "ca-root" => DataClass::CaRoot,
            "recovery" => DataClass::Recovery,
            "transient" => DataClass::Transient,
            "public-artifact" => DataClass::PublicArtifact,
            _ => return None,
        })
    }
}

/// The schema-v1 `direction` of an effect event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventDirection {
    LeftToRight,
    RightToLeft,
    Both,
    Local,
    None,
}

impl EventDirection {
    pub fn as_str(&self) -> &'static str {
        match self {
            EventDirection::LeftToRight => "left_to_right",
            EventDirection::RightToLeft => "right_to_left",
            EventDirection::Both => "both",
            EventDirection::Local => "local",
            EventDirection::None => "none",
        }
    }

    pub fn parse(name: &str) -> Option<EventDirection> {
        Some(match name {
            "left_to_right" => EventDirection::LeftToRight,
            "right_to_left" => EventDirection::RightToLeft,
            "both" => EventDirection::Both,
            "local" => EventDirection::Local,
            "none" => EventDirection::None,
            _ => return None,
        })
    }
}

/// The schema-v1 `sensitivity` of every reconciliation event.
pub const EVENT_SENSITIVITY: &str = "restricted-metadata";

/// The schema-v1 metadata a journal event carries beyond the
/// step-1 core (event / run / kind / item). Every value is an
/// opaque reference, a digest or a timestamp — never a secret
/// value. `Default` is the synthetic-fixture baseline: producers
/// override the fields their operation actually knows (operation
/// and idempotency keys, binding refs, plan digest, evidence).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventMeta {
    pub causal_event_ids: Vec<String>,
    pub occurred_at: String,
    pub observed_at: Option<String>,
    pub actor_ref: String,
    pub scope_epoch_id: String,
    pub plan_digest: Option<String>,
    pub policy_version: String,
    pub mapping_version: String,
    pub outcome: EventOutcome,
    pub data_class: DataClass,
    pub evidence_refs: Vec<String>,
    pub operation_id: Option<String>,
    pub idempotency_key: Option<String>,
    pub source_binding_ref: Option<String>,
    pub target_binding_ref: Option<String>,
    pub direction: Option<EventDirection>,
}

impl Default for EventMeta {
    fn default() -> Self {
        EventMeta {
            causal_event_ids: Vec::new(),
            occurred_at: "1970-01-01T00:00:00Z".to_string(),
            observed_at: None,
            actor_ref: "actor:reconciler".to_string(),
            scope_epoch_id: "epoch:genesis".to_string(),
            plan_digest: None,
            policy_version: "policy:v1".to_string(),
            mapping_version: "mapping:v1".to_string(),
            outcome: EventOutcome::Observed,
            data_class: DataClass::Ordinary,
            evidence_refs: Vec::new(),
            operation_id: None,
            idempotency_key: None,
            source_binding_ref: None,
            target_binding_ref: None,
            direction: None,
        }
    }
}

/// The deterministic synthetic-fixture plan digest for a run:
/// SHA-256 of the run's plan identity string. A digest of
/// canonical metadata only — never of a secret value. Production
/// producers with a real plan document hash that document instead.
pub fn synthetic_plan_digest(run_id: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(b"fleet-reconcile-plan-v1:");
    hasher.update(run_id.as_bytes());
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// One public journal event (schema v1 shape). Value-free: the
/// payload is opaque references and digests only; an encrypted
/// artifact is referenced through `meta.evidence_refs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventRecord {
    pub event_id: String,
    pub run_id: String,
    pub kind: EventKind,
    pub item: Option<LogicalId>,
    pub meta: EventMeta,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn base_plan(plan_id: &str, effects: Vec<PlannedEffect>, max_effects: u32) -> Plan {
        Plan::new(
            plan_id,
            LogicalId::new("item.alpha"),
            effects,
            vec!["password".to_string(), "username".to_string()],
            vec!["store-a".to_string()],
            max_effects,
            10,
            ScopeEpoch(2),
            MappingVersion(1),
            PolicyVersion(1),
        )
    }

    #[test]
    fn newline_injection_in_plan_fields_cannot_forge_canonical_lines_or_collide_digests() {
        let forged = Plan::new(
            "plan-1\nitem:item.victim",
            LogicalId::new("item.alpha"),
            vec![],
            vec!["username".to_string()],
            vec!["store-a".to_string()],
            4,
            10,
            ScopeEpoch(2),
            MappingVersion(1),
            PolicyVersion(1),
        );
        let bytes = forged.canonical_bytes();
        let text = std::str::from_utf8(&bytes).unwrap_or("");
        let item_lines: Vec<&str> = text.lines().filter(|l| l.starts_with("item:")).collect();
        assert_eq!(item_lines, vec!["item:item.alpha"]);

        let shifted = Plan::new(
            "plan-1",
            LogicalId::new("item.victim\nitem:item.alpha"),
            vec![],
            vec!["username".to_string()],
            vec!["store-a".to_string()],
            4,
            10,
            ScopeEpoch(2),
            MappingVersion(1),
            PolicyVersion(1),
        );
        assert_ne!(forged.digest(), shifted.digest());
    }

    #[test]
    fn colon_injection_in_effect_fields_cannot_collide_plan_digests() {
        let plan_a = base_plan(
            "plan-1",
            vec![PlannedEffect::UpdateNativeField {
                binding: NativeBinding::new(NativeId::new("a:b"), Revision::new("c")),
                field_id: "d".to_string(),
            }],
            4,
        );
        let plan_b = base_plan(
            "plan-1",
            vec![PlannedEffect::UpdateNativeField {
                binding: NativeBinding::new(NativeId::new("a"), Revision::new("b:c")),
                field_id: "d".to_string(),
            }],
            4,
        );
        assert_ne!(plan_a.digest(), plan_b.digest());
    }

    #[test]
    fn verify_approval_refuses_over_bound_plan_and_blank_approver() {
        let over_bound = base_plan(
            "plan-over",
            vec![
                PlannedEffect::CreateCounterpart {
                    logical_id: LogicalId::new("item.alpha"),
                },
                PlannedEffect::BackfillHistory {
                    logical_id: LogicalId::new("item.alpha"),
                    destination: "store-a".to_string(),
                },
            ],
            1,
        );
        assert!(over_bound.exceeds_bounds());
        let approval = PlanApproval {
            plan_id: "plan-over".to_string(),
            plan_digest: over_bound.digest(),
            approver: "reviewer".to_string(),
        };
        assert!(!over_bound.verify_approval(&approval));

        let valid_plan = base_plan("plan-ok", vec![], 1);
        let blank_approver = PlanApproval {
            plan_id: "plan-ok".to_string(),
            plan_digest: valid_plan.digest(),
            approver: "   ".to_string(),
        };
        assert!(!valid_plan.verify_approval(&blank_approver));
    }

    #[test]
    fn duplicate_catalog_and_history_entries_canonicalize_as_sets() {
        let with_dups = Plan::new(
            "plan-set",
            LogicalId::new("item.alpha"),
            vec![],
            vec![
                "username".to_string(),
                "password".to_string(),
                "username".to_string(),
            ],
            vec!["store-a".to_string(), "store-a".to_string()],
            2,
            10,
            ScopeEpoch(2),
            MappingVersion(1),
            PolicyVersion(1),
        );
        let unique = Plan::new(
            "plan-set",
            LogicalId::new("item.alpha"),
            vec![],
            vec!["password".to_string(), "username".to_string()],
            vec!["store-a".to_string()],
            2,
            10,
            ScopeEpoch(2),
            MappingVersion(1),
            PolicyVersion(1),
        );
        assert_eq!(with_dups.canonical_bytes(), unique.canonical_bytes());
        assert_eq!(with_dups.digest(), unique.digest());
    }
}
