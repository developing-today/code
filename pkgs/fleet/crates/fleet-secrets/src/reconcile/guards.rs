//! Guard, idempotency and ambiguous-receipt ledger (REC-03, step 4
//! of the fleet-reconciliation plan for #9159).
//!
//! Three pieces, all pure and in memory:
//!
//! 1. **Guard capability.** [`effective_guard`] decides which
//!    [`GuardLevel`] a write may ride on. Only versioned provider
//!    evidence for the exact operation moves a port off
//!    [`GuardLevel::Unguarded`]; a Fleet lease or a readback is
//!    evidence about Fleet, not about the provider, and never
//!    upgrades the guard (FI08).
//! 2. **Guard check.** [`guard_check`] is transition T08/T27/T09:
//!    a refreshed revision that differs from the preflighted one is
//!    a conflict; a proven guard is ready; an unguarded write needs
//!    review unless a separate, named weaker-mode approval for the
//!    exact plan digest carries a [`ResidualRiskReceipt`]. That
//!    receipt states the possible lost-update race and, by
//!    construction, never claims an unseen edit can be recovered.
//!    [`apply_guarded_update`] then performs exactly one conditional
//!    in-place update through the step-1 [`NativeUpdatePort`], or
//!    refuses before any call.
//! 3. **Operation ledger.** [`ReceiptLedger`] keys every external
//!    operation by a deterministic [`OperationKey`] and gives at
//!    most one logical effect per key (P05). An ambiguous outcome
//!    (lost reply, crash after intent) is a first-class
//!    `UnknownOutcome`; it is reconciled by lookup through the
//!    closed table in [`ReceiptLedger::reconcile`], never by blind
//!    retry. A negative, eventually consistent lookup is not
//!    finality: a retry is permitted only with atomic provider
//!    dedup by key, or with proven finality plus an authoritative
//!    lookup (T17, FI09). With neither, the operation is held.
//!
//! No timestamps, no provider calls outside [`apply_guarded_update`],
//! no storage. Synthetic fixtures only; no live entrypoint.

use std::collections::BTreeMap;

use sha2::{Digest, Sha256};

use crate::model::{FieldValue, GuardLevel, LogicalId, NativeBinding, NativeId, Revision};
use crate::provider::{NativeUpdatePort, NativeUpdateRequest, ProviderError};
use crate::reconcile::contract::{
    OperationReceipt, Plan, PlanApproval, PlannedEffect, ReceiptOutcome,
};

/// The plan step that owns this module.
pub const OWNING_STEP: u32 = 4;

fn hex_sha256(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest.iter() {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

// ---------------------------------------------------------------
// Guard capability
// ---------------------------------------------------------------

/// One piece of evidence offered for a guard level. Only
/// [`GuardEvidence::ProviderPrimitive`] can count; the other kinds
/// exist so callers can offer them and see that they do not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuardEvidence {
    /// Versioned evidence that the provider enforces `level` for the
    /// exact `operation` (documentation plus isolated proof).
    ProviderPrimitive {
        level: GuardLevel,
        operation: String,
        evidence_version: u32,
    },
    /// Fleet holds its own lease on the item. Fleet's lock does not
    /// serialize writers outside Fleet.
    FleetLease { holder: String },
    /// Fleet read the item back after a write. Readback is evidence
    /// of a result, not of serialization.
    Readback { native_id: NativeId },
}

/// The guard a write on `operation` may ride on. Starts at
/// [`GuardLevel::Unguarded`] and moves only to the port's own claim,
/// and only when versioned provider evidence for that exact level
/// and operation is present. Never exceeds the port's claim.
pub fn effective_guard(
    port_claim: GuardLevel,
    operation: &str,
    evidence: &[GuardEvidence],
) -> GuardLevel {
    if port_claim == GuardLevel::Unguarded || operation.trim().is_empty() {
        return GuardLevel::Unguarded;
    }
    let proven = evidence.iter().any(|item| match item {
        GuardEvidence::ProviderPrimitive {
            level,
            operation: proven_op,
            evidence_version,
        } => *level == port_claim && proven_op == operation && *evidence_version >= 1,
        GuardEvidence::FleetLease { .. } | GuardEvidence::Readback { .. } => false,
    });
    if proven {
        port_claim
    } else {
        GuardLevel::Unguarded
    }
}

// ---------------------------------------------------------------
// Weaker mode and residual risk
// ---------------------------------------------------------------

/// The one risk a weaker-mode write may knowingly accept. The set
/// is closed: there is no variant that promises recovery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcknowledgedRisk {
    /// An external edit made between preflight and write can be
    /// silently overwritten and is not recoverable from Fleet's
    /// records, because Fleet never saw it.
    PossibleLostUpdate,
}

