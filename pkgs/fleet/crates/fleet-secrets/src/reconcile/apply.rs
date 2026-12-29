//! Native-safe create, update and retirement effects (REC-05b,
//! step 8 of the fleet-reconciliation plan for #9159).
//!
//! This module turns an approved plan effect into at most one
//! external write and then proves it, or refuses before any call.
//! Three effects exist, each with its own precondition:
//!
//! - **Create counterpart** ([`Applier::apply_create`], T31/T32/T38,
//!   M01/M02). An approved new addition creates exactly one new
//!   native item on the target, minted by the provider. It needs an
//!   explicit [`ReviewedAddition`] for the exact item, scope and
//!   destination, no established target binding (a bound target is
//!   a conflict, never an upsert), a full source projection covering
//!   the plan's field catalog, and a deterministic operation key. A
//!   same-title record on the target is never paired, matched or
//!   overwritten: create carries no title lookup at all. A brand-new
//!   value needs no history; it needs idempotency and readback.
//! - **In-place update** ([`Applier::apply_update`], T13–T15, M05).
//!   An existing active item is updated by its exact original native
//!   ID, conditioned on the preflighted revision, through the step-4
//!   guard check. It needs the step-7 [`VerifiedHistory`]
//!   authorization for a recoverable prior value mirrored in every
//!   required destination the plan names. Without that token the
//!   update holds: an unrecoverable prior value is held, never
//!   papered over with fabricated history.
//! - **Retirement in place** ([`Applier::apply_retirement`], T16,
//!   M08). A step-6 [`Disposition::ConfirmedDeleted`] item with
//!   verified *deletion* history (a rotation history does not count)
//!   is marked retired by one guarded in-place write of the reserved
//!   [`RETIREMENT_FIELD`]. Nothing is ever physically deleted.
//!
//! Every write is preceded by a durable `write_intent` journal event
//! (P01); a journal failure refuses the write. The default for an
//! unguarded provider holds every write for review; only a separate
//! named [`WeakerModeApproval`] for the exact plan digest gets past
//! review, and its [`ResidualRiskReceipt`] travels with the result
//! and never claims an unseen edit can be recovered (P04). Even then
//! the step-1 port refuses a protected value without a proven guard,
//! before any effect, so weaker mode only ever carries non-protected
//! fields.
//!
//! **Accepted is not verified.** After the provider accepts, the item
//! is read back by its exact native ID and its *whole* projection is
//! compared with the expected one: the written field, the new
//! revision, and every other field unchanged, including URL,
//! autofill and fields Fleet does not understand (P06, FI13). A
//! denied or contradictory readback leaves the result
//! [`ApplyOutcome::AcceptedUnverified`]; the old baseline stays and
//! nothing downstream may commit the item. A lost reply is an
//! unknown outcome reconciled by lookup through the step-4 ledger,
//! never by a blind second write.
//!
//! Effects are per item and per provider. Nothing here claims
//! cross-provider atomicity: resuming the remaining side after a
//! partial success is the executor's job (step 9).
//!
//! The ports this step needs beyond step 1 ([`ItemReadPort`] for a
//! full-item projection and [`CounterpartCreatePort`] for a keyed
//! create) are local to this module. Neither has a delete, a
//! name-addressed write, or a way to name an existing native ID in a
//! create, so no fallback can replace an existing item. No live
//! entrypoint; synthetic fixtures only.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use crate::SecretValue;
use crate::model::{
    FieldValue, GuardLevel, LogicalId, NativeBinding, NativeId, Observation, Revision, ScopeEpoch,
    ScopeId,
};
use crate::provider::{GenericPutPort, NativeUpdatePort, NativeUpdateRequest, ProviderError};
use crate::reconcile::contract::{
    EventDirection, EventKind, EventMeta, EventOutcome, EventRecord, JournalPort, Plan,
    PlanApproval, PlannedEffect, synthetic_plan_digest,
};
use crate::reconcile::deletion::Disposition;
use crate::reconcile::guards::{
    BeginDecision, GuardDecision, GuardEvidence, HoldReason, LedgerState, LookupCapabilities,
    LookupKind, LookupResult, OperationKey, ReceiptLedger, RefreshedPeer, ResidualRiskReceipt,
    Resolution, ReviewReason, WeakerModeApproval, WriteOutcome, apply_guarded_update,
    effective_guard, guard_check,
};
use crate::reconcile::history::{HistoryReason, HistoryRecord, VerifiedHistory};

/// The plan step that owns this module.
pub const OWNING_STEP: u32 = 8;

/// The operation name guard evidence must name for an in-place
/// native update.
pub const UPDATE_OPERATION: &str = "native-update-in-place";

/// The reserved field a retirement writes. A plan may not update it
/// as an ordinary field.
pub const RETIREMENT_FIELD: &str = "fleet.lifecycle";

// ---------------------------------------------------------------
// Module-local ports
// ---------------------------------------------------------------

/// The full projection of one native item: its exact native ID and
/// revision plus every field the provider reports, including URL,
/// autofill and fields Fleet does not understand. Readback compares
/// whole projections, so a provider that drops or rewrites an
/// unrelated field fails verification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemProjection {
    pub binding: NativeBinding,
    pub fields: BTreeMap<String, FieldValue>,
}

/// Reads one whole native item by its exact native ID.
pub trait ItemReadPort {
    fn read_item(&self, native_id: &NativeId)
    -> Result<Observation<ItemProjection>, ProviderError>;
}

/// One keyed create of a brand-new native item. There is no native
/// ID and no title in the request: the provider mints the identity,
/// and nothing can address an existing record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateRequest {
    pub operation_key: OperationKey,
    pub logical_id: LogicalId,
    pub fields: BTreeMap<String, FieldValue>,
}

