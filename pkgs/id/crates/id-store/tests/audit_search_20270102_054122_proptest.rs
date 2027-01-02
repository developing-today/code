//! Complementary property-based audit tests for `id_store::search`.
//!
//! Validates algebraic and boundary invariants of `search` and `search_terms`:
//! - arrival-order independence under arbitrary claim permutations
//! - term-list commutativity and idempotence (reordering and duplicating terms)
//! - multi-term AND subject intersection and cross-claim union semantics
//! - empty-term completeness, canonical ordering, and zero `subject_kind` calls
//! - whole-field NUL-byte and prefix isolation across `ValueMatch::{Any, Bare, Exact}`
//! - `Term::SubjectKind` monotonic narrowing, per-subject memoization, and contradiction emptiness
//!
//! Refs #183, #800, #4405, #8750

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use id_core::waiting::AuthorKey;
use id_store::search::{Hit, Term, ValueMatch, search, search_terms};
use id_store::tag_claims::{Claim, TagScope};
use p2panda_core::Hash;
use proptest::prelude::*;

#[derive(Clone, Debug)]
struct RawClaim {
    id_seed: u64,
    author_byte: u8,
    subject_byte: u8,
    name: String,
    value: Option<String>,
    shared: bool,
}

fn token_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::from("city")),
        Just(String::from("role")),
        Just(String::from("status")),
        Just(String::from("ci")),
        Just(String::from("a")),
        Just(String::from("a\0b")),
        Just(String::new()),
        "[a-z0-9_-]{1,8}",
    ]
}

fn opt_value_strategy() -> impl Strategy<Value = Option<String>> {
    prop_oneof![
        Just(None),
        Just(Some(String::new())),
        Just(Some(String::from("a"))),
        Just(Some(String::from("a\0b"))),
        Just(Some(String::from("alpha"))),
        Just(Some(String::from("alpha_ext"))),
        "[a-z0-9_]{1,8}".prop_map(Some),
    ]
}

fn raw_claims_strategy() -> impl Strategy<Value = Vec<RawClaim>> {
    prop::collection::vec(
        (
            any::<u64>(),
            0u8..4u8,
            0u8..5u8,
            token_strategy(),
            opt_value_strategy(),
            any::<bool>(),
        ),
        0..=20,
    )
    .prop_map(|rows| {
        rows.into_iter()
            .enumerate()
            .map(
                |(idx, (salt, author_byte, subject_byte, name, value, shared))| RawClaim {
                    id_seed: salt.wrapping_add(u64::try_from(idx).unwrap_or(0)),
                    author_byte,
                    subject_byte,
                    name,
                    value,
                    shared,
                },
            )
            .collect()
    })
}

fn materialize_claims(raw: &[RawClaim]) -> Vec<Claim> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(raw.len());
    for item in raw {
        let id = Hash::digest(&item.id_seed.to_le_bytes());
        if !seen.insert(*id.as_bytes()) {
            continue;
        }
        let author: AuthorKey = [item.author_byte; 32];
        let subject = Hash::digest(&[0x42u8, item.subject_byte]);
        let scope = if item.shared {
            TagScope::Shared
        } else {
            TagScope::Local
        };
        out.push(Claim {
            id,
            author,
            subject,
            name: item.name.clone(),
            value: item.value.clone(),
            scope,
        });
    }
    out
}

