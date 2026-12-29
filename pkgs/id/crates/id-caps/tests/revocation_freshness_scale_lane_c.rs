//! Public-API contract tests for `id_caps::revocation_freshness` (#23396).
//!
//! Exercises cache-freshness contract composition (`stricter_of`), conflict
//! detection on diverged input kinds, frontier-before-age refusal precedence,
//! and clock-skew (`ConfirmedInFuture`) fail-closed handling.

use std::fmt::Debug;

use id_caps::revocation_freshness::{
    ContractConflict, FreshnessContract, FreshnessDecision, FreshnessRefusal, NamespaceContracts,
    PolicyPosition, decide,
};
use id_core::freshness::{Frontier, InputFrontier, InputId};

fn ensure_eq<T: PartialEq + Debug>(left: &T, right: &T, label: &str) -> Result<(), String> {
    if left == right {
        Ok(())
    } else {
        Err(format!("{label}: expected {right:?}, got {left:?}"))
    }
}

#[test]
fn stricter_of_takes_tighter_ttl_and_detects_incomparable_inputs() -> Result<(), String> {
    let base = FreshnessContract::max_age(120).with_required(Frontier::from_inputs(vec![(
        InputId::new("revocations"),
        InputFrontier::relation(10),
    )]));
    let profile = FreshnessContract::max_age(30).with_required(Frontier::from_inputs(vec![
        (InputId::new("revocations"), InputFrontier::relation(25)),
        (InputId::new("roles"), InputFrontier::list(4, 1)),
    ]));

    let combined = base
        .stricter_of(&profile)
        .map_err(|err| format!("compatible stricter_of failed: {err}"))?;
    ensure_eq(&combined.max_age_secs(), &Some(30), "tighter max_age wins")?;
    ensure_eq(&combined.label(), &"max-age+at-least", "combined label")?;
    ensure_eq(&combined.is_fail_closed(), &true, "combined is fail-closed")?;

    // Mixing Relation and List frontiers for the same InputId is incomparable.
    let incompatible = FreshnessContract::at_least(Frontier::from_inputs(vec![(
        InputId::new("revocations"),
        InputFrontier::list(1, 0),
    )]));
    let conflict = base.stricter_of(&incompatible);
    ensure_eq(
        &conflict,
        &Err(ContractConflict {
            input: InputId::new("revocations"),
        }),
        "incomparable input kinds produce ContractConflict",
    )?;

    Ok(())
}

#[test]
fn frontier_refusal_takes_precedence_over_staleness_and_clock_skew() -> Result<(), String> {
    let required = Frontier::from_inputs(vec![
        (InputId::new("revocations"), InputFrontier::relation(50)),
        (InputId::new("roles"), InputFrontier::relation(5)),
    ]);
    let mut contracts = NamespaceContracts::with_default(FreshnessContract::serve_and_name());
    contracts.declare(
        "billing",
        FreshnessContract::max_age(60).with_required(required),
    );

    // View is both stale (confirmed at 100, now=1_000) AND behind on revocations / missing roles.
    // Contract rule: required frontier is checked first.
    let lagging_and_stale = PolicyPosition::confirmed(
        Frontier::from_inputs(vec![(
            InputId::new("revocations"),
            InputFrontier::relation(49),
        )]),
        100,
    );
    ensure_eq(
        &contracts.decide("billing", &lagging_and_stale, 1_000),
        &FreshnessDecision::Refuse(FreshnessRefusal::Behind {
            missing: vec![InputId::new("roles")],
            lagging: vec![InputId::new("revocations")],
        }),
        "frontier refusal takes precedence over staleness",
    )?;

    // Once frontier is satisfied, a future confirmation timestamp fails closed under max-age.
    let satisfied = Frontier::from_inputs(vec![
        (InputId::new("revocations"), InputFrontier::relation(50)),
        (InputId::new("roles"), InputFrontier::relation(5)),
    ]);
    let future_pos = PolicyPosition::confirmed(satisfied.clone(), 2_000);
    ensure_eq(
        &contracts.decide("billing", &future_pos, 1_500),
        &FreshnessDecision::Refuse(FreshnessRefusal::ConfirmedInFuture {
            confirmed_at: 2_000,
            now: 1_500,
        }),
        "future confirmation refused under max-age",
    )?;

    // Exact boundary age == max_age_secs (60) is served; 61 is Stale.
    let at_boundary = PolicyPosition::confirmed(satisfied, 1_000);
    match decide(
        "billing",
        contracts.contract_for("billing"),
        &at_boundary,
        1_060,
    ) {
        FreshnessDecision::Serve(pos) => {
            ensure_eq(&pos.age_secs, &Some(60), "exact boundary age served")?;
            ensure_eq(&pos.contract, &"max-age+at-least", "served contract label")?;
        }
        FreshnessDecision::Refuse(err) => {
            return Err(format!("exact boundary should serve, refused with {err}"));
        }
    }

    ensure_eq(
        &contracts.decide("billing", &at_boundary, 1_061),
        &FreshnessDecision::Refuse(FreshnessRefusal::Stale {
            age_secs: 61,
            max_age_secs: 60,
        }),
        "age_secs == max_age_secs + 1 refused as Stale",
    )?;

    Ok(())
}