impl AcknowledgedRisk {
    pub fn statement(&self) -> &'static str {
        match self {
            AcknowledgedRisk::PossibleLostUpdate => {
                "unguarded write: an external edit between preflight and write may be \
                 overwritten; an unseen edit cannot be recovered"
            }
        }
    }
}

/// The residual-risk receipt a weaker-mode write carries into the
/// ledger. Value-free; names the plan, the policy and the accepted
/// risk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResidualRiskReceipt {
    pub plan_id: String,
    pub plan_digest: String,
    pub policy_name: String,
    pub risk: AcknowledgedRisk,
}

impl ResidualRiskReceipt {
    /// Always false. A weaker mode cannot recover an edit it never
    /// observed, and no receipt may claim otherwise.
    pub fn recovers_unseen_edit(&self) -> bool {
        false
    }
}

/// A separate, named approval to write without a proven guard. It
/// binds one exact plan digest (like [`PlanApproval`]) and names
/// the weaker policy and the risk accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeakerModeApproval {
    pub plan_id: String,
    pub plan_digest: String,
    pub policy_name: String,
    pub approver: String,
    pub risk: AcknowledgedRisk,
}

impl WeakerModeApproval {
    fn binds(&self, plan: &Plan) -> bool {
        self.plan_id == plan.plan_id()
            && self.plan_digest == plan.digest()
            && !self.policy_name.trim().is_empty()
            && !self.approver.trim().is_empty()
    }
}

// ---------------------------------------------------------------
// Guard check
// ---------------------------------------------------------------

/// The preflighted binding of one peer and the revision observed on
/// refresh just before the write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefreshedPeer {
    pub preflight: NativeBinding,
    pub refreshed: Revision,
}

/// Why a write needs review instead of proceeding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewReason {
    /// The plan approval does not name this plan's current digest.
    ApprovalDrift,
    /// No proven guard and no weaker-mode approval for this plan.
    UnguardedWithoutWeakerApproval,
    /// A weaker-mode approval exists but does not bind this plan.
    WeakerApprovalDoesNotBind,
}

impl ReviewReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            ReviewReason::ApprovalDrift => "approval_drift",
            ReviewReason::UnguardedWithoutWeakerApproval => "unguarded_without_weaker_approval",
            ReviewReason::WeakerApprovalDoesNotBind => "weaker_approval_does_not_bind",
        }
    }
}

/// The outcome of the guard check for one write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuardDecision {
    /// A proven guard carries the write.
    GuardedReady { level: GuardLevel },
    /// No guard, but a named weaker-mode approval binds the plan.
    WeakerModeReady { receipt: ResidualRiskReceipt },
    /// No writes until reviewed.
    NeedsReview { reason: ReviewReason },
    /// A peer moved since preflight.
    Conflict {
        native_id: NativeId,
        expected: Revision,
        actual: Revision,
    },
}

/// Transition T08 (and T27/T09): check approval, refreshed
/// revisions on every peer, then the guard.
pub fn guard_check(
    plan: &Plan,
    approval: &PlanApproval,
    peers: &[RefreshedPeer],
    guard: GuardLevel,
    weaker: Option<&WeakerModeApproval>,
) -> GuardDecision {
    if !plan.verify_approval(approval) {
        return GuardDecision::NeedsReview {
            reason: ReviewReason::ApprovalDrift,
        };
    }
    for peer in peers {
        if peer.refreshed != peer.preflight.revision {
            return GuardDecision::Conflict {
                native_id: peer.preflight.native_id.clone(),
                expected: peer.preflight.revision.clone(),
                actual: peer.refreshed.clone(),
            };
        }
    }
    if guard.permits_protected_write() {
        return GuardDecision::GuardedReady { level: guard };
    }
    match weaker {
        None => GuardDecision::NeedsReview {
            reason: ReviewReason::UnguardedWithoutWeakerApproval,
        },
        Some(approval) if approval.binds(plan) => GuardDecision::WeakerModeReady {
            receipt: ResidualRiskReceipt {
                plan_id: approval.plan_id.clone(),
                plan_digest: approval.plan_digest.clone(),
                policy_name: approval.policy_name.clone(),
                risk: approval.risk,
            },
        },
        Some(_) => GuardDecision::NeedsReview {
            reason: ReviewReason::WeakerApprovalDoesNotBind,
        },
    }
}

