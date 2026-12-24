#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::sanctions::{
    ListSource, ListVersion, MatchBasis, SanctionsEntry, SubjectMatch, find_matches,
};

#[test]
fn find_matches_distinguishes_strong_identifiers_from_weak_names() {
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
            SanctionsEntry::Entity {
                native_id: String::from("ENT-1"),
                names: BTreeSet::from([String::from("Delta Corp")]),
            },
            SanctionsEntry::Person {
                native_id: String::from("PER-2"),
                names: BTreeSet::from([String::from("Jordan Roe")]),
                date_of_birth: None,
            },
        ],
        signature: String::new(),
    };

    let empty = BTreeSet::new();
    let country_hits = find_matches(&list, Some("ZZ"), &empty, &empty);
    assert_eq!(
        country_hits,
        vec![SubjectMatch {
            entry_key: String::from("ZZ"),
            basis: MatchBasis::StrongIdentifier,
        }]
    );

    let weak_names = BTreeSet::from([String::from("Jordan Roe")]);
    let weak_hits = find_matches(&list, Some("US"), &empty, &weak_names);
    assert_eq!(
        weak_hits,
        vec![SubjectMatch {
            entry_key: String::from("PER-2"),
            basis: MatchBasis::WeakNameOnly,
        }]
    );

    let strong_ids = BTreeSet::from([String::from("ENT-1")]);
    let both_names = BTreeSet::from([String::from("Delta Corp")]);
    let strong_hits = find_matches(&list, None, &strong_ids, &both_names);
    assert_eq!(
        strong_hits,
        vec![SubjectMatch {
            entry_key: String::from("ENT-1"),
            basis: MatchBasis::StrongIdentifier,
        }]
    );
}
