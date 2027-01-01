//! Pass-4 property-based audit tests for `id_store::search`.
//!
//! Refs #183, #800.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};

use id_store::search::{Term, ValueMatch, search, search_terms};
use id_store::tag_claims::{Claim, TagScope};
use p2panda_core::Hash;
use proptest::prelude::*;

fn claim_strategy() -> impl Strategy<Value = Claim> {
    (
        0u8..40u8,
        0u8..4u8,
        0u8..6u8,
        prop_oneof![
            Just("city".to_owned()),
            Just("role".to_owned()),
            Just("status".to_owned())
        ],
        prop::option::of(prop_oneof![
            Just("osseo".to_owned()),
            Just("admin".to_owned()),
            Just("open".to_owned()),
        ]),
        prop_oneof![Just(TagScope::Shared), Just(TagScope::Local)],
    )
        .prop_map(
            |(id_byte, author_byte, subj_byte, name, value, scope)| Claim {
                id: Hash::digest(&[id_byte, author_byte, subj_byte]),
                author: [author_byte; 32],
                subject: Hash::digest(&[0xA5, subj_byte]),
                name,
                value,
                scope,
            },
        )
}

proptest! {
    #[test]
    fn search_is_permutation_invariant_and_matches_exact_bare_and_any(
        raw_claims in proptest::collection::vec(claim_strategy(), 0..=24),
        name in prop_oneof![Just("city"), Just("role"), Just("status"), Just("missing")],
        exact_val in prop_oneof![Just("osseo"), Just("admin"), Just("open"), Just("none")],
    ) {
        // Deduplicate by claim id so by_id lookup has a single canonical claim per id.
        let mut unique: BTreeMap<[u8; 32], Claim> = BTreeMap::new();
        for c in raw_claims {
            unique.entry(*c.id.as_bytes()).or_insert(c);
        }
        let claims: Vec<Claim> = unique.into_values().collect();
        let mut reversed = claims.clone();
        reversed.reverse();

        for vm in [ValueMatch::Any, ValueMatch::Bare, ValueMatch::Exact(exact_val)] {
            let fwd = search(&claims, name, vm);
            let rev = search(&reversed, name, vm);
            prop_assert_eq!(&fwd, &rev);

            // Hits sorted strictly by subject bytes, claims sorted strictly by claim id bytes.
            for pair in fwd.windows(2) {
                prop_assert!(pair[0].subject.as_bytes() < pair[1].subject.as_bytes());
            }
            for hit in &fwd {
                for cpair in hit.claims.windows(2) {
                    prop_assert!(cpair[0].id.as_bytes() < cpair[1].id.as_bytes());
                }
                for c in &hit.claims {
                    prop_assert_eq!(c.subject, hit.subject);
                    prop_assert_eq!(c.name.as_str(), name);
                    match vm {
                        ValueMatch::Any => {}
                        ValueMatch::Bare => prop_assert!(c.value.is_none()),
                        ValueMatch::Exact(v) => prop_assert_eq!(c.value.as_deref(), Some(v)),
                    }
                }
            }
        }
    }

    #[test]
    fn search_terms_empty_returns_all_subjects_and_memoizes_subject_kind(
        raw_claims in proptest::collection::vec(claim_strategy(), 1..=20),
    ) {
        let mut unique: BTreeMap<[u8; 32], Claim> = BTreeMap::new();
        for c in raw_claims {
            unique.entry(*c.id.as_bytes()).or_insert(c);
        }
        let claims: Vec<Claim> = unique.into_values().collect();
        let distinct_subjects: BTreeSet<[u8; 32]> =
            claims.iter().map(|c| *c.subject.as_bytes()).collect();

        // Empty term list matches every subject with all its claims.
        let all_hits = search_terms(&claims, &[], |_| None);
        prop_assert_eq!(all_hits.len(), distinct_subjects.len());

        // Repeated SubjectKind terms must call subject_kind at most once per distinct subject.
        let calls = AtomicUsize::new(0);
        let kind_hits = search_terms(
            &claims,
            &[Term::SubjectKind("document.put"), Term::SubjectKind("document.put")],
            |_| {
                calls.fetch_add(1, Ordering::Relaxed);
                Some("document.put".to_owned())
            },
        );
        prop_assert_eq!(calls.load(Ordering::Relaxed), distinct_subjects.len());
        prop_assert_eq!(kind_hits.len(), distinct_subjects.len());

        // Contradictory SubjectKind terms yield empty result without extra lookups.
        let empty = search_terms(
            &claims,
            &[Term::SubjectKind("document.put"), Term::SubjectKind("note.put")],
            |_| Some("document.put".to_owned()),
        );
        prop_assert!(empty.is_empty());
    }

    #[test]
    fn search_terms_and_combines_name_and_author_over_same_subject(
        raw_claims in proptest::collection::vec(claim_strategy(), 0..=24),
        author_byte in 0u8..4u8,
    ) {
        let mut unique: BTreeMap<[u8; 32], Claim> = BTreeMap::new();
        for c in raw_claims {
            unique.entry(*c.id.as_bytes()).or_insert(c);
        }
        let claims: Vec<Claim> = unique.into_values().collect();
        let author = [author_byte; 32];

        let hits = search_terms(
            &claims,
            &[
                Term::Name {
                    name: "city",
                    value: ValueMatch::Any,
                },
                Term::Author(author),
            ],
            |_| None,
        );

        let expected_subjects: BTreeSet<Hash> = claims
            .iter()
            .map(|c| c.subject)
            .filter(|subj| {
                claims.iter().any(|c| c.subject == *subj && c.name == "city")
                    && claims.iter().any(|c| c.subject == *subj && c.author == author)
            })
            .collect();
        let actual_subjects: BTreeSet<Hash> = hits.iter().map(|h| h.subject).collect();
        prop_assert_eq!(actual_subjects, expected_subjects);
    }
}
