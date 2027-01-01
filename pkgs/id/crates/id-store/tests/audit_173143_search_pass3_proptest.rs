//! Pass-3 property-based audit tests for `id_store::search`.
//!
//! Covers deterministic subject/claim ordering and permutation invariance,
//! `ValueMatch::Any` vs `Bare`/`Exact` partitioning, multi-term AND semantics,
//! empty-term-set completeness, and `Term::SubjectKind` memoization.
//!
//! Refs #800, #183.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use id_store::search::{Term, ValueMatch, search, search_terms};
use id_store::tag_claims::{Claim, TagScope};
use p2panda_core::Hash;
use proptest::prelude::*;

fn arb_val() -> impl Strategy<Value = Option<String>> {
    prop::option::of(prop_oneof![
        Just(String::new()),
        Just("alpha".to_owned()),
        Just("beta".to_owned()),
        Just("alpha\0extra".to_owned()),
    ])
}

fn arb_name() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("topic".to_owned()),
        Just("status".to_owned()),
        Just("kind".to_owned()),
    ]
}

fn arb_claim(id_byte: u8) -> impl Strategy<Value = Claim> {
    (0_u8..4_u8, 0_u8..3_u8, arb_name(), arb_val()).prop_map(move |(s, a, name, value)| Claim {
        id: Hash::from_bytes([id_byte; 32]),
        author: [a; 32],
        subject: Hash::from_bytes([s; 32]),
        name,
        value,
        scope: TagScope::Shared,
    })
}

fn arb_claims() -> impl Strategy<Value = Vec<Claim>> {
    (
        arb_claim(1),
        arb_claim(2),
        arb_claim(3),
        arb_claim(4),
        arb_claim(5),
        arb_claim(6),
    )
        .prop_map(|(c1, c2, c3, c4, c5, c6)| vec![c1, c2, c3, c4, c5, c6])
}

proptest! {
    /// `search` is invariant under input claim permutations and returns hits
    /// sorted strictly ascending by subject ID bytes and claim ID bytes.
    #[test]
    fn search_is_permutation_invariant_and_deterministically_ordered(
        claims in arb_claims(),
        name in arb_name(),
        rot in 0_usize..6_usize,
    ) {
        let mut permuted = claims.clone();
        permuted.rotate_left(rot);
        permuted.reverse();

        let h1 = search(&claims, &name, ValueMatch::Any);
        let h2 = search(&permuted, &name, ValueMatch::Any);
        prop_assert_eq!(&h1, &h2);

        for pair in h1.windows(2) {
            prop_assert!(pair[0].subject.as_bytes() < pair[1].subject.as_bytes());
        }
        for hit in &h1 {
            prop_assert!(!hit.claims.is_empty());
            for pair in hit.claims.windows(2) {
                prop_assert!(pair[0].id.as_bytes() < pair[1].id.as_bytes());
            }
        }
    }

    /// For any tag name, `ValueMatch::Any` matches the exact union of `ValueMatch::Bare`
    /// and all distinct `ValueMatch::Exact(v)` values present in `claims`.
    #[test]
    fn value_match_any_equals_union_of_bare_and_exact(
        claims in arb_claims(),
        name in arb_name(),
    ) {
        let any_subjects: BTreeSet<[u8; 32]> = search(&claims, &name, ValueMatch::Any)
            .into_iter()
            .map(|h| *h.subject.as_bytes())
            .collect();

        let mut union_subjects: BTreeSet<[u8; 32]> = search(&claims, &name, ValueMatch::Bare)
            .into_iter()
            .map(|h| *h.subject.as_bytes())
            .collect();

        let distinct_vals: BTreeSet<&str> = claims
            .iter()
            .filter(|c| c.name == name)
            .filter_map(|c| c.value.as_deref())
            .collect();
        for val in distinct_vals {
            for hit in search(&claims, &name, ValueMatch::Exact(val)) {
                union_subjects.insert(*hit.subject.as_bytes());
            }
        }
        prop_assert_eq!(any_subjects, union_subjects);
    }

    /// Multi-term `search_terms` with `Term::Name` AND `Term::Author` intersects
    /// the matching subject sets and includes only claims matching at least one term.
    #[test]
    fn multi_term_and_intersects_subjects_and_collects_matching_claims(
        claims in arb_claims(),
        name in arb_name(),
        auth_byte in 0_u8..3_u8,
    ) {
        let author = [auth_byte; 32];
        let name_hits: BTreeSet<[u8; 32]> = search(&claims, &name, ValueMatch::Any)
            .into_iter()
            .map(|h| *h.subject.as_bytes())
            .collect();
        let auth_hits: BTreeSet<[u8; 32]> =
            search_terms(&claims, &[Term::Author(author)], |_| None)
                .into_iter()
                .map(|h| *h.subject.as_bytes())
                .collect();
        let expected_subjects: BTreeSet<[u8; 32]> =
            name_hits.intersection(&auth_hits).copied().collect();

        let combined = search_terms(
            &claims,
            &[
                Term::Name {
                    name: &name,
                    value: ValueMatch::Any,
                },
                Term::Author(author),
            ],
            |_| None,
        );
        let actual_subjects: BTreeSet<[u8; 32]> =
            combined.iter().map(|h| *h.subject.as_bytes()).collect();
        prop_assert_eq!(actual_subjects, expected_subjects);

        for hit in combined {
            for c in hit.claims {
                prop_assert!(c.name == name || c.author == author);
            }
        }
    }

    /// An empty term list matches every subject present in `claims`, carrying all
    /// of that subject's live claims sorted by claim ID.
    #[test]
    fn empty_term_set_matches_all_subjects_with_all_claims(claims in arb_claims()) {
        let hits = search_terms(&claims, &[], |_| None);
        let expected_subjects: BTreeSet<[u8; 32]> =
            claims.iter().map(|c| *c.subject.as_bytes()).collect();
        let actual_subjects: BTreeSet<[u8; 32]> =
            hits.iter().map(|h| *h.subject.as_bytes()).collect();
        prop_assert_eq!(actual_subjects, expected_subjects);

        let total_claims: usize = hits.iter().map(|h| h.claims.len()).sum();
        prop_assert_eq!(total_claims, claims.len());
    }

    /// `Term::SubjectKind` memoizes `subject_kind` at most once per unique subject
    /// even across duplicate kind terms, and subjects resolving to `None` never match.
    #[test]
    fn subject_kind_memoizes_once_per_subject_and_unresolvable_never_matches(
        claims in arb_claims(),
        target_subj in 0_u8..4_u8,
    ) {
        let calls: RefCell<BTreeMap<[u8; 32], usize>> = RefCell::new(BTreeMap::new());
        let hits = search_terms(
            &claims,
            &[
                Term::SubjectKind("document.put"),
                Term::SubjectKind("document.put"),
            ],
            |subject| {
                *calls.borrow_mut().entry(*subject.as_bytes()).or_insert(0) += 1;
                if subject.as_bytes()[0] == target_subj {
                    Some("document.put".to_owned())
                } else {
                    None
                }
            },
        );

        for count in calls.borrow().values() {
            prop_assert_eq!(*count, 1);
        }
        let target_present = claims.iter().any(|c| c.subject.as_bytes()[0] == target_subj);
        if target_present {
            prop_assert_eq!(hits.len(), 1);
            prop_assert_eq!(hits[0].subject, Hash::from_bytes([target_subj; 32]));
        } else {
            prop_assert!(hits.is_empty());
        }
    }
}
