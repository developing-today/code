//! Pass 7 Batch 5 (`113819`) integration property tests for
//! `id_store::search` (`Refs #4405`, `Refs #8750`).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use id_store::search::{Term, ValueMatch, search, search_terms};
use id_store::tag_claims::{Claim, TagScope};
use p2panda_core::Hash;
use proptest::prelude::*;

fn tag_name_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("city".to_owned()),
        Just("status".to_owned()),
        Just("a".to_owned()),
        Just("a\0b".to_owned()),
        Just("topic".to_owned()),
    ]
}

fn tag_value_strategy() -> impl Strategy<Value = Option<String>> {
    prop_oneof![
        Just(None),
        Just(Some("open".to_owned())),
        Just(Some("closed".to_owned())),
        Just(Some("a".to_owned())),
        Just(Some("a\0b".to_owned())),
        Just(Some("ab".to_owned())),
    ]
}

fn claim_strategy() -> impl Strategy<Value = Claim> {
    (
        1u8..60u8,
        1u8..6u8,
        1u8..8u8,
        tag_name_strategy(),
        tag_value_strategy(),
        any::<bool>(),
    )
        .prop_map(|(id_b, author_b, subj_b, name, value, is_local)| Claim {
            id: Hash::from_bytes([id_b; 32]),
            author: [author_b; 32],
            subject: Hash::from_bytes([subj_b; 32]),
            name,
            value,
            scope: if is_local {
                TagScope::Local
            } else {
                TagScope::Shared
            },
        })
}

fn dedup_claims_by_id(claims: Vec<Claim>) -> Vec<Claim> {
    let mut seen = BTreeSet::new();
    claims
        .into_iter()
        .filter(|c| seen.insert(*c.id.as_bytes()))
        .collect()
}