/// The additive create port.
pub trait CounterpartCreatePort {
    /// What the provider can do to answer "did this create land?".
    fn lookup_capabilities(&self) -> LookupCapabilities;
    /// Create one new native item. Returns the minted binding.
    fn create_counterpart(&self, req: &CreateRequest) -> Result<NativeBinding, ProviderError>;
    /// Look up the item created under `key`, if any.
    fn lookup_created(&self, key: &OperationKey) -> Result<Option<NativeBinding>, ProviderError>;
}

// ---------------------------------------------------------------
// Inputs
// ---------------------------------------------------------------

/// An explicit reviewed decision that `logical_id` is a new identity
/// to be created at `destination` in this scope and epoch. Never
/// inferred from a scan or a title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewedAddition {
    pub decision_id: String,
    pub logical_id: LogicalId,
    pub destination: String,
    pub scope_id: ScopeId,
    pub scope_epoch: ScopeEpoch,
}

/// The scope a create runs in, checked against the reviewed
/// addition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateScope {
    pub destination: String,
    pub scope_id: ScopeId,
    pub scope_epoch: ScopeEpoch,
}

/// Everything [`Applier::apply_create`] reads.
pub struct CreateInput<'a> {
    pub plan: &'a Plan,
    pub approval: &'a PlanApproval,
    pub addition: Option<&'a ReviewedAddition>,
    pub scope: CreateScope,
    /// The established target binding for this item, if any. Any
    /// binding means the item is not unpaired.
    pub established_target: Option<&'a NativeBinding>,
    /// The full source projection the plan was made from.
    pub source: &'a ItemProjection,
    /// The source revision observed on refresh just before the
    /// create.
    pub source_refreshed: Revision,
}

/// The mirrored-history proof an update or retirement rests on: the
/// record and the step-7 authorization produced for it.
#[derive(Clone, Copy)]
pub struct HistoryProof<'a> {
    pub record: &'a HistoryRecord,
    pub verified: &'a VerifiedHistory,
}

/// Everything [`Applier::apply_update`] reads.
pub struct UpdateInput<'a> {
    pub plan: &'a Plan,
    pub approval: &'a PlanApproval,
    /// The full target projection the plan was made from: the exact
    /// native ID and revision the update is conditioned on.
    pub preflight: &'a ItemProjection,
    pub field_id: &'a str,
    pub value: FieldValue,
    /// Other peers (such as the source) refreshed just before the
    /// write. The target itself is refreshed here.
    pub other_peers: Vec<RefreshedPeer>,
    pub evidence: &'a [GuardEvidence],
    pub weaker: Option<&'a WeakerModeApproval>,
    pub history: Option<HistoryProof<'a>>,
    pub caps: LookupCapabilities,
}

/// Everything [`Applier::apply_retirement`] reads.
pub struct RetireInput<'a> {
    pub plan: &'a Plan,
    pub approval: &'a PlanApproval,
    pub preflight: &'a ItemProjection,
    pub disposition: &'a Disposition,
    pub other_peers: Vec<RefreshedPeer>,
    pub evidence: &'a [GuardEvidence],
    pub weaker: Option<&'a WeakerModeApproval>,
    pub history: Option<HistoryProof<'a>>,
    pub caps: LookupCapabilities,
}

// ---------------------------------------------------------------
// Outcomes
// ---------------------------------------------------------------

/// Proof that one effect landed and was read back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyReceipt {
    pub operation_key: OperationKey,
    pub binding: NativeBinding,
    /// Present only when the write rode a named weaker mode.
    pub residual_risk: Option<ResidualRiskReceipt>,
}

/// Why an accepted effect is not verified.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnverifiedReason {
    /// The readback was denied or had no answer.
    ReadbackUnavailable,
    /// The readback answered with a different projection (a changed
    /// ID, revision, URL, autofill or unknown field).
    ReadbackMismatch,
}

/// Why an effect holds without a write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyHold {
    /// The plan does not name this exact effect.
    NotInPlan,
    /// The plan is malformed or exceeds its own effect bound.
    PlanOutOfBounds,
    /// The plan approval does not bind this plan.
    ApprovalDrift,
    /// Approval or guard needs review before any write.
    NeedsReview(ReviewReason),
    /// No verified mirrored history for the prior value.
    NoVerifiedHistory,
    /// The history does not protect this item, binding or reason, or
    /// does not cover every destination the plan requires.
    HistoryMismatch,
    /// The disposition is not a fresh confirmed deletion.
    NotRetirable,
    /// No reviewed new-identity decision for this exact addition.
    AdditionNotReviewed,
    /// The source projection does not cover the plan's catalog.
    IncompleteProjection,
    /// The plan tries to write the reserved lifecycle field.
    ReservedField,
    /// The target could not be read for refresh.
    TargetUnreadable,
    /// An unknown outcome stays unknown (step-4 hold reason).
    Unknown(HoldReason),
    /// Reconciliation proved one retry safe; it runs on the next
    /// call, not blind in this one.
    RetryReady,
    /// The lookup after a lost reply found neither the expected
    /// result nor the preflighted state.
    ContradictoryLookup,
    /// The durable intent (or accepted record) could not be
    /// journaled; no write was sent for a failed intent.
    JournalFailed,
}

/// Why an effect conflicts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyConflict {
    /// A peer moved since preflight, or the provider's precondition
    /// refused a stale revision.
    Revision {
        native_id: NativeId,
        expected: Revision,
        actual: Revision,
    },
    /// The item already has an established target binding: not an
    /// unpaired addition.
    TargetAlreadyBound(NativeBinding),
}

/// The result of one apply call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyOutcome {
    /// Landed and read back.
    Verified(ApplyReceipt),
    /// The provider accepted, but the readback did not prove it.
    /// The item base must not be committed.
    AcceptedUnverified {
        operation_key: OperationKey,
        binding: Option<NativeBinding>,
        reason: UnverifiedReason,
    },
    /// No write this call.
    Held(ApplyHold),
    Conflict(ApplyConflict),
    /// The provider refused before any effect.
    Refused {
        detail: String,
    },
}

