//! Pure fieldwise three-way planner (REC-02, step 3 of the
//! fleet-reconciliation plan for #9159).
//!
//! For each field the planner compares three observations —
//! base (B), local (L), remote (R) — and emits exactly one
//! decision from a closed truth table:
//!
//! | L vs B | R vs B | L vs R | decision |
//! |--------|--------|--------|----------|
//! | equal  | equal  | equal  | `Agree` |
//! | equal  | differ | differ | `TakeRemote` (only remote moved) |
//! | differ | equal  | differ | `TakeLocal` (only local moved) |
//! | differ | differ | equal  | `Agree` (both moved to the same state) |
//! | differ | differ | differ | `Conflict` — divergent, never auto-resolved |
//!
//! **No timestamp is a truth-selection input.** This module has
//! no clock parameter, no time type, and no ordering input other
//! than the typed states themselves: a divergent field is a
//! conflict at every clock reading, and a protected divergent
//! field is a protected conflict — it can never be won by the
//! side whose clock happens to be later (P03).
//!
//! Observation discipline (step-1 model): `Absent` is a real
//! state, distinct from `Known(Null)` and `Known(Empty)`; an
//! `Inaccessible`, `Unknown`, or `Unsupported` observation is
//! not evidence and can never ground a take decision — when the
//! two peers do not trivially agree on a fully-known state, the
//! field is a `Hold`, not a guess.
//!
//! Mapping discipline: both peers must be speaking the same
//! mapping version. A mismatch holds the whole plan — it is
//! never a conversion.
//!
//! Pure: no provider calls, no storage, no effects. The output
//! is decisions; turning decisions into guarded effects is the
//! executor's step, not this one's.

pub use crate::model::{FieldValue, MappingVersion, Observation};

/// Static description of one field the planner may consider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldSpec {
    pub field_id: String,
    /// Protected fields carry secret material or identity data.
    /// A protected divergence is a distinct conflict kind that no
    /// automatic rule in this programme may resolve.
    pub protected: bool,
}

/// The three observations of one field: the verified base, and
/// each peer's current observation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldInput {
    pub base: Observation<FieldValue>,
    pub local: Observation<FieldValue>,
    pub remote: Observation<FieldValue>,
}

/// Why a field is held rather than decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldReason {
    /// At least one observation is `Inaccessible`, `Unknown`, or
    /// `Unsupported` and the peers do not trivially agree on a
    /// fully-known state. Unseen is not absent, and not a value.
    UnresolvedObservation,
    /// The two peers are not speaking the same mapping version.
    MappingMismatch,
}

/// Why a field is in conflict.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictKind {
    /// Both peers diverged from base to different states, and the
    /// field is protected: no automatic resolution exists.
    ProtectedDivergence,
    /// Both peers diverged from base to different states.
    UnprotectedDivergence,
}

/// One field's planning decision. Closed set: a decision not
/// listed here cannot be planned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldDecision {
    /// The peers agree (unchanged, or both moved identically):
    /// no effect.
    Agree,
    /// Only the local peer moved: the local state is the plan.
    TakeLocal,
    /// Only the remote peer moved: the remote state is the plan.
    TakeRemote,
    /// Divergent states: a human/typed resolution is required.
    Conflict { kind: ConflictKind },
    /// Not enough evidence to decide.
    Hold { reason: HoldReason },
}

impl FieldDecision {
    pub fn is_conflict(&self) -> bool {
        matches!(self, FieldDecision::Conflict { .. })
    }

    pub fn is_hold(&self) -> bool {
        matches!(self, FieldDecision::Hold { .. })
    }

    /// True when the decision needs no resolution step.
    pub fn is_clean(&self) -> bool {
        matches!(
            self,
            FieldDecision::Agree | FieldDecision::TakeLocal | FieldDecision::TakeRemote
        )
    }
}

