//! REC-02 planner tests (issue #18372, plan step 3).
//!
//! Oracles, per the plan: an independent Boolean truth-table
//! reference model written separately from the implementation,
//! and the round-trip property (a selected state re-planned
//! against itself agrees). The proptest generates B/L/R states,
//! mapping versions, and clock readings — the clock readings are
//! fed to the reference harness precisely to prove the decision
//! cannot depend on them: the planner API has no clock input.
//!
//! Red state before this slice: `reconcile::planner` was the
//! inert step-1 placeholder (only an `OWNING_STEP` constant), so
//! the named test could not compile against it — that was the
//! recorded failing state.

use fleet_secrets::SecretValue;
use fleet_secrets::model::{FieldValue, MappingVersion, Observation};
use fleet_secrets::reconcile::planner::{
    ConflictKind, FieldDecision, FieldInput, FieldSpec, HoldReason, decide_field, plan_fields,
    selected_state,
};

fn present(v: &str) -> Observation<FieldValue> {
    Observation::Known(FieldValue::Present(SecretValue::from_resolved(
        v.to_string(),
    )))
}

fn spec(protected: bool) -> FieldSpec {
    FieldSpec {
        field_id: "password".to_string(),
        protected,
    }
}

fn input(
    base: Observation<FieldValue>,
    local: Observation<FieldValue>,
    remote: Observation<FieldValue>,
) -> FieldInput {
    FieldInput {
        base,
        local,
        remote,
    }
}

/// Headline test (plan-named): divergent protected fields never
/// timestamp-win. Whichever side's clock reads later, the
/// decision is the same protected conflict — the harness passes
/// both clock orders through a wrapper that mirrors the real
/// call, and the planner (which takes no clock at all) cannot
/// see them.
#[test]
fn divergent_protected_fields_never_timestamp_win() {
    let divergent = input(
        present("base-value"),
        present("local-value"),
        present("remote-value"),
    );
    // A test-local clock-carrying wrapper: the clocks exist in
    // the harness and are deliberately not planner inputs.
    let decide_with_clocks = |local_ts: u64, remote_ts: u64| {
        let _ = (local_ts, remote_ts);
        decide_field(&spec(true), &divergent)
    };
    let local_newer = decide_with_clocks(200, 100);
    let remote_newer = decide_with_clocks(100, 200);
    let equal_clocks = decide_with_clocks(150, 150);
    assert_eq!(local_newer, remote_newer);
    assert_eq!(remote_newer, equal_clocks);
    assert_eq!(
        local_newer,
        FieldDecision::Conflict {
            kind: ConflictKind::ProtectedDivergence
        },
        "a protected divergence is a conflict at every clock reading"
    );
}

/// The full truth table over known states, checked exhaustively
/// against the table written in the module contract.
#[test]
fn truth_table_over_known_states() {
    let b = present("b");
    let l = present("l");
    let r = present("r");
    // Unchanged.
    assert_eq!(
        decide_field(&spec(false), &input(b.clone(), b.clone(), b.clone())),
        FieldDecision::Agree
    );
    // Only remote moved.
    assert_eq!(
        decide_field(&spec(false), &input(b.clone(), b.clone(), r.clone())),
        FieldDecision::TakeRemote
    );
    // Only local moved.
    assert_eq!(
        decide_field(&spec(false), &input(b.clone(), l.clone(), b.clone())),
        FieldDecision::TakeLocal
    );
    // Both moved identically.
    assert_eq!(
        decide_field(&spec(false), &input(b.clone(), l.clone(), l.clone())),
        FieldDecision::Agree
    );
    // Both moved differently: conflict, kind follows protection.
    assert_eq!(
        decide_field(&spec(false), &input(b.clone(), l.clone(), r.clone())),
        FieldDecision::Conflict {
            kind: ConflictKind::UnprotectedDivergence
        }
    );
    assert_eq!(
        decide_field(&spec(true), &input(b, l, r)),
        FieldDecision::Conflict {
            kind: ConflictKind::ProtectedDivergence
        }
    );
}

/// Null, empty, and absent are three different states: moving
/// between them is a real change, and confusing them would lose
/// typed fidelity.
#[test]
fn null_empty_absent_are_distinct_states() {
    let null = Observation::Known(FieldValue::Null);
    let empty = Observation::Known(FieldValue::Empty);
    let absent = Observation::Absent;
    // base null, local empty, remote null → only local moved.
    assert_eq!(
        decide_field(&spec(false), &input(null.clone(), empty, null.clone())),
        FieldDecision::TakeLocal
    );
    // base null, local absent, remote null → only local moved.
    assert_eq!(
        decide_field(&spec(false), &input(null.clone(), absent, null.clone())),
        FieldDecision::TakeLocal
    );
    // base null, local empty, remote absent → divergent.
    assert!(
        decide_field(
            &spec(false),
            &input(
                null,
                Observation::Known(FieldValue::Empty),
                Observation::Absent
            )
        )
        .is_conflict()
    );
}