// ---------------------------------------------------------------
// Durable per-item apply state
// ---------------------------------------------------------------

/// What an applier keeps between runs: the step-4 ledger for effect
/// operation keys, attempt counters and which events are already
/// journaled. The caller persists it; a restart resumes from it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ApplyState {
    pub ledger: ReceiptLedger,
    attempts: BTreeMap<OperationKey, u32>,
    journaled: BTreeSet<String>,
}

impl ApplyState {
    pub fn new() -> ApplyState {
        ApplyState::default()
    }
}

// ---------------------------------------------------------------
// Plan view
// ---------------------------------------------------------------

/// The parts of a plan this step needs, read back from its
/// canonical form (the same bytes its approval digest covers).
struct PlanView {
    item: String,
    fields: Vec<String>,
    history: Vec<String>,
}

fn plan_view(plan: &Plan) -> Option<PlanView> {
    if plan.exceeds_bounds() {
        return None;
    }
    let bytes = plan.canonical_bytes();
    let text = std::str::from_utf8(&bytes).ok()?;
    let mut plan_lines = 0;
    let mut items = Vec::new();
    let mut fields = Vec::new();
    let mut history = Vec::new();
    for line in text.lines() {
        if line.starts_with("plan:") {
            plan_lines += 1;
        } else if let Some(v) = line.strip_prefix("item:") {
            items.push(v.to_string());
        } else if let Some(v) = line.strip_prefix("field:") {
            fields.push(v.to_string());
        } else if let Some(v) = line.strip_prefix("history:") {
            history.push(v.to_string());
        }
    }
    if plan_lines != 1 || items.len() != 1 {
        return None;
    }
    Some(PlanView {
        item: items.remove(0),
        fields,
        history,
    })
}

// ---------------------------------------------------------------
// The applier
// ---------------------------------------------------------------

/// Applies approved effects for one run.
pub struct Applier<'a> {
    journal: &'a dyn JournalPort,
    run_id: String,
}

/// How an effect's result is read back.
struct Expectation {
    native_id: NativeId,
    /// The revision the accepted write reported, when known.
    revision: Option<Revision>,
    /// A revision the readback must *not* show (the preflight one,
    /// for an update whose new revision is unknown).
    not_revision: Option<Revision>,
    fields: BTreeMap<String, FieldValue>,
}

