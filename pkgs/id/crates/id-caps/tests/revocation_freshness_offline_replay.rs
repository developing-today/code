//! Defensive offline-replay verification tests for `id_caps::revocation_freshness`
//! (Refs #23396, Refs #4403; Track C per-namespace revocation-freshness contracts).
//!
//! Covers check-ordering precedence (required frontier before clock/age), clock-skew
//! future-confirmation refusal vs honest serve-and-name reporting, exact max-age
//! boundary semantics, diverged/incomparable frontier rejection, monotonic contract
//! composition via `stricter_of`, and per-namespace fallback isolation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_caps::revocation_freshness::{
    ContractConflict, FreshnessContract, FreshnessDecision, FreshnessRefusal, NamespaceContracts,
    PolicyPosition, decide,
};
use id_core::freshness::{Frontier, InputFrontier, InputId};

fn rel(name: &str, checkpoint: u64) -> (InputId, InputFrontier) {
    (InputId::new(name), InputFrontier::relation(checkpoint))
}

fn list(name: &str, head_seq: u64, tombstone_revision: u64) -> (InputId, InputFrontier) {
    (
        InputId::new(name),
        InputFrontier::list(head_seq, tombstone_revision),
    )
}

fn frontier(entries: Vec<(InputId, InputFrontier)>) -> Frontier {
    Frontier::from_inputs(entries)
}

#[test]
fn required_frontier_precedes_stale_and_future_clock_checks() {
    let required = frontier(vec![rel("revocations", 10)]);
    let contract = FreshnessContract::max_age(60).with_required(required);
    assert!(contract.is_fail_closed());
    assert_eq!(contract.label(), "max-age+at-least");

    // Simultaneously behind on revocations AND stale (age 500 > 60).
    let behind_and_stale = PolicyPosition::confirmed(frontier(vec![rel("revocations", 9)]), 1_000);
    let decision = decide("vault", &contract, &behind_and_stale, 1_500);
    assert!(decision.is_refused());
    let refusal = decision.refusal().expect("must refuse");
    assert!(refusal.is_frontier_mismatch());
    assert!(!refusal.is_temporal());
    assert_eq!(
        refusal,
        &FreshnessRefusal::Behind {
            missing: Vec::new(),
            lagging: vec![InputId::new("revocations")],
        }
    );
    assert_eq!(refusal.code(), "policy_view_behind_required");

    // Simultaneously missing revocations AND confirmed in the future (2_000 > 1_500).
    let missing_and_future = PolicyPosition::confirmed(frontier(Vec::new()), 2_000);
    let decision_future = decide("vault", &contract, &missing_and_future, 1_500);
    assert_eq!(
        decision_future.refusal(),
        Some(&FreshnessRefusal::Behind {
            missing: vec![InputId::new("revocations")],
            lagging: Vec::new(),
        })
    );
}

#[test]
fn clock_skew_confirmed_in_future_fails_closed_under_max_age_but_serves_honestly_under_serve_and_name() {
    let view = frontier(vec![rel("revocations", 5)]);
    let future_pos = PolicyPosition::confirmed(view, 1_001);

    // Under max-age, even 1s of future confirmation skew must fail closed (never clamp to 0s).
    let max_age_contract = FreshnessContract::max_age(300);
    let refused = decide("billing", &max_age_contract, &future_pos, 1_000);
    assert_eq!(
        refused.refusal(),
        Some(&FreshnessRefusal::ConfirmedInFuture {
            confirmed_at: 1_001,
            now: 1_000,
        })
    );
    assert_eq!(
        refused.refusal().map(FreshnessRefusal::code),
        Some("policy_view_confirmed_in_future")
    );
    assert!(refused.refusal().is_some_and(FreshnessRefusal::is_temporal));

    // Under serve-and-name, future confirmation is served with age_secs == None (no fabricated age).
    let open = FreshnessContract::serve_and_name();
    assert!(!open.is_fail_closed());
    let served = decide("notes", &open, &future_pos, 1_000);
    let pos = served.position().expect("serve-and-name never refuses");
    assert_eq!(pos.confirmed_at, Some(1_001));
    assert_eq!(pos.age_secs, None);
    assert_eq!(pos.contract, "serve-and-name");
}