/// The outcome of one guarded write attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteOutcome {
    /// The provider accepted the write; the binding carries the new
    /// revision.
    Accepted { binding: NativeBinding },
    /// The provider's precondition rejected a stale preflight. Not
    /// serialized: nothing was written.
    Conflict {
        native_id: NativeId,
        expected: Revision,
        actual: Revision,
    },
    /// Refused before any provider effect (no guard, guard refused,
    /// unsupported, inaccessible).
    Refused { detail: String },
    /// The outcome is not known. Reconcile by lookup before any
    /// retry.
    UnknownOutcome { detail: String },
}

/// Perform at most one conditional in-place update for a guard
/// decision. `NeedsReview` and `Conflict` decisions make no
/// provider call at all. There is no fallback: a refused or
/// ambiguous update is reported, never retried here.
pub fn apply_guarded_update(
    port: &dyn NativeUpdatePort,
    decision: &GuardDecision,
    binding: &NativeBinding,
    field_id: &str,
    value: FieldValue,
) -> WriteOutcome {
    let guard = match decision {
        GuardDecision::GuardedReady { level } => *level,
        GuardDecision::WeakerModeReady { .. } => GuardLevel::Unguarded,
        GuardDecision::NeedsReview { reason } => {
            return WriteOutcome::Refused {
                detail: format!("needs review: {}", reason.as_str()),
            };
        }
        GuardDecision::Conflict {
            native_id,
            expected,
            actual,
        } => {
            return WriteOutcome::Conflict {
                native_id: native_id.clone(),
                expected: expected.clone(),
                actual: actual.clone(),
            };
        }
    };
    if field_id.trim().is_empty() {
        return WriteOutcome::Refused {
            detail: "blank field_id".to_string(),
        };
    }
    let request = NativeUpdateRequest {
        binding: binding.clone(),
        field_id: field_id.to_string(),
        value,
        guard,
    };
    match port.update_native(&request) {
        Ok(revision) => WriteOutcome::Accepted {
            binding: NativeBinding::new(binding.native_id.clone(), revision),
        },
        Err(ProviderError::RevisionMismatch {
            native_id,
            expected,
            actual,
        }) => WriteOutcome::Conflict {
            native_id,
            expected,
            actual,
        },
        Err(ProviderError::GuardRefused { detail }) => WriteOutcome::Refused { detail },
        Err(ProviderError::Unsupported { operation }) => WriteOutcome::Refused {
            detail: format!("unsupported: {operation}"),
        },
        Err(ProviderError::Inaccessible { native_id }) => WriteOutcome::Refused {
            detail: format!("inaccessible: {}", native_id.as_str()),
        },
        // A failure the port cannot classify is treated as possibly
        // applied: reconcile before any retry.
        Err(ProviderError::UnknownOutcome { detail }) | Err(ProviderError::Other { detail }) => {
            WriteOutcome::UnknownOutcome { detail }
        }
    }
}

// ---------------------------------------------------------------
// Operation keys
// ---------------------------------------------------------------

/// The deterministic key of one logical external operation. The
/// same effect on the same item and destination always has the
/// same key, across runs and replays; nothing time- or
/// attempt-dependent goes into it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OperationKey(String);

