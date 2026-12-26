#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for [`id_store::search`]:
//! order-invariance of `search` / `search_terms`, exact vs bare vs any
//! `ValueMatch` semantics, multi-term AND intersection, `SubjectKind`
//! memoization, and deterministic subject/claim byte sorting.
//!
//! Producer batch `163241` (Refs #183, #800, #4405, #20785).

use std::cell::Cell;

use id_store::search::{Term, ValueMatch, search, search_terms};
use id_store::tag_claims::{Claim, TagScope};
use p2panda_core::Hash;
use proptest::prelude::*;

fn make_claim(
    id_seed: u8,
    author_seed: u8,
    subject_seed: u8,
    name: &str,
    value: Option<&str>,
) -> Claim {
    Claim {
        id: Hash::from_bytes([id_seed; 32]),
        author: [author_seed; 32],
        subject: Hash::from_bytes([subject_seed; 32]),
        name: name.to_owned(),
        value: value.map(str::to_owned),
        scope: TagScope::Shared,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn search_is_permutation_invariant_and_sorted_by_subject_and_claim_id(
        specs in prop::collection::vec(
            (1_u8..200_u8, 1_u8..8_u8, 1_u8..12_u8, 0_u8..3_u8, prop::option::of(0_u8..3_u8)),
            1..20,
        ),
    ) {
        let names = ["city", "topic", "status"];
        let values = ["osseo", "rust", "draft"];

        // Ensure unique claim IDs so input is in-contract.
        let mut seen_ids = std::collections::BTreeSet::new();
        let mut claims = Vec::new();
        for (id_seed, author_seed, subject_seed, name_idx, val_idx) in specs {
            if seen_ids.insert(id_seed) {
                claims.push(make_claim(
                    id_seed,
                    author_seed,
                    subject_seed,
                    names[usize::from(name_idx)],
                    val_idx.map(|v| values[usize::from(v)]),
                ));
            }
        }

        let mut reversed = claims.clone();
        reversed.reverse();

        for value_match in [ValueMatch::Any, ValueMatch::Bare, ValueMatch::Exact("osseo")] {
            let hits_fwd = search(&claims, "city", value_match);
            let hits_rev = search(&reversed, "city", value_match);
            prop_assert_eq!(&hits_fwd, &hits_rev);

            // Subjects strictly ascending by byte order; claims strictly ascending by ID bytes.
            for win in hits_fwd.windows(2) {
                prop_assert!(win[0].subject.as_bytes() < win[1].subject.as_bytes());
            }
            for hit in &hits_fwd {
                prop_assert!(!hit.claims.is_empty());
                for cwin in hit.claims.windows(2) {
                    prop_assert!(cwin[0].id.as_bytes() < cwin[1].id.as_bytes());
                }
            }
        }
    }

    #[test]
    fn value_match_exact_and_bare_do_not_bleed_into_each_other(
        subject_seed in 1_u8..100_u8,
        author_seed in 1_u8..50_u8,
    ) {
        let bare = make_claim(1, author_seed, subject_seed, "city", None);
        let exact = make_claim(2, author_seed, subject_seed.wrapping_add(1), "city", Some("osseo"));
        let other = make_claim(3, author_seed, subject_seed.wrapping_add(2), "city", Some("osseo_extra"));
        let claims = vec![bare.clone(), exact.clone(), other];

        let bare_hits = search(&claims, "city", ValueMatch::Bare);
        prop_assert_eq!(bare_hits.len(), 1);
        prop_assert_eq!(bare_hits[0].subject, bare.subject);

        let exact_hits = search(&claims, "city", ValueMatch::Exact("osseo"));
        prop_assert_eq!(exact_hits.len(), 1);
        prop_assert_eq!(exact_hits[0].subject, exact.subject);

        let any_hits = search(&claims, "city", ValueMatch::Any);
        prop_assert_eq!(any_hits.len(), 3);
    }

    #[test]
    fn search_terms_empty_matches_all_and_subject_kind_is_memoized_once_per_subject(
        subject_seeds in prop::collection::btree_set(1_u8..60_u8, 1..10),
    ) {
        let mut claims = Vec::new();
        for (idx, &sub) in subject_seeds.iter().enumerate() {
            claims.push(make_claim(
                (idx as u8).wrapping_add(1),
                1,
                sub,
                "topic",
                Some("rust"),
            ));
        }

        // Empty term list matches every distinct subject with all its claims.
        let all_hits = search_terms(&claims, &[], |_| None);
        prop_assert_eq!(all_hits.len(), subject_seeds.len());

        // Repeated SubjectKind terms must call subject_kind at most once per subject.
        let calls = Cell::new(0_usize);
        let terms = [
            Term::SubjectKind("document.put"),
            Term::SubjectKind("document.put"),
        ];
        let kind_hits = search_terms(&claims, &terms, |_| {
            calls.set(calls.get() + 1);
            Some("document.put".to_owned())
        });
        prop_assert_eq!(kind_hits.len(), subject_seeds.len());
        prop_assert_eq!(calls.get(), subject_seeds.len());
    }

    #[test]
    fn multi_term_and_intersects_across_distinct_claims_on_same_subject(
        subject_seed in 1_u8..80_u8,
        author_a in 1_u8..40_u8,
        author_b in 41_u8..80_u8,
    ) {
        let c1 = make_claim(10, author_a, subject_seed, "topic", Some("rust"));
        let c2 = make_claim(20, author_b, subject_seed, "status", Some("ready"));
        let claims = vec![c1, c2];

        let hits = search_terms(
            &claims,
            &[
                Term::Name {
                    name: "topic",
                    value: ValueMatch::Exact("rust"),
                },
                Term::Author([author_b; 32]),
            ],
            |_| None,
        );
        prop_assert_eq!(hits.len(), 1);
        prop_assert_eq!(hits[0].subject, Hash::from_bytes([subject_seed; 32]));
        prop_assert_eq!(hits[0].claims.len(), 2);
    }
}
