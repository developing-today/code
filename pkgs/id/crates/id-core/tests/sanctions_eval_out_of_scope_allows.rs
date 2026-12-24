#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::boundary::EnforcementPoint;
use id_core::sanctions::{
    DecisionOutcome, ListSource, ListVersion, SanctionsBoundary, SanctionsEntry, evaluate,
};

#[test]
fn out_of_scope_point_allows_even_with_strong_match() {
    let boundary = SanctionsBoundary::new(
        String::from("op-list"),
        BTreeSet::from([EnforcementPoint::AccountCreation]),
        String::from("https://appeals.example.org"),
    )
    .unwrap();
    let list = ListVersion {
        id: String::from("op-list"),
        version: 1,
        source: ListSource::shipped(),
        effective_from: 0,
        effective_to: None,
        entries: vec![SanctionsEntry::Country {
            code: String::from("ZZ"),
        }],
        signature: String::new(),
    };
    let empty = BTreeSet::new();

    let decision = evaluate(
        &boundary,
        &list,
        EnforcementPoint::RelayTransit,
        Some("ZZ"),
        &empty,
        &empty,
        false,
        10,
    )
    .unwrap();
    assert_eq!(decision.list, list.reference());
    assert_eq!(decision.point, EnforcementPoint::RelayTransit);
    assert_eq!(decision.outcome, DecisionOutcome::Allow);
    assert!(decision.matched_entry.is_none());
    assert!(decision.appeal_path.is_none());
}
