#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::boundary::EnforcementPoint;
use id_core::sanctions::{ListSource, ListVersion, SanctionsBoundary, SanctionsEntry};
use std::collections::BTreeSet;

fn sample_list(version: u64, effective_from: u64, entries: Vec<SanctionsEntry>) -> ListVersion {
    ListVersion {
        id: "op-list-b41".to_owned(),
        version,
        source: ListSource::OperatorSupplied {
            derivation: "operator test fixture".to_owned(),
        },
        effective_from,
        effective_to: None,
        entries,
        signature: "sig".to_owned(),
    }
}

fn sample_boundary() -> SanctionsBoundary {
    SanctionsBoundary::new(
        "op-list-b41".to_owned(),
        BTreeSet::from([EnforcementPoint::AccountCreation, EnforcementPoint::Login]),
        "contact compliance@example.org".to_owned(),
    )
    .unwrap()
}
use id_core::sanctions::{MatchBasis, SubjectMatch, find_matches};

#[test]
fn find_matches_distinguishes_strong_identifiers_from_weak_names() {
    let lv = sample_list(
        1,
        100,
        vec![
            SanctionsEntry::Country { code: "IR".into() },
            SanctionsEntry::Entity {
                native_id: "E-42".into(),
                names: BTreeSet::from(["Shadow LLC".into()]),
            },
            SanctionsEntry::Person {
                native_id: "P-9".into(),
                names: BTreeSet::from(["Alex Smith".into()]),
                date_of_birth: None,
            },
        ],
    );

    assert_eq!(
        find_matches(&lv, Some("US"), &BTreeSet::new(), &BTreeSet::new()),
        [] as [id_core::sanctions::SubjectMatch; 0]
    );

    let weak = find_matches(
        &lv,
        None,
        &BTreeSet::new(),
        &BTreeSet::from(["Alex Smith".into()]),
    );
    assert_eq!(
        weak,
        vec![SubjectMatch {
            entry_key: "P-9".into(),
            basis: MatchBasis::WeakNameOnly,
        }]
    );

    // Matching both native_id and name on E-42 yields a single StrongIdentifier match.
    let strong = find_matches(
        &lv,
        Some("IR"),
        &BTreeSet::from(["E-42".into()]),
        &BTreeSet::from(["Shadow LLC".into()]),
    );
    assert_eq!(
        strong,
        vec![
            SubjectMatch {
                entry_key: "IR".into(),
                basis: MatchBasis::StrongIdentifier,
            },
            SubjectMatch {
                entry_key: "E-42".into(),
                basis: MatchBasis::StrongIdentifier,
            },
        ]
    );
}
