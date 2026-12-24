#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::boundary::EnforcementPoint;
use id_core::sanctions::{
    DecisionOutcome, ListSource, ListVersion, SanctionsBoundary, SanctionsEntry, evaluate,
};

#[test]
fn strong_match_without_existing_access_denies_and_outranks_weak_match() {
    let boundary = SanctionsBoundary::new(
        String::from("op-list"),
        BTreeSet::from([EnforcementPoint::AccountCreation]),
        String::from("https://appeals.example.org/review"),
    )
    .unwrap();
    let list = ListVersion {
        id: String::from("op-list"),
        version: 4,
        source: ListSource::shipped(),
        effective_from: 0,
        effective_to: None,
        entries: vec![
            SanctionsEntry::Person {
                native_id: String::from("PER-9"),
                names: BTreeSet::from([String::from("Sam Example")]),
                date_of_birth: None,
            },
            SanctionsEntry::Country {
                code: String::from("ZZ"),
            },
        ],
        signature: String::new(),
    };
    let ids = BTreeSet::new();
    let names = BTreeSet::from([String::from("Sam Example")]);

    let decision = evaluate(
        &boundary,
        &list,
        EnforcementPoint::AccountCreation,
        Some("ZZ"),
        &ids,
        &names,
        false,
        50,
    )
    .unwrap();
    assert_eq!(decision.outcome, DecisionOutcome::Deny);
    assert_eq!(decision.matched_entry.as_deref(), Some("ZZ"));
    assert_eq!(
        decision.appeal_path.as_deref(),
        Some("https://appeals.example.org/review")
    );
    assert_eq!(decision.list, list.reference());
}