impl OperationKey {
    pub fn for_effect(logical_id: &LogicalId, effect: &PlannedEffect) -> OperationKey {
        let (kind, detail) = match effect {
            PlannedEffect::CreateCounterpart { logical_id } => {
                ("create-counterpart", logical_id.as_str().to_string())
            }
            PlannedEffect::UpdateNativeField { binding, field_id } => (
                "update-native-field",
                format!(
                    "{}:{}:{}",
                    binding.native_id.as_str(),
                    binding.revision.as_str(),
                    field_id
                ),
            ),
            PlannedEffect::RetireInPlace { binding } => (
                "retire-in-place",
                format!(
                    "{}:{}",
                    binding.native_id.as_str(),
                    binding.revision.as_str()
                ),
            ),
            PlannedEffect::BackfillHistory {
                logical_id,
                destination,
            } => (
                "backfill-history",
                format!("{}:{}", logical_id.as_str(), destination),
            ),
        };
        let canonical = format!(
            "fleet-recon-op/1\nitem:{}\nkind:{kind}\ndetail:{detail}\n",
            logical_id.as_str()
        );
        OperationKey(hex_sha256(canonical.as_bytes()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

// ---------------------------------------------------------------
// Lookup capabilities and the reconciliation table
// ---------------------------------------------------------------

/// How a provider can answer "did operation K land?".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LookupKind {
    /// No lookup by key, marker or native ID.
    #[default]
    None,
    /// Lookup exists but a negative answer may be stale.
    EventuallyConsistent,
    /// A negative answer is authoritative for requests that are
    /// final.
    Authoritative,
}

/// Whether the provider deduplicates by operation key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DedupKind {
    #[default]
    None,
    /// A repeated request with the same key is atomically a no-op.
    AtomicByKey,
}

/// What a provider can do for reconciliation. The default is the
/// honest default for an unproven provider: no lookup, no dedup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LookupCapabilities {
    pub lookup: LookupKind,
    pub dedup: DedupKind,
}

/// The answer to one lookup by key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LookupResult {
    /// The operation landed on this binding.
    Found(NativeBinding),
    /// The lookup ran and did not find it.
    NotFound,
    /// The provider has no lookup for this operation.
    Unsupported,
    /// The lookup could not run.
    Unavailable,
}

/// Provider evidence that no request for `key` can still be
/// accepted (no late acceptance). Without it a negative lookup is
/// not finality.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinalityProof {
    pub key: OperationKey,
}

/// Why an unknown outcome stays held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldReason {
    /// The provider has no lookup and no dedup.
    NoLookupPrimitive,
    /// A negative lookup that may be stale.
    NegativeLookupNotFinal,
    /// An authoritative negative lookup with no finality proof: a
    /// late acceptance is still possible.
    NoFinalityProof,
    /// The lookup could not run this time.
    LookupUnavailable,
}

impl HoldReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            HoldReason::NoLookupPrimitive => "no_lookup_primitive",
            HoldReason::NegativeLookupNotFinal => "negative_lookup_not_final",
            HoldReason::NoFinalityProof => "no_finality_proof",
            HoldReason::LookupUnavailable => "lookup_unavailable",
        }
    }
}

/// Why a retry is safe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetryBasis {
    AtomicDedupByKey,
    FinalityAndAuthoritativeAbsence,
}

/// The result of reconciling one unknown outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolution {
    /// The operation landed; no retry.
    Recovered(OperationReceipt),
    /// A retry with the same key may run once.
    RetryPermitted(RetryBasis),
    /// Stay unknown; no retry.
    Held(HoldReason),
}

/// The closed reconciliation table (T17). Pure: same inputs, same
/// answer.
pub fn classify(
    key: &OperationKey,
    caps: LookupCapabilities,
    lookup: &LookupResult,
    finality: Option<&FinalityProof>,
) -> Resolution {
    if let LookupResult::Found(binding) = lookup {
        return Resolution::Recovered(OperationReceipt {
            operation_id: key.as_str().to_string(),
            outcome: ReceiptOutcome::Accepted,
            binding: Some(binding.clone()),
        });
    }
    if caps.dedup == DedupKind::AtomicByKey {
        return Resolution::RetryPermitted(RetryBasis::AtomicDedupByKey);
    }
    match lookup {
        LookupResult::Found(_) => unreachable!("handled above"),
        LookupResult::Unavailable => Resolution::Held(HoldReason::LookupUnavailable),
        LookupResult::Unsupported => Resolution::Held(HoldReason::NoLookupPrimitive),
        LookupResult::NotFound => match caps.lookup {
            LookupKind::None => Resolution::Held(HoldReason::NoLookupPrimitive),
            LookupKind::EventuallyConsistent => {
                Resolution::Held(HoldReason::NegativeLookupNotFinal)
            }
            LookupKind::Authoritative => match finality {
                Some(proof) if &proof.key == key => {
                    Resolution::RetryPermitted(RetryBasis::FinalityAndAuthoritativeAbsence)
                }
                _ => Resolution::Held(HoldReason::NoFinalityProof),
            },
        },
    }
}

