#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_store::search` (run 043601).
//!
//! Covers:
//! - `ValueMatch::Any` vs `Bare` + `Exact` partition and canonical sort order
//! - NUL-byte tuple field boundary isolation
//! - Empty and `Term::SubjectKind`-only `search_terms` live-claim semantics
//! - Multi-term AND conjunction and permutation invariance
//! - Conflicting `Term::SubjectKind` queries and single-term equivalence

use std::collections::{BTreeMap, BTreeSet};

use id_core::waiting::AuthorKey;
use id_store::search::{Hit, Term, ValueMatch, search, search_terms};
use id_store::tag_claims::{Claim, TagScope};
use p2panda_core::Hash;
use proptest::prelude::*;

#[derive(Debug, Clone)]
struct RawClaim {
    id_seed: u8,
    author_seed: u8,
    subject_seed: u8,
    name: String,
    value: Option<String>,
    local: bool,
}

fn raw_claim_strategy() -> impl Strategy<Value = RawClaim> {
    (
        any::<u8>(),
        0u8..4,
        0u8..6,
        prop_oneof![
            Just("city".to_owned()),
            Just("status".to_owned()),
            Just("topic".to_owned()),
            Just("a".to_owned()),
            Just("a\0b".to_owned()),
        ],
        prop_oneof![
            Just(None),
            Just(Some("osseo".to_owned())),
            Just(Some("open".to_owned())),
            Just(Some("a".to_owned())),
            Just(Some("a\0b".to_owned())),
        ],
        any::<bool>(),
    )
        .prop_map(
            |(id_seed, author_seed, subject_seed, name, value, local)| RawClaim {
                id_seed,
                author_seed,
                subject_seed,
                name,
                value,
                local,
            },
        )
}

fn build_unique_claims(specs: &[RawClaim]) -> Vec<Claim> {
    specs
        .iter()
        .enumerate()
        .map(|(idx, spec)| {
            let mut id_bytes = [0u8; 32];
            id_bytes[0] = spec.id_seed;
            id_bytes[1..9].copy_from_slice(&(idx as u64).to_le_bytes());
            let mut subject_bytes = [0u8; 32];
            subject_bytes[0] = spec.subject_seed;
            let author: AuthorKey = [spec.author_seed; 32];
            Claim {
                id: Hash::from_bytes(id_bytes),
                author,
                subject: Hash::from_bytes(subject_bytes),
                name: spec.name.clone(),
                value: spec.value.clone(),
                scope: if spec.local {
                    TagScope::Local
                } else {
                    TagScope::Shared
                },
            }
        })
        .collect()
}

fn assert_canonical_hit_order(hits: &[Hit]) {
    for pair in hits.windows(2) {
        assert!(pair[0].subject.as_bytes() < pair[1].subject.as_bytes());
    }
    for hit in hits {
        for pair in hit.claims.windows(2) {
            assert!(pair[0].id.as_bytes() < pair[1].id.as_bytes());
        }
    }
}