/// One planned field: its spec and its decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldPlan {
    pub field_id: String,
    pub protected: bool,
    pub decision: FieldDecision,
}

/// The outcome of planning one item's fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanOutcome {
    pub fields: Vec<FieldPlan>,
}

impl PlanOutcome {
    /// True when every field decided cleanly (no conflict, no
    /// hold): only then may a later step turn decisions into
    /// effects.
    pub fn is_clean(&self) -> bool {
        self.fields.iter().all(|f| f.decision.is_clean())
    }

    /// The fields that block a clean plan, in input order.
    pub fn blockers(&self) -> Vec<&FieldPlan> {
        self.fields
            .iter()
            .filter(|f| !f.decision.is_clean())
            .collect()
    }
}

/// True when an observation is fully known evidence: `Known(_)`
/// or a definitive `Absent`. The other three states are not
/// evidence of any value or of absence.
fn is_evidence<T>(obs: &Observation<T>) -> bool {
    matches!(obs, Observation::Known(_) | Observation::Absent)
}

/// Decide one field from its three observations. This is the
/// whole truth table; there is no other input — in particular
/// no clock, no timestamp, and no peer priority.
pub fn decide_field(spec: &FieldSpec, input: &FieldInput) -> FieldDecision {
    let (b, l, r) = (&input.base, &input.local, &input.remote);
    // Trivial agreement on fully-known state needs no evidence
    // rule beyond equality: both peers report the same thing.
    if l == r && is_evidence(l) {
        return FieldDecision::Agree;
    }
    // Anything not fully observed on any side is a hold when the
    // peers do not trivially agree: unseen never becomes a take.
    if !is_evidence(b) || !is_evidence(l) || !is_evidence(r) {
        return FieldDecision::Hold {
            reason: HoldReason::UnresolvedObservation,
        };
    }
    if l == r {
        // Both moved identically (the evidence case above already
        // returned; this covers equality re-checked after the
        // evidence gate for completeness of the table).
        return FieldDecision::Agree;
    }
    if l == b {
        return FieldDecision::TakeRemote;
    }
    if r == b {
        return FieldDecision::TakeLocal;
    }
    // Both moved, to different states: divergent. Protected or
    // not, no automatic rule — and no clock — picks a winner.
    FieldDecision::Conflict {
        kind: if spec.protected {
            ConflictKind::ProtectedDivergence
        } else {
            ConflictKind::UnprotectedDivergence
        },
    }
}

/// Plan one item's fields. `specs` and `inputs` are parallel
/// (same length, same field order); the output preserves that
/// order exactly, so planning is deterministic. A mapping
/// mismatch between the peers holds every field.
pub fn plan_fields(
    specs: &[FieldSpec],
    inputs: &[FieldInput],
    local_mapping: MappingVersion,
    remote_mapping: MappingVersion,
) -> PlanOutcome {
    assert_eq!(
        specs.len(),
        inputs.len(),
        "planner specs and inputs must be parallel"
    );
    let fields = specs
        .iter()
        .zip(inputs.iter())
        .map(|(spec, input)| FieldPlan {
            field_id: spec.field_id.clone(),
            protected: spec.protected,
            decision: if local_mapping != remote_mapping {
                FieldDecision::Hold {
                    reason: HoldReason::MappingMismatch,
                }
            } else {
                decide_field(spec, input)
            },
        })
        .collect();
    PlanOutcome { fields }
}

/// The state a clean decision selects, for round-trip checks:
/// planning again with both peers at the selected state must
/// agree. Conflicts and holds select nothing.
pub fn selected_state(
    decision: &FieldDecision,
    input: &FieldInput,
) -> Option<Observation<FieldValue>> {
    match decision {
        FieldDecision::Agree | FieldDecision::TakeLocal => Some(input.local.clone()),
        FieldDecision::TakeRemote => Some(input.remote.clone()),
        FieldDecision::Conflict { .. } | FieldDecision::Hold { .. } => None,
    }
}