proptest! {
    #[test]
    fn search_permutation_invariance_and_canonical_ordering(
        raw_claims in prop::collection::vec(claim_strategy(), 0..32),
        query_name in tag_name_strategy(),
        query_val in tag_value_strategy(),
    ) {
        let claims = dedup_claims_by_id(raw_claims);
        let mut reversed = claims.clone();
        reversed.reverse();

        let vm = match query_val.as_deref() {
            None => ValueMatch::Bare,
            Some(s) => ValueMatch::Exact(s),
        };

        let hits_fwd = search(&claims, &query_name, vm);
        let hits_rev = search(&reversed, &query_name, vm);
        prop_assert_eq!(&hits_fwd, &hits_rev);

        let hits_any_fwd = search(&claims, &query_name, ValueMatch::Any);
        let hits_any_rev = search(&reversed, &query_name, ValueMatch::Any);
        prop_assert_eq!(&hits_any_fwd, &hits_any_rev);

        // Hits sorted strictly by subject bytes; claims within each hit sorted strictly by id bytes.
        for pair in hits_any_fwd.windows(2) {
            prop_assert!(pair[0].subject.as_bytes() < pair[1].subject.as_bytes());
        }
        for hit in &hits_any_fwd {
            for cpair in hit.claims.windows(2) {
                prop_assert!(cpair[0].id.as_bytes() < cpair[1].id.as_bytes());
            }
        }
    }

    #[test]
    fn search_value_match_exact_bare_any_semantics(
        raw_claims in prop::collection::vec(claim_strategy(), 0..32),
        query_name in tag_name_strategy(),
    ) {
        let claims = dedup_claims_by_id(raw_claims);

        let any_subjects: BTreeSet<[u8; 32]> = search(&claims, &query_name, ValueMatch::Any)
            .into_iter()
            .map(|h| *h.subject.as_bytes())
            .collect();

        let mut union_subjects: BTreeSet<[u8; 32]> = search(&claims, &query_name, ValueMatch::Bare)
            .into_iter()
            .map(|h| *h.subject.as_bytes())
            .collect();

        let distinct_values: BTreeSet<&str> = claims
            .iter()
            .filter_map(|c| c.value.as_deref())
            .collect();
        for val in distinct_values {
            for hit in search(&claims, &query_name, ValueMatch::Exact(val)) {
                union_subjects.insert(*hit.subject.as_bytes());
                for claim in &hit.claims {
                    prop_assert_eq!(&claim.name, &query_name);
                    prop_assert_eq!(claim.value.as_deref(), Some(val));
                }
            }
        }

        prop_assert_eq!(any_subjects, union_subjects);

        // No prefix or null-byte leakage: Exact("a") never matches "a\0b" or "ab".
        for hit in search(&claims, "a", ValueMatch::Exact("a")) {
            for claim in &hit.claims {
                prop_assert_eq!(claim.name.as_str(), "a");
                prop_assert_eq!(claim.value.as_deref(), Some("a"));
            }
        }
    }

    #[test]
    fn search_terms_and_semantics_and_empty_terms_matches_all(
        raw_claims in prop::collection::vec(claim_strategy(), 0..32),
        name_a in tag_name_strategy(),
        author_b in 1u8..6u8,
    ) {
        let claims = dedup_claims_by_id(raw_claims);
        let author = [author_b; 32];

        let all_hits = search_terms(&claims, &[], |_| None);
        let expected_subjects: BTreeSet<[u8; 32]> =
            claims.iter().map(|c| *c.subject.as_bytes()).collect();
        let all_hit_subjects: BTreeSet<[u8; 32]> =
            all_hits.iter().map(|h| *h.subject.as_bytes()).collect();
        prop_assert_eq!(all_hit_subjects, expected_subjects);

        let by_name: BTreeSet<[u8; 32]> = search_terms(
            &claims,
            &[Term::Name {
                name: &name_a,
                value: ValueMatch::Any,
            }],
            |_| None,
        )
        .into_iter()
        .map(|h| *h.subject.as_bytes())
        .collect();

        let by_author: BTreeSet<[u8; 32]> =
            search_terms(&claims, &[Term::Author(author)], |_| None)
                .into_iter()
                .map(|h| *h.subject.as_bytes())
                .collect();

        let combined: BTreeSet<[u8; 32]> = search_terms(
            &claims,
            &[
                Term::Name {
                    name: &name_a,
                    value: ValueMatch::Any,
                },
                Term::Author(author),
            ],
            |_| None,
        )
        .into_iter()
        .map(|h| *h.subject.as_bytes())
        .collect();

        let expected_intersection: BTreeSet<[u8; 32]> =
            by_name.intersection(&by_author).copied().collect();
        prop_assert_eq!(combined, expected_intersection);
    }

    #[test]
    fn search_terms_subject_kind_memoizes_lookup_and_rejects_unknown(
        raw_claims in prop::collection::vec(claim_strategy(), 1..24),
    ) {
        let claims = dedup_claims_by_id(raw_claims);
        let calls: RefCell<BTreeMap<[u8; 32], usize>> = RefCell::new(BTreeMap::new());

        let lookup = |subject: &Hash| -> Option<String> {
            *calls.borrow_mut().entry(*subject.as_bytes()).or_insert(0) += 1;
            let b = subject.as_bytes()[0];
            if b % 3 == 0 {
                None
            } else if b % 2 == 0 {
                Some("document.put".to_owned())
            } else {
                Some("chat.message".to_owned())
            }
        };

        let hits = search_terms(
            &claims,
            &[
                Term::SubjectKind("document.put"),
                Term::SubjectKind("document.put"),
            ],
            lookup,
        );

        // Memoization: each subject resolved at most once even with repeated SubjectKind terms.
        for (&_subj, &count) in calls.borrow().iter() {
            prop_assert!(count <= 1, "subject_kind called {} times for same subject", count);
        }

        for hit in &hits {
            let b = hit.subject.as_bytes()[0];
            prop_assert!(b % 3 != 0 && b % 2 == 0);
        }

        // Conflicting SubjectKind terms always yield empty results.
        let conflicting = search_terms(
            &claims,
            &[
                Term::SubjectKind("document.put"),
                Term::SubjectKind("chat.message"),
            ],
            lookup,
        );
        prop_assert!(conflicting.is_empty());
    }
}