/// Unseen is not evidence: inaccessible/unknown/unsupported
/// observations hold the field unless both peers trivially agree
/// on a fully-known state.
#[test]
fn unresolved_observations_hold() {
    let b = present("b");
    assert_eq!(
        decide_field(
            &spec(false),
            &input(b.clone(), Observation::Inaccessible, present("r"))
        ),
        FieldDecision::Hold {
            reason: HoldReason::UnresolvedObservation
        }
    );
    assert_eq!(
        decide_field(
            &spec(false),
            &input(Observation::Unknown, present("l"), present("r"))
        ),
        FieldDecision::Hold {
            reason: HoldReason::UnresolvedObservation
        }
    );
    // Both peers report the same known state: agreement stands
    // even though the base observation is unresolved — nothing is
    // being taken on unseen evidence.
    assert_eq!(
        decide_field(
            &spec(false),
            &input(Observation::Unsupported, present("x"), present("x"))
        ),
        FieldDecision::Agree
    );
}

/// A mapping mismatch holds the whole plan; it is never a
/// conversion, even for fields that would otherwise agree.
#[test]
fn mapping_mismatch_holds_everything() {
    let specs = vec![spec(false)];
    let inputs = vec![input(present("b"), present("b"), present("b"))];
    let outcome = plan_fields(&specs, &inputs, MappingVersion(1), MappingVersion(2));
    assert!(!outcome.is_clean());
    assert_eq!(
        outcome.fields[0].decision,
        FieldDecision::Hold {
            reason: HoldReason::MappingMismatch
        }
    );
    let outcome = plan_fields(&specs, &inputs, MappingVersion(1), MappingVersion(1));
    assert!(outcome.is_clean());
}

// ----------------------------------------------------------------
// Reference model + proptest. The reference is an independent
// restatement of the truth table over a small state alphabet;
// the generator also produces clock readings, which the harness
// threads through and the decision must ignore.
// ----------------------------------------------------------------

/// State alphabet for generated inputs: three known values plus
/// the four non-value observation states.
fn arb_state() -> impl proptest::strategy::Strategy<Value = u8> {
    0u8..7
}

fn state(code: u8) -> Observation<FieldValue> {
    match code {
        0 => present("v0"),
        1 => present("v1"),
        2 => present("v2"),
        3 => Observation::Absent,
        4 => Observation::Inaccessible,
        5 => Observation::Unknown,
        _ => Observation::Unsupported,
    }
}

/// Independent reference decision, restated from the acceptance
/// truth table (not shared code with the implementation).
fn reference_decision(
    protected: bool,
    b: &Observation<FieldValue>,
    l: &Observation<FieldValue>,
    r: &Observation<FieldValue>,
) -> FieldDecision {
    let evidence =
        |o: &Observation<FieldValue>| matches!(o, Observation::Known(_) | Observation::Absent);
    if l == r && evidence(l) {
        return FieldDecision::Agree;
    }
    if !evidence(b) || !evidence(l) || !evidence(r) {
        return FieldDecision::Hold {
            reason: HoldReason::UnresolvedObservation,
        };
    }
    if l == r {
        return FieldDecision::Agree;
    }
    if l == b {
        return FieldDecision::TakeRemote;
    }
    if r == b {
        return FieldDecision::TakeLocal;
    }
    FieldDecision::Conflict {
        kind: if protected {
            ConflictKind::ProtectedDivergence
        } else {
            ConflictKind::UnprotectedDivergence
        },
    }
}

proptest::proptest! {
    #[test]
    fn planner_matches_reference_and_ignores_clocks(
        b in arb_state(),
        l in arb_state(),
        r in arb_state(),
        protected in proptest::bool::ANY,
        local_ts in 0u64..1_000_000,
        remote_ts in 0u64..1_000_000,
    ) {
        let inp = input(state(b), state(l), state(r));
        // Clock readings are generated and present in the harness;
        // the decision must be a function of the typed states only.
        let _ = (local_ts, remote_ts);
        let decision = decide_field(&spec(protected), &inp);
        proptest::prop_assert_eq!(
            decision,
            reference_decision(protected, &inp.base, &inp.local, &inp.remote)
        );
        // Round trip: a selected state, re-planned with both peers
        // at that state, agrees — decisions are reversible.
        if let Some(selected) = selected_state(&decision, &inp) {
            let replanned = decide_field(
                &spec(protected),
                &input(inp.base.clone(), selected.clone(), selected),
            );
            proptest::prop_assert_eq!(replanned, FieldDecision::Agree);
        }
    }
}
