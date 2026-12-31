//! Defensive offline-replay verification guards for `id_caps::revocation_freshness`.
//!
//! Covers fail-closed temporal refusals (`NeverConfirmed`, `Stale`,
//! `ConfirmedInFuture`), frontier precedence (`Behind` and `Diverged` checked
//! before confirmation age), and `stricter_of` contract composition conflict
//! detection on incomparable frontiers.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_caps::revocation_freshness::{
    FreshnessContract, FreshnessDecision, FreshnessRefusal, PolicyPosition, decide,
};
use id_core::freshness::{Frontier, InputFrontier, InputId};

fn rel(name: &str, checkpoint: u64) -> (InputId, InputFrontier) {
    (InputId::new(name), InputFrontier::relation(checkpoint))
}

fn list(name: &str, head: u64, tomb: u64) -> (InputId, InputFrontier) {
    (InputId::new(name), InputFrontier::list(head, tomb))
}

#[test]
fn fail_closed_max_age_refuses_unconfirmed_stale_and_future_clock_skew() {
    let contract = FreshnessContract::max_age(60);
    let f = Frontier::from_inputs(vec![rel("revocations", 10)]);

    // Never confirmed
    let unconfirmed = PolicyPosition::unconfirmed(f.clone());
    assert_eq!(
        decide("vault", &contract, &unconfirmed, 1_000),
        FreshnessDecision::Refuse(FreshnessRefusal::NeverConfirmed)
    );

    // Exact boundary (age == 60) succeeds; 61 fails Stale
    let at_boundary = PolicyPosition::confirmed(f.clone(), 940);
    assert!(matches!(
        decide("vault", &contract, &at_boundary, 1_000),
        FreshnessDecision::Serve(_)
    ));

    let stale = PolicyPosition::confirmed(f.clone(), 939);
    assert_eq!(
        decide("vault", &contract, &stale, 1_000),
        FreshnessDecision::Refuse(FreshnessRefusal::Stale {
            age_secs: 61,
            max_age_secs: 60,
        })
    );

    // Future confirmation timestamp (clock skew) fails closed
    let future = PolicyPosition::confirmed(f, 1_005);
    assert_eq!(
        decide("vault", &contract, &future, 1_000),
        FreshnessDecision::Refuse(FreshnessRefusal::ConfirmedInFuture {
            confirmed_at: 1_005,
            now: 1_000,
        })
    );
}

#[test]
fn behind_and_diverged_frontiers_refuse_even_when_freshly_confirmed() {
    let required = Frontier::from_inputs(vec![rel("revocations", 10)]);
    let contract = FreshnessContract::at_least(required).with_max_age(300);

    // Lagging frontier must be refused with Behind even when confirmed_at == now.
    let lagging_pos =
        PolicyPosition::confirmed(Frontier::from_inputs(vec![rel("revocations", 9)]), 2_000);
    let lagging_decision = decide("vault", &contract, &lagging_pos, 2_000);
    assert_eq!(
        lagging_decision,
        FreshnessDecision::Refuse(FreshnessRefusal::Behind {
            missing: vec![],
            lagging: vec![InputId::new("revocations")],
        })
    );

    // Changed input kind (list vs relation) is incomparable and must refuse Diverged.
    let diverged_pos = PolicyPosition::confirmed(
        Frontier::from_inputs(vec![list("revocations", 10, 1)]),
        2_000,
    );
    let diverged_decision = decide("vault", &contract, &diverged_pos, 2_000);
    assert_eq!(
        diverged_decision,
        FreshnessDecision::Refuse(FreshnessRefusal::Diverged {
            inputs: vec![InputId::new("revocations")],
        })
    );
}

#[test]
fn stricter_of_takes_tighter_age_and_higher_frontier_and_rejects_diverged_contracts() {
    let a = FreshnessContract::max_age(120)
        .with_required(Frontier::from_inputs(vec![rel("revocations", 5)]));
    let b = FreshnessContract::max_age(30)
        .with_required(Frontier::from_inputs(vec![rel("revocations", 9)]));

    let combined = a.stricter_of(&b).expect("comparable contracts compose");
    assert_eq!(combined.max_age_secs(), Some(30));
    assert_eq!(
        combined.required(),
        Some(&Frontier::from_inputs(vec![rel("revocations", 9)]))
    );

    let incompatible =
        FreshnessContract::at_least(Frontier::from_inputs(vec![list("revocations", 9, 2)]));
    assert!(a.stricter_of(&incompatible).is_err());
}
