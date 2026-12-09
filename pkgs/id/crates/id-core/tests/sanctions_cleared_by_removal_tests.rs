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
use id_core::sanctions::{DecisionOutcome, cleared_by_removal};

#[test]
fn cleared_by_removal_emits_cleared_only_when_previous_match_vanishes() {
    let boundary = sample_boundary();
    let v2 = sample_list(2, 200, vec![SanctionsEntry::Country { code: "KP".into() }]);

    // Previously matched CU, now removed -> Cleared.
    let cleared = cleared_by_removal(
        &boundary,
        &v2,
        EnforcementPoint::Login,
        true,
        Some("CU"),
        &BTreeSet::new(),
        &BTreeSet::new(),
        250,
    )
    .unwrap()
    .expect("should clear");
    assert_eq!(cleared.outcome, DecisionOutcome::Cleared);
    assert_eq!(cleared.list.version, 2);
    assert!(cleared.matched_entry.is_none());
    assert!(cleared.appeal_path.is_none());

    // Did not match previously -> None.
    assert!(
        cleared_by_removal(
            &boundary,
            &v2,
            EnforcementPoint::Login,
            false,
            Some("CU"),
            &BTreeSet::new(),
            &BTreeSet::new(),
            250
        )
        .unwrap()
        .is_none()
    );

    // Still matches under v2 -> None.
    assert!(
        cleared_by_removal(
            &boundary,
            &v2,
            EnforcementPoint::Login,
            true,
            Some("KP"),
            &BTreeSet::new(),
            &BTreeSet::new(),
            250
        )
        .unwrap()
        .is_none()
    );
}
