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

use std::collections::HashSet;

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

/// Validation failure for [`try_plan_fields`] when replay inputs violate
/// structural invariants (mismatched parallel slices, malformed field IDs,
/// or duplicate field IDs within a single item plan).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanInputError {
    /// `specs` and `inputs` lengths differ.
    LengthMismatch {
        /// Number of field specs supplied.
        specs_len: usize,
        /// Number of field inputs supplied.
        inputs_len: usize,
    },
    /// A `field_id` is empty, has leading/trailing whitespace, or contains
    /// ASCII control characters (which would break line-oriented serialization).
    InvalidFieldId {
        /// Index of the malformed field spec.
        index: usize,
    },
    /// The same `field_id` appeared more than once in `specs`.
    DuplicateFieldId {
        /// The duplicated field identifier.
        field_id: String,
    },
}

fn is_valid_field_id(field_id: &str) -> bool {
    !field_id.is_empty()
        && field_id.trim() == field_id
        && !field_id.bytes().any(|b| b.is_ascii_control())
}

fn duplicate_field_ids(specs: &[FieldSpec]) -> HashSet<&str> {
    let mut seen: HashSet<&str> = HashSet::with_capacity(specs.len());
    let mut dupes: HashSet<&str> = HashSet::new();
    for spec in specs {
        if !seen.insert(spec.field_id.as_str()) {
            dupes.insert(spec.field_id.as_str());
        }
    }
    dupes
}

/// Non-panicking checked variant of [`plan_fields`]: rejects mismatched
/// `specs`/`inputs` lengths, malformed `field_id` values, and duplicate
/// `field_id` entries before planning.
pub fn try_plan_fields(
    specs: &[FieldSpec],
    inputs: &[FieldInput],
    local_mapping: MappingVersion,
    remote_mapping: MappingVersion,
) -> Result<PlanOutcome, PlanInputError> {
    if specs.len() != inputs.len() {
        return Err(PlanInputError::LengthMismatch {
            specs_len: specs.len(),
            inputs_len: inputs.len(),
        });
    }
    let mut seen: HashSet<&str> = HashSet::with_capacity(specs.len());
    for (index, spec) in specs.iter().enumerate() {
        if !is_valid_field_id(&spec.field_id) {
            return Err(PlanInputError::InvalidFieldId { index });
        }
        if !seen.insert(spec.field_id.as_str()) {
            return Err(PlanInputError::DuplicateFieldId {
                field_id: spec.field_id.clone(),
            });
        }
    }
    Ok(plan_fields(specs, inputs, local_mapping, remote_mapping))
}

/// Plan one item's fields. `specs` and `inputs` are parallel
/// (same length, same field order); the output preserves that
/// order exactly, so planning is deterministic. A mapping
/// mismatch between the peers holds every field. Malformed or
/// duplicated `field_id` entries also fail closed as holds so
/// tampered offline replay batches cannot pass `is_clean()`.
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
    let duplicates = duplicate_field_ids(specs);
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
            } else if !is_valid_field_id(&spec.field_id)
                || duplicates.contains(spec.field_id.as_str())
            {
                FieldDecision::Hold {
                    reason: HoldReason::UnresolvedObservation,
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
/// agree. Conflicts, holds, and decisions that are not grounded
/// in `input`'s evidence select nothing.
pub fn selected_state(
    decision: &FieldDecision,
    input: &FieldInput,
) -> Option<Observation<FieldValue>> {
    let (b, l, r) = (&input.base, &input.local, &input.remote);
    match decision {
        FieldDecision::Agree => (l == r && is_evidence(l)).then(|| l.clone()),
        FieldDecision::TakeLocal => {
            (is_evidence(b) && is_evidence(l) && is_evidence(r) && r == b && l != b)
                .then(|| l.clone())
        }
        FieldDecision::TakeRemote => {
            (is_evidence(b) && is_evidence(l) && is_evidence(r) && l == b && r != b)
                .then(|| r.clone())
        }
        FieldDecision::Conflict { .. } | FieldDecision::Hold { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SecretValue;

    fn known(v: &str) -> Observation<FieldValue> {
        Observation::Known(FieldValue::Present(SecretValue::from_resolved(
            v.to_string(),
        )))
    }

    #[test]
    fn selected_state_rejects_ungrounded_or_forged_decisions() {
        let divergent = FieldInput {
            base: known("v1"),
            local: known("v2"),
            remote: known("v3"),
        };
        assert_eq!(selected_state(&FieldDecision::Agree, &divergent), None);
        assert_eq!(selected_state(&FieldDecision::TakeLocal, &divergent), None);
        assert_eq!(selected_state(&FieldDecision::TakeRemote, &divergent), None);

        let unseen = FieldInput {
            base: known("v1"),
            local: Observation::Inaccessible,
            remote: Observation::Inaccessible,
        };
        assert_eq!(selected_state(&FieldDecision::Agree, &unseen), None);
        assert_eq!(selected_state(&FieldDecision::TakeLocal, &unseen), None);
        assert_eq!(selected_state(&FieldDecision::TakeRemote, &unseen), None);

        let take_local = FieldInput {
            base: known("v1"),
            local: known("v2"),
            remote: known("v1"),
        };
        assert_eq!(
            selected_state(&FieldDecision::TakeLocal, &take_local),
            Some(known("v2"))
        );
        assert_eq!(
            selected_state(&FieldDecision::TakeRemote, &take_local),
            None
        );
    }

    #[test]
    fn plan_fields_holds_malformed_and_duplicate_field_ids() {
        let specs = vec![
            FieldSpec {
                field_id: "dup".to_string(),
                protected: true,
            },
            FieldSpec {
                field_id: "dup".to_string(),
                protected: true,
            },
            FieldSpec {
                field_id: "bad
id"
                .to_string(),
                protected: false,
            },
            FieldSpec {
                field_id: "  ".to_string(),
                protected: false,
            },
        ];
        let same = FieldInput {
            base: known("v1"),
            local: known("v1"),
            remote: known("v1"),
        };
        let inputs = vec![same.clone(), same.clone(), same.clone(), same];
        let out = plan_fields(&specs, &inputs, MappingVersion(1), MappingVersion(1));
        assert!(!out.is_clean());
        for fp in &out.fields {
            assert_eq!(
                fp.decision,
                FieldDecision::Hold {
                    reason: HoldReason::UnresolvedObservation
                }
            );
        }
    }

    #[test]
    fn try_plan_fields_rejects_mismatched_lengths_invalid_and_duplicate_ids() {
        let spec_a = FieldSpec {
            field_id: "api_key".to_string(),
            protected: true,
        };
        let inp = FieldInput {
            base: known("v1"),
            local: known("v1"),
            remote: known("v1"),
        };
        assert_eq!(
            try_plan_fields(&[spec_a.clone()], &[], MappingVersion(1), MappingVersion(1)),
            Err(PlanInputError::LengthMismatch {
                specs_len: 1,
                inputs_len: 0,
            })
        );
        assert_eq!(
            try_plan_fields(
                &[FieldSpec {
                    field_id: "bad\rid".to_string(),
                    protected: false,
                }],
                &[inp.clone()],
                MappingVersion(1),
                MappingVersion(1),
            ),
            Err(PlanInputError::InvalidFieldId { index: 0 })
        );
        assert_eq!(
            try_plan_fields(
                &[spec_a.clone(), spec_a],
                &[inp.clone(), inp],
                MappingVersion(1),
                MappingVersion(1),
            ),
            Err(PlanInputError::DuplicateFieldId {
                field_id: "api_key".to_string(),
            })
        );
    }
}