// ---------------------------------------------------------------
// The ledger
// ---------------------------------------------------------------

/// The ledger state of one operation key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LedgerState {
    /// Intent recorded; the request may or may not have gone out.
    Intent,
    /// The provider accepted; the binding is where it landed, when
    /// known.
    Accepted(Option<NativeBinding>),
    /// Accepted and read back.
    Verified(NativeBinding),
    /// Refused before any effect; a fresh attempt may run.
    Refused,
    /// Ambiguous. `last_hold` records the latest hold reason.
    UnknownOutcome { last_hold: Option<HoldReason> },
    /// Reconciliation proved one retry safe.
    RetryAuthorized(RetryBasis),
}

/// One ledger entry: state plus any residual-risk receipt the
/// effect was taken under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerEntry {
    pub state: LedgerState,
    pub residual_risk: Option<ResidualRiskReceipt>,
}

/// What the caller may do for a key now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BeginDecision {
    /// Send the request (intent is now recorded).
    Proceed,
    /// The operation already took effect; do nothing.
    AlreadyEffective(OperationReceipt),
    /// The outcome is unknown; reconcile before anything else.
    MustReconcile,
}

/// Ledger misuse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LedgerError {
    UnknownKey,
    /// Reconcile was called on a key whose outcome is known.
    NotUnknown,
    /// An outcome was recorded for a key with no open intent.
    NoOpenIntent,
}

impl LedgerError {
    pub fn code(&self) -> &'static str {
        match self {
            LedgerError::UnknownKey => "unknown_key",
            LedgerError::NotUnknown => "not_unknown",
            LedgerError::NoOpenIntent => "no_open_intent",
        }
    }
}

/// The in-memory idempotency and ambiguous-receipt ledger.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReceiptLedger {
    entries: BTreeMap<OperationKey, LedgerEntry>,
}

impl ReceiptLedger {
    pub fn new() -> ReceiptLedger {
        ReceiptLedger::default()
    }

    /// Rebuild from a durable snapshot (restart). An entry left at
    /// `Intent` is treated as unknown on the next [`Self::begin`]:
    /// the crash may have happened after the request went out.
    fn state_rank(state: &LedgerState) -> u8 {
        match state {
            LedgerState::Refused => 0,
            LedgerState::RetryAuthorized(_) => 1,
            LedgerState::Intent => 2,
            LedgerState::UnknownOutcome { .. } => 3,
            LedgerState::Accepted(_) => 4,
            LedgerState::Verified(_) => 5,
        }
    }

    pub fn restore(entries: Vec<(OperationKey, LedgerEntry)>) -> ReceiptLedger {
        let mut map: BTreeMap<OperationKey, LedgerEntry> = BTreeMap::new();
        for (key, incoming) in entries {
            match map.get_mut(&key) {
                None => {
                    map.insert(key, incoming);
                }
                Some(existing) => {
                    if Self::state_rank(&incoming.state) > Self::state_rank(&existing.state) {
                        existing.state = incoming.state;
                    }
                    if existing.residual_risk.is_none() && incoming.residual_risk.is_some() {
                        existing.residual_risk = incoming.residual_risk;
                    }
                }
            }
        }
        ReceiptLedger { entries: map }
    }