fn assert_strict_canonical_order(hits: &[Hit]) -> Result<(), TestCaseError> {
    for pair in hits.windows(2) {
        if let (Some(a), Some(b)) = (pair.first(), pair.get(1)) {
            prop_assert!(a.subject.as_bytes() < b.subject.as_bytes());
        }
    }
    for hit in hits {
        for pair in hit.claims.windows(2) {
            if let (Some(a), Some(b)) = (pair.first(), pair.get(1)) {
                prop_assert!(a.id.as_bytes() < b.id.as_bytes());
            }
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn search_is_order_independent_under_claim_permutations(
        raw in raw_claims_strategy(),
        rotate_by in 0usize..=32usize,
        name in token_strategy(),
        author_byte in 0u8..4u8,
        exact_val in token_strategy(),
        mode in 0u8..3u8,
    ) {
        let claims = materialize_claims(&raw);
        let mut rotated = claims.clone();
        if !rotated.is_empty() {
            let shift = rotate_by % rotated.len();
            rotated.rotate_left(shift);
        }
        let mut reversed = claims.clone();
        reversed.reverse();

        let vm = match mode {
            0 => ValueMatch::Any,
            1 => ValueMatch::Bare,
            _ => ValueMatch::Exact(exact_val.as_str()),
        };

        let base_single = search(&claims, &name, vm);
        prop_assert_eq!(&base_single, &search(&rotated, &name, vm));
        prop_assert_eq!(&base_single, &search(&reversed, &name, vm));
        assert_strict_canonical_order(&base_single)?;

        let terms = [
            Term::Name {
                name: &name,
                value: vm,
            },
            Term::Author([author_byte; 32]),
        ];
        let base_multi = search_terms(&claims, &terms, |_| None);
        prop_assert_eq!(&base_multi, &search_terms(&rotated, &terms, |_| None));
        prop_assert_eq!(&base_multi, &search_terms(&reversed, &terms, |_| None));
        assert_strict_canonical_order(&base_multi)?;
    }

    #[test]
    fn search_terms_is_commutative_and_idempotent(
        raw in raw_claims_strategy(),
        name_a in token_strategy(),
        name_b in token_strategy(),
        author_byte in 0u8..4u8,
        want_kind in prop_oneof![Just("doc.put"), Just("note.put")],
    ) {
        let claims = materialize_claims(&raw);
        let kind_fn = |subject: &Hash| {
            let first = subject.as_bytes().first().copied().unwrap_or(0);
            if first % 2 == 0 {
                Some(String::from("doc.put"))
            } else {
                Some(String::from("note.put"))
            }
        };

        let t1 = Term::Name {
            name: &name_a,
            value: ValueMatch::Any,
        };
        let t2 = Term::Author([author_byte; 32]);
        let t3 = Term::SubjectKind(want_kind);
        let t4 = Term::Name {
            name: &name_b,
            value: ValueMatch::Bare,
        };

        let forward = search_terms(&claims, &[t1, t2, t3], kind_fn);
        let permuted = search_terms(&claims, &[t3, t1, t2], kind_fn);
        let duplicated = search_terms(&claims, &[t1, t2, t3, t1, t3, t2], kind_fn);
        prop_assert_eq!(&forward, &permuted);
        prop_assert_eq!(&forward, &duplicated);

        let pair_ab = search_terms(&claims, &[t1, t4], kind_fn);
        let pair_ba = search_terms(&claims, &[t4, t1], kind_fn);
        let pair_dup = search_terms(&claims, &[t1, t4, t1], kind_fn);
        prop_assert_eq!(&pair_ab, &pair_ba);
        prop_assert_eq!(&pair_ab, &pair_dup);
    }

    #[test]
    fn multi_term_and_matches_subject_intersection_and_claim_union(
        raw in raw_claims_strategy(),
        name in token_strategy(),
        author_byte in 0u8..4u8,
    ) {
        let claims = materialize_claims(&raw);
        let t_name = Term::Name {
            name: &name,
            value: ValueMatch::Any,
        };
        let t_author = Term::Author([author_byte; 32]);

        let hits_name = search_terms(&claims, &[t_name], |_| None);
        let hits_author = search_terms(&claims, &[t_author], |_| None);
        let hits_both = search_terms(&claims, &[t_name, t_author], |_| None);

        let map_name: BTreeMap<[u8; 32], BTreeSet<[u8; 32]>> = hits_name
            .iter()
            .map(|h| {
                (
                    *h.subject.as_bytes(),
                    h.claims.iter().map(|c| *c.id.as_bytes()).collect(),
                )
            })
            .collect();
        let map_author: BTreeMap<[u8; 32], BTreeSet<[u8; 32]>> = hits_author
            .iter()
            .map(|h| {
                (
                    *h.subject.as_bytes(),
                    h.claims.iter().map(|c| *c.id.as_bytes()).collect(),
                )
            })
            .collect();

        let expected_subjects: BTreeSet<[u8; 32]> = map_name
            .keys()
            .copied()
            .filter(|subj| map_author.contains_key(subj))
            .collect();
        let actual_subjects: BTreeSet<[u8; 32]> =
            hits_both.iter().map(|h| *h.subject.as_bytes()).collect();
        prop_assert_eq!(&actual_subjects, &expected_subjects);

        for hit in &hits_both {
            let subj = *hit.subject.as_bytes();
            let mut expected_ids = BTreeSet::new();
            if let Some(ids) = map_name.get(&subj) {
                expected_ids.extend(ids.iter().copied());
            }
            if let Some(ids) = map_author.get(&subj) {
                expected_ids.extend(ids.iter().copied());
            }
            let actual_ids: BTreeSet<[u8; 32]> =
                hit.claims.iter().map(|c| *c.id.as_bytes()).collect();
            prop_assert_eq!(actual_ids, expected_ids);
        }
    }

    #[test]
    fn empty_terms_returns_all_subjects_and_skips_subject_kind_lookup(
        raw in raw_claims_strategy(),
    ) {
        let claims = materialize_claims(&raw);
        let calls = RefCell::new(0usize);
        let hits = search_terms(&claims, &[], |_| {
            *calls.borrow_mut() += 1;
            Some(String::from("doc.put"))
        });

        prop_assert_eq!(*calls.borrow(), 0);
        assert_strict_canonical_order(&hits)?;

        let mut expected: BTreeMap<[u8; 32], BTreeSet<[u8; 32]>> = BTreeMap::new();
        for c in &claims {
            expected
                .entry(*c.subject.as_bytes())
                .or_default()
                .insert(*c.id.as_bytes());
        }
        prop_assert_eq!(hits.len(), expected.len());
        for hit in &hits {
            let subj = *hit.subject.as_bytes();
            let actual_ids: BTreeSet<[u8; 32]> =
                hit.claims.iter().map(|c| *c.id.as_bytes()).collect();
            let want_ids = expected.get(&subj).cloned().unwrap_or_default();
            prop_assert_eq!(actual_ids, want_ids);
        }
    }

    #[test]
    fn value_match_enforces_whole_field_and_nul_isolation(
        base_name in "[a-z]{1,6}",
        base_val in "[a-z]{1,6}",
        suffix in "[a-z]{1,4}",
    ) {
        let s_bare = Hash::digest(b"subj-bare");
        let s_empty = Hash::digest(b"subj-empty");
        let s_exact = Hash::digest(b"subj-exact");
        let s_nul_val = Hash::digest(b"subj-nul-val");
        let s_prefix_val = Hash::digest(b"subj-prefix-val");
        let s_nul_name = Hash::digest(b"subj-nul-name");
        let author: AuthorKey = [7u8; 32];

        let claims = vec![
            Claim {
                id: Hash::digest(b"c1"),
                author,
                subject: s_bare,
                name: base_name.clone(),
                value: None,
                scope: TagScope::Shared,
            },
            Claim {
                id: Hash::digest(b"c2"),
                author,
                subject: s_empty,
                name: base_name.clone(),
                value: Some(String::new()),
                scope: TagScope::Shared,
            },
            Claim {
                id: Hash::digest(b"c3"),
                author,
                subject: s_exact,
                name: base_name.clone(),
                value: Some(base_val.clone()),
                scope: TagScope::Shared,
            },
            Claim {
                id: Hash::digest(b"c4"),
                author,
                subject: s_nul_val,
                name: base_name.clone(),
                value: Some(format!("{base_val}\0{suffix}")),
                scope: TagScope::Shared,
            },
            Claim {
                id: Hash::digest(b"c5"),
                author,
                subject: s_prefix_val,
                name: base_name.clone(),
                value: Some(format!("{base_val}{suffix}")),
                scope: TagScope::Shared,
            },
            Claim {
                id: Hash::digest(b"c6"),
                author,
                subject: s_nul_name,
                name: format!("{base_name}\0{suffix}"),
                value: Some(base_val.clone()),
                scope: TagScope::Shared,
            },
        ];

        let bare_hits = search(&claims, &base_name, ValueMatch::Bare);
        prop_assert_eq!(bare_hits.len(), 1);
        prop_assert_eq!(bare_hits.first().map(|h| h.subject), Some(s_bare));

        let empty_hits = search(&claims, &base_name, ValueMatch::Exact(""));
        prop_assert_eq!(empty_hits.len(), 1);
        prop_assert_eq!(empty_hits.first().map(|h| h.subject), Some(s_empty));

        let exact_hits = search(&claims, &base_name, ValueMatch::Exact(&base_val));
        prop_assert_eq!(exact_hits.len(), 1);
        prop_assert_eq!(exact_hits.first().map(|h| h.subject), Some(s_exact));

        let any_hits = search(&claims, &base_name, ValueMatch::Any);
        let any_subjects: BTreeSet<[u8; 32]> =
            any_hits.iter().map(|h| *h.subject.as_bytes()).collect();
        let expected_any: BTreeSet<[u8; 32]> = [
            *s_bare.as_bytes(),
            *s_empty.as_bytes(),
            *s_exact.as_bytes(),
            *s_nul_val.as_bytes(),
            *s_prefix_val.as_bytes(),
        ]
        .into_iter()
        .collect();
        prop_assert_eq!(any_subjects, expected_any);
        prop_assert!(!any_hits.iter().any(|h| h.subject == s_nul_name));
    }

    #[test]
    fn subject_kind_memoizes_once_per_subject_and_contradictions_yield_empty(
        raw in raw_claims_strategy(),
        name in token_strategy(),
    ) {
        let claims = materialize_claims(&raw);
        let distinct_subjects: BTreeSet<[u8; 32]> =
            claims.iter().map(|c| *c.subject.as_bytes()).collect();

        let counts: RefCell<BTreeMap<[u8; 32], usize>> = RefCell::new(BTreeMap::new());
        let lookup = |subject: &Hash| {
            let mut map = counts.borrow_mut();
            let entry = map.entry(*subject.as_bytes()).or_insert(0);
            *entry = entry.saturating_add(1);
            let b = subject.as_bytes().first().copied().unwrap_or(0);
            match b % 3 {
                0 => Some(String::from("doc.put")),
                1 => Some(String::from("note.put")),
                _ => None,
            }
        };

        let base_hits = search_terms(
            &claims,
            &[Term::Name {
                name: &name,
                value: ValueMatch::Any,
            }],
            lookup,
        );
        let narrowed_hits = search_terms(
            &claims,
            &[
                Term::Name {
                    name: &name,
                    value: ValueMatch::Any,
                },
                Term::SubjectKind("doc.put"),
                Term::SubjectKind("doc.put"),
            ],
            lookup,
        );

        let base_subjects: BTreeSet<[u8; 32]> =
            base_hits.iter().map(|h| *h.subject.as_bytes()).collect();
        let narrowed_subjects: BTreeSet<[u8; 32]> =
            narrowed_hits.iter().map(|h| *h.subject.as_bytes()).collect();
        prop_assert!(narrowed_subjects.is_subset(&base_subjects));

        for (&subj, &call_count) in counts.borrow().iter() {
            prop_assert!(distinct_subjects.contains(&subj));
            prop_assert_eq!(call_count, 1);
        }

        let contradictory = search_terms(
            &claims,
            &[
                Term::SubjectKind("doc.put"),
                Term::SubjectKind("note.put"),
            ],
            |subject| {
                let b = subject.as_bytes().first().copied().unwrap_or(0);
                if b % 2 == 0 {
                    Some(String::from("doc.put"))
                } else {
                    Some(String::from("note.put"))
                }
            },
        );
        prop_assert!(contradictory.is_empty());
    }
}