impl<'a> Applier<'a> {
    pub fn new(journal: &'a dyn JournalPort, run_id: impl Into<String>) -> Applier<'a> {
        Applier {
            journal,
            run_id: run_id.into(),
        }
    }

    fn journal_once(
        &self,
        state: &mut ApplyState,
        event_id: String,
        kind: EventKind,
        item: &LogicalId,
        key: &OperationKey,
    ) -> bool {
        if state.journaled.contains(&event_id) {
            return true;
        }
        let mut meta = EventMeta {
            plan_digest: Some(synthetic_plan_digest(&self.run_id)),
            ..Default::default()
        };
        if kind.is_effect() {
            meta.operation_id = Some(format!("operation:{}", key.as_str()));
            meta.idempotency_key = Some(format!("idempotency:{}", key.as_str()));
            meta.target_binding_ref = Some("binding:local-target".to_string());
            meta.direction = Some(EventDirection::Local);
        }
        if kind == EventKind::WriteAccepted {
            meta.outcome = EventOutcome::Accepted;
        }
        if kind == EventKind::ReadbackVerified {
            meta.outcome = EventOutcome::Verified;
        }
        let event = EventRecord {
            event_id: event_id.clone(),
            run_id: self.run_id.clone(),
            kind,
            item: Some(item.clone()),
            meta,
        };
        if self.journal.append(&event).is_err() {
            return false;
        }
        state.journaled.insert(event_id);
        true
    }

    /// Journal the durable intent for the attempt `begin` just
    /// opened. On failure the intent is closed as refused, so no
    /// write is sent and a later call may try again.
    fn journal_intent(&self, state: &mut ApplyState, key: &OperationKey, item: &LogicalId) -> bool {
        let attempt = {
            let n = state.attempts.entry(key.clone()).or_insert(0);
            *n += 1;
            *n
        };
        let id = format!("wi-{}-{}", key.as_str(), attempt);
        if self.journal_once(state, id, EventKind::WriteIntent, item, key) {
            true
        } else {
            let _ = state.ledger.record_refused(key);
            false
        }
    }

    fn residual_risk(state: &ApplyState, key: &OperationKey) -> Option<ResidualRiskReceipt> {
        state
            .ledger
            .entry(key)
            .and_then(|entry| entry.residual_risk.clone())
    }

    /// Read the effect back and, when it matches, record it verified.
    fn verify(
        &self,
        state: &mut ApplyState,
        reader: &dyn ItemReadPort,
        key: &OperationKey,
        item: &LogicalId,
        expect: &Expectation,
    ) -> ApplyOutcome {
        let unverified =
            |binding: Option<NativeBinding>, reason| ApplyOutcome::AcceptedUnverified {
                operation_key: key.clone(),
                binding,
                reason,
            };
        let accepted = expect
            .revision
            .as_ref()
            .map(|rev| NativeBinding::new(expect.native_id.clone(), rev.clone()));
        let projection = match reader.read_item(&expect.native_id) {
            Ok(Observation::Known(p)) => p,
            _ => return unverified(accepted, UnverifiedReason::ReadbackUnavailable),
        };
        let revision_ok = match (&expect.revision, &expect.not_revision) {
            (Some(rev), _) => &projection.binding.revision == rev,
            (None, Some(not)) => &projection.binding.revision != not,
            (None, None) => true,
        };
        if projection.binding.native_id != expect.native_id
            || !revision_ok
            || projection.fields != expect.fields
        {
            return unverified(accepted, UnverifiedReason::ReadbackMismatch);
        }
        // The verification event is made durable before the ledger
        // says verified, so a verified ledger entry always has its
        // `readback_verified` event behind it (T18). A journal failure
        // leaves the entry accepted; the next call reads back again.
        let event = format!("rv-{}", key.as_str());
        if !self.journal_once(state, event, EventKind::ReadbackVerified, item, key) {
            return ApplyOutcome::Held(ApplyHold::JournalFailed);
        }
        if state
            .ledger
            .record_verified(key, projection.binding.clone())
            .is_err()
        {
            return unverified(accepted, UnverifiedReason::ReadbackMismatch);
        }
        ApplyOutcome::Verified(ApplyReceipt {
            operation_key: key.clone(),
            binding: projection.binding,
            residual_risk: Self::residual_risk(state, key),
        })
    }

    /// Journal that the provider accepted. False when the journal
    /// refused; the ledger keeps the acceptance either way.
    fn accepted(&self, state: &mut ApplyState, key: &OperationKey, item: &LogicalId) -> bool {
        let event = format!("wa-{}", key.as_str());
        self.journal_once(state, event, EventKind::WriteAccepted, item, key)
    }

    fn resolution_step(resolution: Resolution) -> Step {
        match resolution {
            Resolution::Recovered(receipt) => Step::Landed(receipt.binding),
            Resolution::RetryPermitted(_) => Step::Stop(ApplyOutcome::Held(ApplyHold::RetryReady)),
            Resolution::Held(reason) => Step::Stop(ApplyOutcome::Held(ApplyHold::Unknown(reason))),
        }
    }

    // -----------------------------------------------------------
    // Create
    // -----------------------------------------------------------

    /// Create the exact-ID counterpart for one approved, reviewed,
    /// unpaired addition, then read it back.
    pub fn apply_create(
        &self,
        state: &mut ApplyState,
        target: &(impl CounterpartCreatePort + ItemReadPort),
        input: &CreateInput<'_>,
    ) -> ApplyOutcome {
        let view = match plan_view(input.plan) {
            Some(v) => v,
            None => return ApplyOutcome::Held(ApplyHold::PlanOutOfBounds),
        };
        let item = LogicalId::new(view.item.clone());
        let effect = PlannedEffect::CreateCounterpart {
            logical_id: item.clone(),
        };
        if !input.plan.effects().contains(&effect) {
            return ApplyOutcome::Held(ApplyHold::NotInPlan);
        }
        if !input.plan.verify_approval(input.approval) {
            return ApplyOutcome::Held(ApplyHold::ApprovalDrift);
        }
        let reviewed = input.addition.is_some_and(|a| {
            a.logical_id == item
                && a.destination == input.scope.destination
                && a.scope_id == input.scope.scope_id
                && a.scope_epoch == input.scope.scope_epoch
                && !a.decision_id.trim().is_empty()
        });
        if !reviewed {
            return ApplyOutcome::Held(ApplyHold::AdditionNotReviewed);
        }
        if let Some(bound) = input.established_target {
            return ApplyOutcome::Conflict(ApplyConflict::TargetAlreadyBound(bound.clone()));
        }
        if view.fields.is_empty()
            || view
                .fields
                .iter()
                .any(|f| !input.source.fields.contains_key(f))
        {
            return ApplyOutcome::Held(ApplyHold::IncompleteProjection);
        }

        let key = OperationKey::for_effect(&item, &effect);
        let expect_fields = input.source.fields.clone();
        let known = state.ledger.entry(&key).map(|e| e.state.clone());
        let fresh = matches!(
            known,
            None | Some(LedgerState::Refused) | Some(LedgerState::RetryAuthorized(_))
        );
        if fresh && input.source_refreshed != input.source.binding.revision {
            return ApplyOutcome::Conflict(ApplyConflict::Revision {
                native_id: input.source.binding.native_id.clone(),
                expected: input.source.binding.revision.clone(),
                actual: input.source_refreshed.clone(),
            });
        }

        let created: Option<NativeBinding> = match state.ledger.begin(&key) {
            BeginDecision::AlreadyEffective(receipt) => match receipt.binding {
                Some(b) => {
                    if matches!(known, Some(LedgerState::Verified(_))) {
                        return ApplyOutcome::Verified(ApplyReceipt {
                            operation_key: key.clone(),
                            binding: b,
                            residual_risk: None,
                        });
                    }
                    Some(b)
                }
                None => match target.lookup_created(&key) {
                    Ok(Some(b)) => Some(b),
                    _ => {
                        return ApplyOutcome::AcceptedUnverified {
                            operation_key: key,
                            binding: None,
                            reason: UnverifiedReason::ReadbackUnavailable,
                        };
                    }
                },
            },
            BeginDecision::MustReconcile => match self.reconcile_create(state, target, &key) {
                Step::Landed(b) => b,
                Step::Stop(outcome) => return outcome,
            },
            BeginDecision::Proceed => {
                if !self.journal_intent(state, &key, &item) {
                    return ApplyOutcome::Held(ApplyHold::JournalFailed);
                }
                let request = CreateRequest {
                    operation_key: key.clone(),
                    logical_id: item.clone(),
                    fields: input.source.fields.clone(),
                };
                match target.create_counterpart(&request) {
                    Ok(binding) => {
                        let _ = state.ledger.record_accepted(&key, Some(binding.clone()));
                        Some(binding)
                    }
                    Err(ProviderError::UnknownOutcome { .. })
                    | Err(ProviderError::Other { .. }) => {
                        let _ = state.ledger.record_unknown(&key);
                        match self.reconcile_create(state, target, &key) {
                            Step::Landed(b) => b,
                            Step::Stop(outcome) => return outcome,
                        }
                    }
                    Err(err) => {
                        let _ = state.ledger.record_refused(&key);
                        return ApplyOutcome::Refused {
                            detail: err.to_string(),
                        };
                    }
                }
            }
        };
        let binding = match created {
            Some(b) => b,
            None => {
                return ApplyOutcome::AcceptedUnverified {
                    operation_key: key,
                    binding: None,
                    reason: UnverifiedReason::ReadbackUnavailable,
                };
            }
        };
        if !self.accepted(state, &key, &item) {
            return ApplyOutcome::Held(ApplyHold::JournalFailed);
        }
        let expect = Expectation {
            native_id: binding.native_id.clone(),
            revision: Some(binding.revision.clone()),
            not_revision: None,
            fields: expect_fields,
        };
        self.verify(state, target, &key, &item, &expect)
    }

    fn reconcile_create(
        &self,
        state: &mut ApplyState,
        target: &dyn CounterpartCreatePort,
        key: &OperationKey,
    ) -> Step {
        let lookup = match target.lookup_created(key) {
            Ok(Some(b)) => LookupResult::Found(b),
            Ok(None) => LookupResult::NotFound,
            Err(ProviderError::Unsupported { .. }) => LookupResult::Unsupported,
            Err(_) => LookupResult::Unavailable,
        };
        match state
            .ledger
            .reconcile(key, target.lookup_capabilities(), &lookup, None)
        {
            Ok(resolution) => Self::resolution_step(resolution),
            Err(_) => Step::Stop(ApplyOutcome::Held(ApplyHold::Unknown(
                HoldReason::LookupUnavailable,
            ))),
        }
    }

    // -----------------------------------------------------------
    // Update and retirement
    // -----------------------------------------------------------

    /// Update one field of an existing active item in place, by its
    /// exact native ID, after verified mirrored history.
    pub fn apply_update(
        &self,
        state: &mut ApplyState,
        target: &(impl NativeUpdatePort + ItemReadPort),
        input: UpdateInput<'_>,
    ) -> ApplyOutcome {
        if input.field_id == RETIREMENT_FIELD {
            return ApplyOutcome::Held(ApplyHold::ReservedField);
        }
        let effect = PlannedEffect::UpdateNativeField {
            binding: input.preflight.binding.clone(),
            field_id: input.field_id.to_string(),
        };
        self.in_place(
            state,
            target,
            InPlace {
                plan: input.plan,
                approval: input.approval,
                preflight: input.preflight,
                effect,
                field_id: input.field_id,
                value: input.value,
                other_peers: input.other_peers,
                evidence: input.evidence,
                weaker: input.weaker,
                history: input.history,
                history_ok: |reason| reason == HistoryReason::RetiredSuperseded,
                caps: input.caps,
            },
        )
    }

    /// Retire a confirmed-deleted item in place after verified
    /// deletion history. Never deletes.
    pub fn apply_retirement(
        &self,
        state: &mut ApplyState,
        target: &(impl NativeUpdatePort + ItemReadPort),
        input: RetireInput<'_>,
    ) -> ApplyOutcome {
        if !input.disposition.permits_retirement() {
            return ApplyOutcome::Held(ApplyHold::NotRetirable);
        }
        let history_id = match input.history {
            Some(proof) => proof.verified.history_id().clone(),
            None => return ApplyOutcome::Held(ApplyHold::NoVerifiedHistory),
        };
        let marker = FieldValue::Present(SecretValue::from_resolved(format!(
            "retired:{}",
            history_id.as_str()
        )));
        let effect = PlannedEffect::RetireInPlace {
            binding: input.preflight.binding.clone(),
        };
        self.in_place(
            state,
            target,
            InPlace {
                plan: input.plan,
                approval: input.approval,
                preflight: input.preflight,
                effect,
                field_id: RETIREMENT_FIELD,
                value: marker,
                other_peers: input.other_peers,
                evidence: input.evidence,
                weaker: input.weaker,
                history: input.history,
                history_ok: is_deletion_reason,
                caps: input.caps,
            },
        )
    }

    fn in_place(
        &self,
        state: &mut ApplyState,
        target: &(impl NativeUpdatePort + ItemReadPort),
        op: InPlace<'_>,
    ) -> ApplyOutcome {
        let view = match plan_view(op.plan) {
            Some(v) => v,
            None => return ApplyOutcome::Held(ApplyHold::PlanOutOfBounds),
        };
        let item = LogicalId::new(view.item.clone());
        if !op.plan.effects().contains(&op.effect) {
            return ApplyOutcome::Held(ApplyHold::NotInPlan);
        }
        if !op.plan.verify_approval(op.approval) {
            return ApplyOutcome::Held(ApplyHold::ApprovalDrift);
        }
        let proof = match op.history {
            Some(p) => p,
            None => return ApplyOutcome::Held(ApplyHold::NoVerifiedHistory),
        };
        let required: Vec<&str> = view.history.iter().map(String::as_str).collect();
        if required.is_empty()
            || proof.record.history_id() != *proof.verified.history_id()
            || proof.verified.subject() != &item
            || proof.record.subject() != &item
            || proof.record.source() != &op.preflight.binding
            || !(op.history_ok)(proof.record.reason())
            || !proof.verified.covers(&required)
        {
            return ApplyOutcome::Held(ApplyHold::HistoryMismatch);
        }

        let binding = op.preflight.binding.clone();
        let key = OperationKey::for_effect(&item, &op.effect);
        let mut expected_fields = op.preflight.fields.clone();
        expected_fields.insert(op.field_id.to_string(), op.value.clone());

        let known = state.ledger.entry(&key).map(|e| e.state.clone());
        let decision = match known {
            None | Some(LedgerState::Refused) | Some(LedgerState::RetryAuthorized(_)) => {
                // Refresh the target itself, then run the step-4
                // guard check over every peer.
                let refreshed = match target.read_item(&binding.native_id) {
                    Ok(Observation::Known(p)) if p.binding.native_id == binding.native_id => {
                        p.binding.revision
                    }
                    _ => return ApplyOutcome::Held(ApplyHold::TargetUnreadable),
                };
                let mut peers = op.other_peers;
                peers.push(RefreshedPeer {
                    preflight: binding.clone(),
                    refreshed,
                });
                let guard =
                    effective_guard(target.guard_capability(), UPDATE_OPERATION, op.evidence);
                let decision = guard_check(op.plan, op.approval, &peers, guard, op.weaker);
                match &decision {
                    GuardDecision::NeedsReview { reason } => {
                        return ApplyOutcome::Held(ApplyHold::NeedsReview(*reason));
                    }
                    GuardDecision::Conflict {
                        native_id,
                        expected,
                        actual,
                    } => {
                        return ApplyOutcome::Conflict(ApplyConflict::Revision {
                            native_id: native_id.clone(),
                            expected: expected.clone(),
                            actual: actual.clone(),
                        });
                    }
                    GuardDecision::GuardedReady { .. } | GuardDecision::WeakerModeReady { .. } => {}
                }
                Some(decision)
            }
            _ => None,
        };

        let landed: Option<NativeBinding> = match state.ledger.begin(&key) {
            BeginDecision::AlreadyEffective(receipt) => {
                if let (Some(LedgerState::Verified(_)), Some(b)) = (&known, &receipt.binding) {
                    return ApplyOutcome::Verified(ApplyReceipt {
                        operation_key: key.clone(),
                        binding: b.clone(),
                        residual_risk: Self::residual_risk(state, &key),
                    });
                }
                receipt.binding
            }
            BeginDecision::MustReconcile => match self.reconcile_update(
                state,
                target,
                &key,
                op.preflight,
                &expected_fields,
                op.caps,
            ) {
                Step::Landed(b) => b,
                Step::Stop(outcome) => return outcome,
            },
            BeginDecision::Proceed => {
                let decision = match decision {
                    Some(d) => d,
                    None => {
                        let _ = state.ledger.record_refused(&key);
                        return ApplyOutcome::Held(ApplyHold::TargetUnreadable);
                    }
                };
                if !self.journal_intent(state, &key, &item) {
                    return ApplyOutcome::Held(ApplyHold::JournalFailed);
                }
                let outcome = apply_guarded_update(
                    target,
                    &decision,
                    &binding,
                    op.field_id,
                    op.value.clone(),
                );
                let _ = state.ledger.record(&key, &outcome, &decision);
                match outcome {
                    WriteOutcome::Accepted { binding } => Some(binding),
                    WriteOutcome::Conflict {
                        native_id,
                        expected,
                        actual,
                    } => {
                        return ApplyOutcome::Conflict(ApplyConflict::Revision {
                            native_id,
                            expected,
                            actual,
                        });
                    }
                    WriteOutcome::Refused { detail } => return ApplyOutcome::Refused { detail },
                    WriteOutcome::UnknownOutcome { .. } => match self.reconcile_update(
                        state,
                        target,
                        &key,
                        op.preflight,
                        &expected_fields,
                        op.caps,
                    ) {
                        Step::Landed(b) => b,
                        Step::Stop(outcome) => return outcome,
                    },
                }
            }
        };
        if !self.accepted(state, &key, &item) {
            return ApplyOutcome::Held(ApplyHold::JournalFailed);
        }
        let expect = Expectation {
            native_id: binding.native_id.clone(),
            revision: landed.as_ref().map(|b| b.revision.clone()),
            not_revision: Some(binding.revision.clone()),
            fields: expected_fields,
        };
        self.verify(state, target, &key, &item, &expect)
    }

    /// Reconcile a lost update reply by reading the item: the
    /// expected projection means it landed; the untouched preflight
    /// projection is a negative lookup; anything else is
    /// contradictory and stays unknown. Never sends a write.
    fn reconcile_update(
        &self,
        state: &mut ApplyState,
        target: &dyn ItemReadPort,
        key: &OperationKey,
        preflight: &ItemProjection,
        expected_fields: &BTreeMap<String, FieldValue>,
        caps: LookupCapabilities,
    ) -> Step {
        let lookup = match target.read_item(&preflight.binding.native_id) {
            Ok(Observation::Known(p)) if p.binding.native_id == preflight.binding.native_id => {
                if &p.fields == expected_fields && p.binding.revision != preflight.binding.revision
                {
                    LookupResult::Found(p.binding)
                } else if p == *preflight {
                    LookupResult::NotFound
                } else {
                    return Step::Stop(ApplyOutcome::Held(ApplyHold::ContradictoryLookup));
                }
            }
            Ok(Observation::Absent) | Ok(Observation::Known(_)) => {
                return Step::Stop(ApplyOutcome::Held(ApplyHold::ContradictoryLookup));
            }
            Ok(Observation::Unsupported) => LookupResult::Unsupported,
            Ok(_) | Err(_) => LookupResult::Unavailable,
        };
        match state.ledger.reconcile(key, caps, &lookup, None) {
            Ok(resolution) => Self::resolution_step(resolution),
            Err(_) => Step::Stop(ApplyOutcome::Held(ApplyHold::Unknown(
                HoldReason::LookupUnavailable,
            ))),
        }
    }
}

/// The result of reconciling a lost reply: the effect landed (with
/// its binding when known), or the call stops with an outcome.
enum Step {
    Landed(Option<NativeBinding>),
    Stop(ApplyOutcome),
}

struct InPlace<'a> {
    plan: &'a Plan,
    approval: &'a PlanApproval,
    preflight: &'a ItemProjection,
    effect: PlannedEffect,
    field_id: &'a str,
    value: FieldValue,
    other_peers: Vec<RefreshedPeer>,
    evidence: &'a [GuardEvidence],
    weaker: Option<&'a WeakerModeApproval>,
    history: Option<HistoryProof<'a>>,
    history_ok: fn(HistoryReason) -> bool,
    caps: LookupCapabilities,
}

