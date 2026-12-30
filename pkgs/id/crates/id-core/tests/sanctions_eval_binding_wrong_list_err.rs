#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::boundary::EnforcementPoint;
use id_core::sanctions::{
    ListSource, ListVersion, SanctionsBoundary, SanctionsEvaluationError, evaluate,
};

#[test]
fn evaluate_refuses_wrong_list_id() {
    let boundary = SanctionsBoundary::new(
        String::from("expected-list"),
        BTreeSet::from([EnforcementPoint::AccountCreation]),
        String::from("https://appeals.example.org"),
    )
    .unwrap();
    let other_list = ListVersion {
        id: String::from("other-list"),
        version: 1,
        source: ListSource::shipped(),
        effective_from: 0,
        effective_to: None,
        entries: vec![],
        signature: String::new(),
    };
    let empty = BTreeSet::new();

    let err = evaluate(
        &boundary,
        &other_list,
        EnforcementPoint::AccountCreation,
        None,
        &empty,
        &empty,
        false,
        100,
    )
    .unwrap_err();
    assert_eq!(
        err,
        SanctionsEvaluationError::WrongList {
            expected: String::from("expected-list"),
            actual: String::from("other-list"),
        }
    );
}