    pub fn snapshot(&self) -> Vec<(OperationKey, LedgerEntry)> {
        self.entries
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    pub fn entry(&self, key: &OperationKey) -> Option<&LedgerEntry> {
        self.entries.get(key)
    }

    /// Ask whether a request for `key` may go out now.
    pub fn begin(&mut self, key: &OperationKey) -> BeginDecision {
        let entry = self.entries.entry(key.clone()).or_insert(LedgerEntry {
            state: LedgerState::Refused,
            residual_risk: None,
        });
        match &entry.state {
            LedgerState::Refused | LedgerState::RetryAuthorized(_) => {
                entry.state = LedgerState::Intent;
                BeginDecision::Proceed
            }
            LedgerState::Intent => {
                entry.state = LedgerState::UnknownOutcome { last_hold: None };
                BeginDecision::MustReconcile
            }
            LedgerState::UnknownOutcome { .. } => BeginDecision::MustReconcile,
            LedgerState::Accepted(binding) => BeginDecision::AlreadyEffective(OperationReceipt {
                operation_id: key.as_str().to_string(),
                outcome: ReceiptOutcome::Accepted,
                binding: binding.clone(),
            }),
            LedgerState::Verified(binding) => BeginDecision::AlreadyEffective(OperationReceipt {
                operation_id: key.as_str().to_string(),
                outcome: ReceiptOutcome::Verified,
                binding: Some(binding.clone()),
            }),
        }
    }

    fn open_intent(&mut self, key: &OperationKey) -> Result<&mut LedgerEntry, LedgerError> {
        let entry = self.entries.get_mut(key).ok_or(LedgerError::UnknownKey)?;
        if entry.state != LedgerState::Intent {
            return Err(LedgerError::NoOpenIntent);
        }
        Ok(entry)
    }

    /// Record the outcome of the request sent after `Proceed`.
    pub fn record(
        &mut self,
        key: &OperationKey,
        outcome: &WriteOutcome,
        decision: &GuardDecision,
    ) -> Result<(), LedgerError> {
        if matches!(outcome, WriteOutcome::Accepted { .. })
            && matches!(
                decision,
                GuardDecision::NeedsReview { .. } | GuardDecision::Conflict { .. }
            )
        {
            return Err(LedgerError::NoOpenIntent);
        }
        let entry = self.open_intent(key)?;
        entry.state = match outcome {
            WriteOutcome::Accepted { binding } => LedgerState::Accepted(Some(binding.clone())),
            WriteOutcome::Conflict { .. } | WriteOutcome::Refused { .. } => LedgerState::Refused,
            WriteOutcome::UnknownOutcome { .. } => LedgerState::UnknownOutcome { last_hold: None },
        };
        if let (WriteOutcome::Accepted { .. }, GuardDecision::WeakerModeReady { receipt }) =
            (outcome, decision)
        {
            entry.residual_risk = Some(receipt.clone());
        }
        Ok(())
    }

    /// Record an accepted create (or other non-update effect) whose
    /// native binding is known.
    pub fn record_accepted(
        &mut self,
        key: &OperationKey,
        binding: Option<NativeBinding>,
    ) -> Result<(), LedgerError> {
        self.open_intent(key)?.state = LedgerState::Accepted(binding);
        Ok(())
    }

    /// Record that the reply to the request was lost.
    pub fn record_unknown(&mut self, key: &OperationKey) -> Result<(), LedgerError> {
        self.open_intent(key)?.state = LedgerState::UnknownOutcome { last_hold: None };
        Ok(())
    }

    /// Record a definite refusal (nothing was written).
    pub fn record_refused(&mut self, key: &OperationKey) -> Result<(), LedgerError> {
        self.open_intent(key)?.state = LedgerState::Refused;
        Ok(())
    }

    /// Mark an accepted effect as read back on `binding`.
    pub fn record_verified(
        &mut self,
        key: &OperationKey,
        binding: NativeBinding,
    ) -> Result<(), LedgerError> {
        let entry = self.entries.get_mut(key).ok_or(LedgerError::UnknownKey)?;
        match entry.state {
            LedgerState::Accepted(_) | LedgerState::Verified(_) => {
                entry.state = LedgerState::Verified(binding);
                Ok(())
            }
            _ => Err(LedgerError::NoOpenIntent),
        }
    }

    /// Reconcile an unknown outcome through [`classify`] and apply
    /// the resolution to the ledger.
    pub fn reconcile(
        &mut self,
        key: &OperationKey,
        caps: LookupCapabilities,
        lookup: &LookupResult,
        finality: Option<&FinalityProof>,
    ) -> Result<Resolution, LedgerError> {
        let entry = self.entries.get_mut(key).ok_or(LedgerError::UnknownKey)?;
        if entry.state == LedgerState::Intent {
            entry.state = LedgerState::UnknownOutcome { last_hold: None };
        }
        if !matches!(entry.state, LedgerState::UnknownOutcome { .. }) {
            return Err(LedgerError::NotUnknown);
        }
        let resolution = classify(key, caps, lookup, finality);
        entry.state = match &resolution {
            Resolution::Recovered(receipt) => LedgerState::Accepted(receipt.binding.clone()),
            Resolution::RetryPermitted(basis) => LedgerState::RetryAuthorized(*basis),
            Resolution::Held(reason) => LedgerState::UnknownOutcome {
                last_hold: Some(*reason),
            },
        };
        Ok(resolution)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::FakeProvider;

    fn sample_key() -> OperationKey {
        let id = LogicalId::new("item.replay-guard");
        OperationKey::for_effect(
            &id,
            &PlannedEffect::CreateCounterpart {
                logical_id: id.clone(),
            },
        )
    }

    #[test]
    fn effective_guard_rejects_blank_operation() {
        let evidence = vec![GuardEvidence::ProviderPrimitive {
            level: GuardLevel::AtomicPrecondition,
            operation: "   ".to_string(),
            evidence_version: 1,
        }];
        assert_eq!(
            effective_guard(GuardLevel::AtomicPrecondition, "   ", &evidence),
            GuardLevel::Unguarded
        );
        assert_eq!(
            effective_guard(GuardLevel::AtomicPrecondition, "", &evidence),
            GuardLevel::Unguarded
        );
    }

    #[test]
    fn apply_guarded_update_refuses_blank_field_id() {
        let provider = FakeProvider::new(GuardLevel::AtomicPrecondition);
        let binding = provider.seed(
            LogicalId::new("item.blank-field"),
            vec![("notes".to_string(), FieldValue::Empty)],
        );
        let decision = GuardDecision::GuardedReady {
            level: GuardLevel::AtomicPrecondition,
        };
        let outcome = apply_guarded_update(&provider, &decision, &binding, "  ", FieldValue::Empty);
        assert!(matches!(outcome, WriteOutcome::Refused { .. }));
    }

    #[test]
    fn restore_does_not_downgrade_accepted_or_verified_on_duplicate_key() {
        let key = sample_key();
        let binding = NativeBinding::new(NativeId::new("nat-1"), Revision::new("rev-1"));
        let risk = ResidualRiskReceipt {
            plan_id: "plan-1".to_string(),
            plan_digest: "digest-1".to_string(),
            policy_name: "weaker-policy".to_string(),
            risk: AcknowledgedRisk::PossibleLostUpdate,
        };
        let ledger = ReceiptLedger::restore(vec![
            (
                key.clone(),
                LedgerEntry {
                    state: LedgerState::Verified(binding.clone()),
                    residual_risk: Some(risk.clone()),
                },
            ),
            (
                key.clone(),
                LedgerEntry {
                    state: LedgerState::Refused,
                    residual_risk: None,
                },
            ),
        ]);
        let entry = ledger.entry(&key).expect("restored entry");
        assert_eq!(entry.state, LedgerState::Verified(binding));
        assert_eq!(entry.residual_risk, Some(risk));
    }

    #[test]
    fn record_rejects_accepted_outcome_for_needs_review_decision() {
        let key = sample_key();
        let binding = NativeBinding::new(NativeId::new("nat-2"), Revision::new("rev-2"));
        let mut ledger = ReceiptLedger::new();
        assert_eq!(ledger.begin(&key), BeginDecision::Proceed);
        let err = ledger
            .record(
                &key,
                &WriteOutcome::Accepted { binding },
                &GuardDecision::NeedsReview {
                    reason: ReviewReason::ApprovalDrift,
                },
            )
            .expect_err("must reject inconsistent acceptance");
        assert_eq!(err, LedgerError::NoOpenIntent);
        assert_eq!(
            ledger.entry(&key).expect("entry").state,
            LedgerState::Intent
        );
    }
}