/// History reasons that record a deletion. A rotation
/// (`RetiredSuperseded`), a move or an unverified absence never
/// authorizes a retirement.
fn is_deletion_reason(reason: HistoryReason) -> bool {
    matches!(
        reason,
        HistoryReason::DeletedOnSource
            | HistoryReason::ScopeRemoved
            | HistoryReason::Revoked
            | HistoryReason::Compromised
            | HistoryReason::DuplicateInvalid
    )
}

// ---------------------------------------------------------------
// Fake provider
// ---------------------------------------------------------------

/// One recorded call against [`FakeApplyProvider`], in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyCall {
    Read {
        native_id: String,
    },
    Update {
        native_id: String,
        field_id: String,
    },
    Create {
        operation_key: String,
    },
    Lookup {
        operation_key: String,
    },
    /// A name-addressed put. Always refused; any occurrence fails
    /// the forbidden-call oracle.
    ForbiddenPut {
        name: String,
    },
}

struct FakeApplyItem {
    revision: Revision,
    fields: BTreeMap<String, FieldValue>,
}

#[derive(Default)]
struct FakeApplyInner {
    items: BTreeMap<NativeId, FakeApplyItem>,
    created: BTreeMap<OperationKey, NativeBinding>,
    calls: Vec<ApplyCall>,
    next_native: u64,
    next_revision: u64,
    lose_next_create_reply: bool,
    lose_next_update_reply: bool,
    deny_reads_after_next_update: bool,
    deny_reads: bool,
    rewrite_envelope_on_update: Option<String>,
}

