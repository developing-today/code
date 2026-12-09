#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use std::collections::BTreeSet;
use id_core::boundary::EnforcementPoint;
use id_core::sanctions::{ListSource, ListVersion, SanctionsBoundary, SanctionsEntry};

fn sample_list(version: u64, effective_from: u64, entries: Vec<SanctionsEntry>) -> ListVersion {
    ListVersion {
        id: "op-list-b41".to_string(),
        version,
        source: ListSource::OperatorSupplied {
            derivation: "operator test fixture".to_string(),
        },
        effective_from,
        effective_to: None,
        entries,
        signature: "sig".to_string(),
    }
}

fn sample_boundary() -> SanctionsBoundary {
    SanctionsBoundary::new(
        "op-list-b41".to_string(),
        BTreeSet::from([EnforcementPoint::AccountCreation, EnforcementPoint::Login]),
        "contact compliance@example.org".to_string(),
    )
    .unwrap()
}
use id_core::sanctions::{DecisionOutcome, SanctionsEvaluationError, evaluate};

#[test]
fn evaluate_enforces_list_binding_active_window_and_scope() {
    let boundary = sample_boundary();
    let mut wrong = sample_list(1, 100, vec![SanctionsEntry::Country { code: "CU".into() }]);
    wrong.id = "other-list".into();
    assert_eq!(
        evaluate(
            &boundary,
            &wrong,
            EnforcementPoint::Login,
            Some("CU"),
            &BTreeSet::new(),
            &BTreeSet::new(),
            false,
            150
        ),
        Err(SanctionsEvaluationError::WrongList {
            expected: "op-list-b41".into(),
            actual: "other-list".into(),
        })
    );

    let list = sample_list(1, 100, vec![SanctionsEntry::Country { code: "CU".into() }]);
    assert_eq!(
        evaluate(
            &boundary,
            &list,
            EnforcementPoint::Login,
            Some("CU"),
            &BTreeSet::new(),
            &BTreeSet::new(),
            false,
            99
        ),
        Err(SanctionsEvaluationError::ListNotActive {
            id: "op-list-b41".into(),
            version: 1,
            now: 99,
        })
    );

    // EnforcementPoint::CapabilityGrant is outside boundary.scope -> Allow.
    let out = evaluate(
        &boundary,
        &list,
        EnforcementPoint::CapabilityGrant,
        Some("CU"),
        &BTreeSet::new(),
        &BTreeSet::new(),
        false,
        150,
    )
    .unwrap();
    assert_eq!(out.outcome, DecisionOutcome::Allow);
    assert!(out.matched_entry.is_none());
    assert!(out.appeal_path.is_none());
}