#[test]
fn max_age_boundary_semantics_and_zero_second_window() {
    let view = frontier(vec![rel("revocations", 2)]);
    let zero_window = FreshnessContract::max_age(0);

    // Exact match (now == confirmed_at) passes with age_secs == Some(0).
    let exact = PolicyPosition::confirmed(view.clone(), 5_000);
    let ok = decide("strict", &zero_window, &exact, 5_000);
    assert!(ok.is_served());
    assert_eq!(ok.position().and_then(|p| p.age_secs), Some(0));

    // 1 second past zero_window fails with Stale.
    let stale = decide("strict", &zero_window, &exact, 5_001);
    assert_eq!(
        stale.refusal(),
        Some(&FreshnessRefusal::Stale {
            age_secs: 1,
            max_age_secs: 0,
        })
    );
    assert_eq!(
        stale.refusal().map(FreshnessRefusal::code),
        Some("policy_view_stale")
    );

    // Unconfirmed view fails closed with NeverConfirmed.
    let unconfirmed = PolicyPosition::unconfirmed(view);
    let never = decide("strict", &zero_window, &unconfirmed, 5_000);
    assert_eq!(never.refusal(), Some(&FreshnessRefusal::NeverConfirmed));
    assert_eq!(
        never.refusal().map(FreshnessRefusal::code),
        Some("policy_view_never_confirmed")
    );
}

#[test]
fn diverged_or_kind_changed_frontiers_fail_closed_and_precede_behind() {
    let required = frontier(vec![
        rel("revocations", 4),
        list("roles", 10, 3),
        rel("extra", 2),
    ]);
    let contract = FreshnessContract::at_least(required);

    // 1. Kind change: revocations is list instead of relation, while extra is missing.
    let kind_mismatch = PolicyPosition::unconfirmed(frontier(vec![
        list("revocations", 4, 0),
        list("roles", 10, 3),
    ]));
    let dec1 = decide("org", &contract, &kind_mismatch, 1_000);
    assert_eq!(
        dec1.refusal(),
        Some(&FreshnessRefusal::Diverged {
            inputs: vec![InputId::new("revocations")],
        })
    );
    assert_eq!(
        dec1.refusal().map(FreshnessRefusal::code),
        Some("policy_view_diverged")
    );

    // 2. Incomparable list marks: higher head_seq (12 > 10) but lower tombstone_revision (2 < 3).
    let forked_list = PolicyPosition::unconfirmed(frontier(vec![
        rel("revocations", 4),
        list("roles", 12, 2),
        rel("extra", 2),
    ]));
    let dec2 = decide("org", &contract, &forked_list, 1_000);
    assert_eq!(
        dec2.refusal(),
        Some(&FreshnessRefusal::Diverged {
            inputs: vec![InputId::new("roles")],
        })
    );
}

#[test]
fn stricter_of_is_monotonic_and_rejects_incomparable_contract_conflicts() {
    let ns_contract = FreshnessContract::max_age(120)
        .with_required(frontier(vec![rel("revocations", 8), list("roles", 4, 1)]));
    let profile_contract = FreshnessContract::max_age(30)
        .with_required(frontier(vec![rel("revocations", 5), rel("audit", 2)]));

    let combined = ns_contract
        .stricter_of(&profile_contract)
        .expect("compatible contracts compose cleanly");
    assert_eq!(combined.max_age_secs(), Some(30));
    let req = combined.required().expect("combined has required frontier");
    assert_eq!(
        req.get(&InputId::new("revocations")),
        Some(&InputFrontier::relation(8))
    );
    assert_eq!(
        req.get(&InputId::new("roles")),
        Some(&InputFrontier::list(4, 1))
    );
    assert_eq!(
        req.get(&InputId::new("audit")),
        Some(&InputFrontier::relation(2))
    );

    // Incomparable required marks on the same input produce ContractConflict.
    let conflict_a = FreshnessContract::at_least(frontier(vec![list("roles", 10, 1)]));
    let conflict_b = FreshnessContract::at_least(frontier(vec![list("roles", 5, 2)]));
    assert_eq!(
        conflict_a.stricter_of(&conflict_b),
        Err(ContractConflict {
            input: InputId::new("roles"),
        })
    );
}

#[test]
fn namespace_contracts_enforce_default_isolation_and_undeclare_fallback() {
    let mut registry = NamespaceContracts::with_default(FreshnessContract::max_age(60));
    registry.declare("critical", FreshnessContract::max_age(10));
    assert_eq!(registry.declared_count(), 1);
    assert!(registry.is_declared("critical"));
    assert!(!registry.is_declared("general"));

    let pos = PolicyPosition::confirmed(frontier(vec![rel("revocations", 1)]), 1_000);
    // At t=1030 (age 30s): refused in critical (max 10s), served in general (default 60s).
    assert!(matches!(
        registry.decide("critical", &pos, 1_030),
        FreshnessDecision::Refuse(FreshnessRefusal::Stale {
            age_secs: 30,
            max_age_secs: 10
        })
    ));
    assert!(registry.decide("general", &pos, 1_030).is_served());

    // Undeclaring critical restores default 60s behavior.
    assert!(registry.undeclare("critical").is_some());
    assert!(!registry.is_declared("critical"));
    assert!(registry.decide("critical", &pos, 1_030).is_served());
}
