#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::boundary::EnforcementPoint;
use id_core::sanctions::{
    DecisionOutcome, ListSource, ListVersion, SanctionsBoundary, SanctionsEntry, evaluate,
};

#[test]
fn weak_match_and_grandfathered_strong_match_both_flag_for_review() {
    let boundary = SanctionsBoundary::new(
        String::from("op-list"),
        BTreeSet::from([EnforcementPoint::Login]),
        String::from("https://appeals.example.org"),
    )
    .unwrap();
    let list = ListVersion {
        id: String::from("op-list"),
        version: 1,
        source: ListSource::shipped(),
        effective_from: 0,
        effective_to: None,
        entries: vec![
            SanctionsEntry::Country {
                code: String::from("ZZ"),
            },
            SanctionsEntry::Person {
                native_id: String::from("PER-1"),
                names: BTreeSet::from([String::from("Casey Doe")]),
                date_of_birth: None,
            },
        ],
        signature: String::new(),
    };
    let empty = BTreeSet::new();
    let names = BTreeSet::from([String::from("Casey Doe")]);

    let weak = evaluate(
        &boundary,
        &list,
        EnforcementPoint::Login,
        Some("US"),
        &empty,
        &names,
        false,
        10,
    )
    .unwrap();
    assert_eq!(weak.outcome, DecisionOutcome::FlagForReview);
    assert_eq!(weak.matched_entry.as_deref(), Some("PER-1"));
    assert_eq!(
        weak.appeal_path.as_deref(),
        Some("https://appeals.example.org")
    );

    let grandfathered = evaluate(
        &boundary,
        &list,
        EnforcementPoint::Login,
        Some("ZZ"),
        &empty,
        &empty,
        true,
        10,
    )
    .unwrap();
    assert_eq!(grandfathered.outcome, DecisionOutcome::FlagForReview);
    assert_eq!(grandfathered.matched_entry.as_deref(), Some("ZZ"));
    assert_eq!(
        grandfathered.appeal_path.as_deref(),
        Some("https://appeals.example.org")
    );
}
