#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::revocation_freshness::{
    ContractConflict, FreshnessContract, FreshnessDecision, FreshnessRefusal, NamespaceContracts,
    PolicyPosition, decide,
};
use id_core::freshness::{Frontier, InputFrontier, InputId};

fn relation_frontier(name: &str, checkpoint: u64) -> Frontier {
    let mut frontier = Frontier::new();
    frontier.insert(InputId::new(name), InputFrontier::relation(checkpoint));
    frontier
}

#[test]
fn serve_and_name_never_refuses_and_formats_position_description() {
    let contract = FreshnessContract::serve_and_name();
    assert!(!contract.is_fail_closed());
    assert_eq!(contract.label(), "serve-and-name");

    let unconfirmed = PolicyPosition::unconfirmed(relation_frontier("revocations", 7));
    let decision = decide("ns-offline", &contract, &unconfirmed, 1_000);
    assert!(decision.is_served());
    let pos = decision.position().expect("served");
    assert_eq!(pos.namespace, "ns-offline");
    assert_eq!(pos.contract, "serve-and-name");
    assert_eq!(pos.confirmed_at, None);
    assert_eq!(pos.age_secs, None);
    assert!(pos.describe().contains("revocations=relation:7"));
    assert!(pos.describe().contains("never confirmed"));
}

#[test]
fn max_age_contract_enforces_confirmation_freshness_and_clock_skew() {
    let contract = FreshnessContract::max_age(60);
    assert!(contract.is_fail_closed());
    assert_eq!(contract.label(), "max-age");

    let never = decide(
        "ns-strict",
        &contract,
        &PolicyPosition::unconfirmed(Frontier::new()),
        500,
    );
    assert_eq!(never.refusal(), Some(&FreshnessRefusal::NeverConfirmed));
    assert!(never.refusal().expect("refusal").is_temporal());
    assert_eq!(
        never.refusal().expect("refusal").code(),
        "policy_view_never_confirmed"
    );

    let future = decide(
        "ns-strict",
        &contract,
        &PolicyPosition::confirmed(Frontier::new(), 510),
        500,
    );
    assert_eq!(
        future.refusal(),
        Some(&FreshnessRefusal::ConfirmedInFuture {
            confirmed_at: 510,
            now: 500,
        })
    );

    let stale = decide(
        "ns-strict",
        &contract,
        &PolicyPosition::confirmed(Frontier::new(), 400),
        461,
    );
    assert_eq!(
        stale.refusal(),
        Some(&FreshnessRefusal::Stale {
            age_secs: 61,
            max_age_secs: 60,
        })
    );

    let exact_boundary = decide(
        "ns-strict",
        &contract,
        &PolicyPosition::confirmed(Frontier::new(), 400),
        460,
    );
    assert!(exact_boundary.is_served());
    assert_eq!(exact_boundary.position().expect("pos").age_secs, Some(60));
}

#[test]
fn frontier_requirement_detects_missing_lagging_and_diverged_views() {
    let mut required = Frontier::new();
    required.insert(InputId::new("revocations"), InputFrontier::list(10, 2));
    required.insert(InputId::new("roles"), InputFrontier::relation(5));
    let contract = FreshnessContract::at_least(required).with_max_age(30);
    assert_eq!(contract.label(), "max-age+at-least");

    let mut lagging_view = Frontier::new();
    lagging_view.insert(InputId::new("revocations"), InputFrontier::list(9, 2));
    let decision = decide(
        "ns-high",
        &contract,
        &PolicyPosition::confirmed(lagging_view, 100),
        105,
    );
    assert!(decision.is_refused());
    let refusal = decision.refusal().expect("refusal");
    assert!(refusal.is_frontier_mismatch());
    assert_eq!(
        refusal,
        &FreshnessRefusal::Behind {
            missing: vec![InputId::new("roles")],
            lagging: vec![InputId::new("revocations")],
        }
    );

    let mut diverged_view = Frontier::new();
    diverged_view.insert(InputId::new("revocations"), InputFrontier::list(12, 1));
    diverged_view.insert(InputId::new("roles"), InputFrontier::relation(5));
    let diverged = decide(
        "ns-high",
        &contract,
        &PolicyPosition::confirmed(diverged_view, 100),
        105,
    );
    assert_eq!(
        diverged,
        FreshnessDecision::Refuse(FreshnessRefusal::Diverged {
            inputs: vec![InputId::new("revocations")],
        })
    );
}

#[test]
fn stricter_of_and_namespace_contracts_compose_monotonically() {
    let a = FreshnessContract::max_age(120).with_required(relation_frontier("revocations", 4));
    let b = FreshnessContract::max_age(30).with_required(relation_frontier("revocations", 9));
    let stricter = a.stricter_of(&b).expect("comparable");
    assert_eq!(stricter.max_age_secs(), Some(30));
    assert_eq!(
        stricter
            .required()
            .expect("required")
            .get(&InputId::new("revocations")),
        Some(&InputFrontier::relation(9))
    );

    let mut f_left = Frontier::new();
    f_left.insert(InputId::new("acl"), InputFrontier::list(5, 1));
    let mut f_right = Frontier::new();
    f_right.insert(InputId::new("acl"), InputFrontier::list(3, 4));
    assert_eq!(
        FreshnessContract::at_least(f_left).stricter_of(&FreshnessContract::at_least(f_right)),
        Err(ContractConflict {
            input: InputId::new("acl"),
        })
    );

    let mut table = NamespaceContracts::with_default(FreshnessContract::serve_and_name());
    assert_eq!(table.declared_count(), 0);
    assert!(!table.is_declared("finance"));
    assert_eq!(table.declare("finance", stricter.clone()), None);
    assert_eq!(table.declared_count(), 1);
    assert!(table.is_declared("finance"));
    assert_eq!(table.contract_for("finance"), &stricter);
    assert_eq!(table.undeclare("finance"), Some(stricter));
    assert_eq!(table.contract_for("finance"), table.default_contract());
}