/// An in-memory target that keeps whole items (URL, autofill and
/// unknown fields included), updates in place by native ID under a
/// revision precondition, creates new items under a key, and
/// refuses every name-addressed put. It never deletes and never
/// replaces an existing native ID. Synthetic fixtures only.
pub struct FakeApplyProvider {
    guard: GuardLevel,
    caps: LookupCapabilities,
    inner: Mutex<FakeApplyInner>,
}

impl FakeApplyProvider {
    pub fn new(guard: GuardLevel, caps: LookupCapabilities) -> FakeApplyProvider {
        FakeApplyProvider {
            guard,
            caps,
            inner: Mutex::new(FakeApplyInner {
                next_native: 1,
                next_revision: 1,
                ..FakeApplyInner::default()
            }),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, FakeApplyInner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn fresh_revision(inner: &mut FakeApplyInner) -> Revision {
        let n = inner.next_revision;
        inner.next_revision += 1;
        Revision::new(format!("apply-rev-{n}"))
    }

    fn mint(inner: &mut FakeApplyInner, fields: BTreeMap<String, FieldValue>) -> NativeBinding {
        let n = inner.next_native;
        inner.next_native += 1;
        let native_id = NativeId::new(format!("apply-native-{n}"));
        let revision = Self::fresh_revision(inner);
        inner.items.insert(
            native_id.clone(),
            FakeApplyItem {
                revision: revision.clone(),
                fields,
            },
        );
        NativeBinding::new(native_id, revision)
    }

    /// Seed one item (fixture setup, not traced).
    pub fn seed(&self, fields: Vec<(&str, FieldValue)>) -> ItemProjection {
        let fields: BTreeMap<String, FieldValue> = fields
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect();
        let mut inner = self.lock();
        let binding = Self::mint(&mut inner, fields.clone());
        ItemProjection { binding, fields }
    }

    /// An external edit outside Fleet (not traced): sets a field and
    /// moves the revision.
    pub fn external_edit(&self, native_id: &NativeId, field_id: &str, value: FieldValue) {
        let mut inner = self.lock();
        let revision = Self::fresh_revision(&mut inner);
        if let Some(item) = inner.items.get_mut(native_id) {
            item.fields.insert(field_id.to_string(), value);
            item.revision = revision;
        }
    }

    /// The item as stored (fixture inspection, not traced).
    pub fn item(&self, native_id: &NativeId) -> Option<ItemProjection> {
        self.lock().items.get(native_id).map(|item| ItemProjection {
            binding: NativeBinding::new(native_id.clone(), item.revision.clone()),
            fields: item.fields.clone(),
        })
    }

    pub fn item_count(&self) -> usize {
        self.lock().items.len()
    }

    pub fn calls(&self) -> Vec<ApplyCall> {
        self.lock().calls.clone()
    }

    pub fn update_count(&self) -> usize {
        self.count(|c| matches!(c, ApplyCall::Update { .. }))
    }

    pub fn create_count(&self) -> usize {
        self.count(|c| matches!(c, ApplyCall::Create { .. }))
    }

    pub fn forbidden_count(&self) -> usize {
        self.count(|c| matches!(c, ApplyCall::ForbiddenPut { .. }))
    }

    fn count(&self, f: impl Fn(&ApplyCall) -> bool) -> usize {
        self.lock().calls.iter().filter(|c| f(c)).count()
    }

    /// The next create applies, but its reply is lost.
    pub fn lose_next_create_reply(&self) {
        self.lock().lose_next_create_reply = true;
    }

    /// The next update applies, but its reply is lost.
    pub fn lose_next_update_reply(&self) {
        self.lock().lose_next_update_reply = true;
    }

    /// Reads are denied from the first update on.
    pub fn deny_reads_after_next_update(&self) {
        self.lock().deny_reads_after_next_update = true;
    }

    /// Deny (or allow) every read.
    pub fn set_deny_reads(&self, deny: bool) {
        self.lock().deny_reads = deny;
    }

    /// Each update also drops this unrelated field: a provider that
    /// rewrites the native envelope.
    pub fn rewrite_envelope_on_update(&self, dropped_field: &str) {
        self.lock().rewrite_envelope_on_update = Some(dropped_field.to_string());
    }
}

impl ItemReadPort for FakeApplyProvider {
    fn read_item(
        &self,
        native_id: &NativeId,
    ) -> Result<Observation<ItemProjection>, ProviderError> {
        let mut inner = self.lock();
        inner.calls.push(ApplyCall::Read {
            native_id: native_id.as_str().to_string(),
        });
        if inner.deny_reads {
            return Ok(Observation::Inaccessible);
        }
        Ok(match inner.items.get(native_id) {
            None => Observation::Absent,
            Some(item) => Observation::Known(ItemProjection {
                binding: NativeBinding::new(native_id.clone(), item.revision.clone()),
                fields: item.fields.clone(),
            }),
        })
    }
}

impl NativeUpdatePort for FakeApplyProvider {
    fn guard_capability(&self) -> GuardLevel {
        self.guard
    }

    fn read_native_field(
        &self,
        native_id: &NativeId,
        field_id: &str,
    ) -> Result<Observation<FieldValue>, ProviderError> {
        let mut inner = self.lock();
        inner.calls.push(ApplyCall::Read {
            native_id: native_id.as_str().to_string(),
        });
        if inner.deny_reads {
            return Ok(Observation::Inaccessible);
        }
        Ok(match inner.items.get(native_id) {
            None => Observation::Absent,
            Some(item) => match item.fields.get(field_id) {
                None => Observation::Absent,
                Some(v) => Observation::Known(v.clone()),
            },
        })
    }

    fn update_native(&self, req: &NativeUpdateRequest) -> Result<Revision, ProviderError> {
        if req.guard_insufficient() {
            return Err(ProviderError::GuardRefused {
                detail: format!(
                    "protected field {} under guard {}",
                    req.field_id,
                    req.guard.as_str()
                ),
            });
        }
        if req.guard != GuardLevel::Unguarded && req.guard != self.guard {
            return Err(ProviderError::GuardRefused {
                detail: "request claims a guard the port does not prove".to_string(),
            });
        }
        let mut inner = self.lock();
        let revision = Self::fresh_revision(&mut inner);
        let dropped = inner.rewrite_envelope_on_update.clone();
        let item = match inner.items.get_mut(&req.binding.native_id) {
            None => {
                return Err(ProviderError::Inaccessible {
                    native_id: req.binding.native_id.clone(),
                });
            }
            Some(item) => item,
        };
        if item.revision != req.binding.revision {
            return Err(ProviderError::RevisionMismatch {
                native_id: req.binding.native_id.clone(),
                expected: req.binding.revision.clone(),
                actual: item.revision.clone(),
            });
        }
        item.fields.insert(req.field_id.clone(), req.value.clone());
        if let Some(field) = dropped {
            item.fields.remove(&field);
        }
        item.revision = revision.clone();
        inner.calls.push(ApplyCall::Update {
            native_id: req.binding.native_id.as_str().to_string(),
            field_id: req.field_id.clone(),
        });
        if inner.deny_reads_after_next_update {
            inner.deny_reads_after_next_update = false;
            inner.deny_reads = true;
        }
        if inner.lose_next_update_reply {
            inner.lose_next_update_reply = false;
            return Err(ProviderError::UnknownOutcome {
                detail: "injected fault: reply lost after apply".to_string(),
            });
        }
        Ok(revision)
    }
}

impl CounterpartCreatePort for FakeApplyProvider {
    fn lookup_capabilities(&self) -> LookupCapabilities {
        self.caps
    }

    fn create_counterpart(&self, req: &CreateRequest) -> Result<NativeBinding, ProviderError> {
        let mut inner = self.lock();
        inner.calls.push(ApplyCall::Create {
            operation_key: req.operation_key.as_str().to_string(),
        });
        // Honest: no dedup. A second create with the same key makes a
        // second item, so a blind retry would be visible.
        let binding = Self::mint(&mut inner, req.fields.clone());
        inner
            .created
            .insert(req.operation_key.clone(), binding.clone());
        if inner.lose_next_create_reply {
            inner.lose_next_create_reply = false;
            return Err(ProviderError::UnknownOutcome {
                detail: "injected fault: reply lost after create".to_string(),
            });
        }
        Ok(binding)
    }

    fn lookup_created(&self, key: &OperationKey) -> Result<Option<NativeBinding>, ProviderError> {
        let mut inner = self.lock();
        inner.calls.push(ApplyCall::Lookup {
            operation_key: key.as_str().to_string(),
        });
        // A provider without a lookup primitive cannot answer.
        if self.caps.lookup == LookupKind::None {
            return Err(ProviderError::Unsupported {
                operation: "lookup_created",
            });
        }
        let found = inner.created.get(key).cloned();
        Ok(found.map(|b| {
            let revision = inner
                .items
                .get(&b.native_id)
                .map(|i| i.revision.clone())
                .unwrap_or_else(|| b.revision.clone());
            NativeBinding::new(b.native_id, revision)
        }))
    }
}

impl GenericPutPort for FakeApplyProvider {
    /// Refused, always: a name-addressed put could delete and
    /// recreate an existing item under a new native ID.
    fn put_by_name(&self, name: &str, _value: &SecretValue) -> Result<(), ProviderError> {
        self.lock().calls.push(ApplyCall::ForbiddenPut {
            name: name.to_string(),
        });
        Err(ProviderError::Unsupported {
            operation: "put_by_name",
        })
    }
}
