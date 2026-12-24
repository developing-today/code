#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::boundary::EnforcementPoint;
use id_core::sanctions::{
    DecisionOutcome, ListSource, ListVersion, SanctionsBoundary, SanctionsEntry,
    SanctionsEvaluationError, cleared_by_removal,
};

#[test]
fn cleared_by_removal_emits_cleared_only_when_removed_in_scope() {
    let boundary = SanctionsBoundary::new(
        String::from("op-list"),
        BTreeSet::from([EnforcementPoint::Login]),
        String::from("https://appeals.example.org"),
    )
    .unwrap();
    let current = ListVersion {
        id: String::from("op-list"),
        version: 2,
        source: ListSource::shipped(),
        effective_from: 100,
        effective_to: None,
        entries: vec![SanctionsEntry::Country {
            code: String::from("YY"),
        }],
        signature: String::new(),
    };
    let empty = BTreeSet::new();

    let cleared = cleared_by_removal(
        &boundary,
        &current,
        EnforcementPoint::Login,
        true,
        Some("ZZ"),
        &empty,
        &empty,
        200,
    )
    .unwrap()
    .unwrap();
    assert_eq!(cleared.outcome, DecisionOutcome::Cleared);
    assert_eq!(cleared.list, current.reference());
    assert!(cleared.matched_entry.is_none());
    assert!(cleared.appeal_path.is_none());

    assert!(
        cleared_by_removal(
            &boundary,
            &current,
            EnforcementPoint::Login,
            false,
            Some("ZZ"),
            &empty,
            &empty,
            200,
        )
        .unwrap()
        .is_none()
    );
    assert!(
        cleared_by_removal(
            &boundary,
            &current,
            EnforcementPoint::Login,
            true,
            Some("YY"),
            &empty,
            &empty,
            200,
        )
        .unwrap()
        .is_none()
    );
    assert!(
        cleared_by_removal(
            &boundary,
            &current,
            EnforcementPoint::RelayTransit,
            true,
            Some("ZZ"),
            &empty,
            &empty,
            200,
        )
        .unwrap()
        .is_none()
    );

    let err = cleared_by_removal(
        &boundary,
        &current,
        EnforcementPoint::Login,
        true,
        Some("ZZ"),
        &empty,
        &empty,
        50,
    )
    .unwrap_err();
    assert!(matches!(
        err,
        SanctionsEvaluationError::ListNotActive { .. }
    ));
}
