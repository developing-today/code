#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::boundary::EnforcementPoint;
use id_core::sanctions::{
    ListSource, ListVersion, SanctionsBoundary, SanctionsEvaluationError, evaluate,
};

#[test]
fn evaluate_refuses_list_outside_effective_window() {
    let boundary = SanctionsBoundary::new(
        String::from("op-list"),
        BTreeSet::from([EnforcementPoint::Login]),
        String::from("https://appeals.example.org"),
    )
    .unwrap();
    let list = ListVersion {
        id: String::from("op-list"),
        version: 2,
        source: ListSource::shipped(),
        effective_from: 500,
        effective_to: Some(1_000),
        entries: vec![],
        signature: String::new(),
    };
    let empty = BTreeSet::new();

    let too_early = evaluate(
        &boundary,
        &list,
        EnforcementPoint::Login,
        None,
        &empty,
        &empty,
        false,
        499,
    )
    .unwrap_err();
    assert_eq!(
        too_early,
        SanctionsEvaluationError::ListNotActive {
            id: String::from("op-list"),
            version: 2,
            now: 499,
        }
    );

    let expired = evaluate(
        &boundary,
        &list,
        EnforcementPoint::Login,
        None,
        &empty,
        &empty,
        false,
        1_000,
    )
    .unwrap_err();
    assert_eq!(
        expired,
        SanctionsEvaluationError::ListNotActive {
            id: String::from("op-list"),
            version: 2,
            now: 1_000,
        }
    );
}