proptest! {
    #[test]
    fn search_value_match_partition_and_canonical_ordering(
        specs in prop::collection::vec(raw_claim_strategy(), 0..32),
        query_name in prop_oneof![Just("city"), Just("status"), Just("topic"), Just("missing")],
    ) {
        let claims = build_unique_claims(&specs);
        let any_hits = search(&claims, query_name, ValueMatch::Any);
        let bare_hits = search(&claims, query_name, ValueMatch::Bare);

        assert_canonical_hit_order(&any_hits);
        assert_canonical_hit_order(&bare_hits);

        let mut union_claim_ids: BTreeMap<[u8; 32], BTreeSet<[u8; 32]>> = BTreeMap::new();
        for hit in &bare_hits {
            for claim in &hit.claims {
                prop_assert!(claim.value.is_none());
                union_claim_ids
                    .entry(*hit.subject.as_bytes())
                    .or_default()
                    .insert(*claim.id.as_bytes());
            }
        }

        let distinct_values: BTreeSet<&str> = claims
            .iter()
            .filter(|c| c.name == query_name)
            .filter_map(|c| c.value.as_deref())
            .collect();
        for val in distinct_values {
            let exact_hits = search(&claims, query_name, ValueMatch::Exact(val));
            assert_canonical_hit_order(&exact_hits);
            for hit in &exact_hits {
                for claim in &hit.claims {
                    prop_assert_eq!(claim.value.as_deref(), Some(val));
                    union_claim_ids
                        .entry(*hit.subject.as_bytes())
                        .or_default()
                        .insert(*claim.id.as_bytes());
                }
            }
        }

        let any_map: BTreeMap<[u8; 32], BTreeSet<[u8; 32]>> = any_hits
            .iter()
            .map(|h| {
                (
                    *h.subject.as_bytes(),
                    h.claims.iter().map(|c| *c.id.as_bytes()).collect(),
                )
            })
            .collect();
        prop_assert_eq!(any_map, union_claim_ids);
    }

    #[test]
    fn search_nul_byte_field_boundaries_never_cross_match(
        specs in prop::collection::vec(raw_claim_strategy(), 1..24),
    ) {
        let claims = build_unique_claims(&specs);
        for hit in search(&claims, "a", ValueMatch::Exact("a")) {
            for claim in hit.claims {
                prop_assert_eq!(claim.name.as_str(), "a");
                prop_assert_eq!(claim.value.as_deref(), Some("a"));
            }
        }
        for hit in search(&claims, "a\0b", ValueMatch::Exact("a\0b")) {
            for claim in hit.claims {
                prop_assert_eq!(claim.name.as_str(), "a\0b");
                prop_assert_eq!(claim.value.as_deref(), Some("a\0b"));
            }
        }
    }

    #[test]
    fn search_single_name_term_matches_search_exactly(
        specs in prop::collection::vec(raw_claim_strategy(), 0..28),
        query_name in prop_oneof![Just("city"), Just("status"), Just("a")],
        mode in 0u8..3,
    ) {
        let claims = build_unique_claims(&specs);
        let vm = match mode {
            0 => ValueMatch::Any,
            1 => ValueMatch::Bare,
            _ => ValueMatch::Exact("osseo"),
        };
        let direct = search(&claims, query_name, vm);
        let via_terms = search_terms(
            &claims,
            &[Term::Name {
                name: query_name,
                value: vm,
            }],
            |_| None,
        );
        prop_assert_eq!(direct, via_terms);
    }

    #[test]
    fn search_terms_empty_and_kind_only_carry_all_subject_claims(
        specs in prop::collection::vec(raw_claim_strategy(), 0..28),
    ) {
        let claims = build_unique_claims(&specs);
        let empty_hits = search_terms(&claims, &[], |_| Some("document.put".to_owned()));
        assert_canonical_hit_order(&empty_hits);

        let mut expected_by_subject: BTreeMap<[u8; 32], usize> = BTreeMap::new();
        for claim in &claims {
            *expected_by_subject
                .entry(*claim.subject.as_bytes())
                .or_insert(0) += 1;
        }
        prop_assert_eq!(empty_hits.len(), expected_by_subject.len());
        for hit in &empty_hits {
            prop_assert_eq!(
                hit.claims.len(),
                expected_by_subject[hit.subject.as_bytes()]
            );
        }

        let kind_hits = search_terms(
            &claims,
            &[Term::SubjectKind("document.put")],
            |subject| {
                if subject.as_bytes()[0] % 2 == 0 {
                    Some("document.put".to_owned())
                } else {
                    Some("note.edit".to_owned())
                }
            },
        );
        assert_canonical_hit_order(&kind_hits);
        for hit in &kind_hits {
            prop_assert_eq!(hit.subject.as_bytes()[0] % 2, 0);
            prop_assert_eq!(
                hit.claims.len(),
                expected_by_subject[hit.subject.as_bytes()]
            );
        }
    }

    #[test]
    fn search_terms_conjunction_is_permutation_invariant_and_conflicting_kinds_empty(
        specs in prop::collection::vec(raw_claim_strategy(), 0..28),
        author_seed in 0u8..4,
    ) {
        let claims = build_unique_claims(&specs);
        let mut reversed = claims.clone();
        reversed.reverse();

        let author: AuthorKey = [author_seed; 32];
        let terms_a = [
            Term::Name {
                name: "city",
                value: ValueMatch::Any,
            },
            Term::Author(author),
            Term::SubjectKind("document.put"),
        ];
        let terms_b = [
            Term::SubjectKind("document.put"),
            Term::Author(author),
            Term::Name {
                name: "city",
                value: ValueMatch::Any,
            },
        ];

        let kind_fn = |subject: &Hash| {
            if subject.as_bytes()[0] % 2 == 0 {
                Some("document.put".to_owned())
            } else {
                None
            }
        };

        let hits_a = search_terms(&claims, &terms_a, kind_fn);
        let hits_b = search_terms(&reversed, &terms_b, kind_fn);
        prop_assert_eq!(&hits_a, &hits_b);
        assert_canonical_hit_order(&hits_a);

        for hit in &hits_a {
            prop_assert!(hit.claims.iter().any(|c| c.name == "city"));
            prop_assert!(hit.claims.iter().any(|c| c.author == author));
            for c in &hit.claims {
                prop_assert!(c.name == "city" || c.author == author);
            }
        }

        let impossible = search_terms(
            &claims,
            &[
                Term::SubjectKind("document.put"),
                Term::SubjectKind("note.edit"),
            ],
            kind_fn,
        );
        prop_assert!(impossible.is_empty());
    }
}
