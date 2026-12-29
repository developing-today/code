#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Complementary property-based audit suite for `id_store::search`
//! (run `055509`, Refs #4405, #20785).
//!
//! Covers:
//! - Empty term set returns every distinct subject with all live claims sorted canonically
//!   (including mixed `TagScope::Shared` and `TagScope::Local`).
//! - Kind-only `search_terms` returns all live claims for matching subjects, denies unresolved
//!   (`None`) subjects, and invokes `subject_kind` at most once per distinct subject even with
//!   repeated or conflicting `Term::SubjectKind` terms.
//! - Term-order permutation invariance and conjunction monotonicity (`subjects(T U {t}) <= subjects(T)`).
//! - `ValueMatch::Any` equals the exact disjoint union of `ValueMatch::Bare` and all
//!   `ValueMatch::Exact(v)` matches across distinct tag values (including NUL-containing strings).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use id_store::search::{Term, ValueMatch, search, search_terms};
use id_store::tag_claims::{Claim, TagScope};
use p2panda_core::Hash;
use proptest::prelude::*;

const NAMES: [&str; 4] = ["city", "role", "a", "a\0b"];
const VALUES: [Option<&str>; 5] = [None, Some(""), Some("a"), Some("a\0b"), Some("seattle")];
const KINDS: [&str; 3] = ["document.put", "note.put", "chat.post"];

fn arb_claim(id_seed: u8) -> impl Strategy<Value = Claim> {
    (
        0u8..5u8,
        0u8..3u8,
        0usize..NAMES.len(),
        0usize..VALUES.len(),
        any::<bool>(),
    )
        .prop_map(move |(subj, author, name_idx, val_idx, is_local)| Claim {
            id: Hash::from_bytes([id_seed; 32]),
            author: [author; 32],
            subject: Hash::from_bytes([subj; 32]),
            name: NAMES[name_idx].to_owned(),
            value: VALUES[val_idx].map(str::to_owned),
            scope: if is_local {
                TagScope::Local
            } else {
                TagScope::Shared
            },
        })
}

fn arb_claims() -> impl Strategy<Value = Vec<Claim>> {
    (0usize..=12usize).prop_flat_map(|len| {
        (0..len)
            .map(|i| arb_claim(u8::try_from(i + 1).unwrap()))
            .collect::<Vec<_>>()
    })
}

proptest! {
    #[test]
    fn prop_empty_terms_matches_all_subjects_with_all_claims_sorted(claims in arb_claims()) {
        let hits = search_terms(&claims, &[], |_| None);

        let mut expected: BTreeMap<[u8; 32], BTreeSet<[u8; 32]>> = BTreeMap::new();
        for claim in &claims {
            expected
                .entry(*claim.subject.as_bytes())
                .or_default()
                .insert(*claim.id.as_bytes());
        }

        let actual_subjects: Vec<[u8; 32]> = hits.iter().map(|h| *h.subject.as_bytes()).collect();
        let expected_subjects: Vec<[u8; 32]> = expected.keys().copied().collect();
        prop_assert_eq!(actual_subjects, expected_subjects);

        for hit in &hits {
            let actual_ids: Vec<[u8; 32]> = hit.claims.iter().map(|c| *c.id.as_bytes()).collect();
            let expected_ids: Vec<[u8; 32]> = expected
                .get(hit.subject.as_bytes())
                .unwrap()
                .iter()
                .copied()
                .collect();
            prop_assert_eq!(actual_ids, expected_ids);
        }
    }

    #[test]
    fn prop_kind_only_search_returns_all_subject_claims_and_memoizes_lookups(
        claims in arb_claims(),
        subject_kinds in prop::collection::vec(prop::option::of(0usize..KINDS.len()), 5),
        target_kind_idx in 0usize..KINDS.len(),
        second_kind_idx in 0usize..KINDS.len(),
    ) {
        let mut kind_map: HashMap<[u8; 32], Option<&'static str>> = HashMap::new();
        for (i, k_opt) in subject_kinds.iter().enumerate() {
            let subj_byte = u8::try_from(i).unwrap();
            kind_map.insert([subj_byte; 32], k_opt.map(|idx| KINDS[idx]));
        }

        let target_kind = KINDS[target_kind_idx];
        let second_kind = KINDS[second_kind_idx];
        let call_counts: RefCell<HashMap<[u8; 32], usize>> = RefCell::new(HashMap::new());

        // Pass two kind terms (duplicate if same, conflicting if different) to test memoization.
        let terms = [Term::SubjectKind(target_kind), Term::SubjectKind(second_kind)];
        let hits = search_terms(&claims, &terms, |subj| {
            *call_counts.borrow_mut().entry(*subj.as_bytes()).or_insert(0) += 1;
            kind_map
                .get(subj.as_bytes())
                .and_then(|opt| *opt)
                .map(str::to_owned)
        });

        // subject_kind must be called at most once per distinct subject.
        for count in call_counts.borrow().values() {
            prop_assert!(*count <= 1);
        }

        if target_kind != second_kind {
            // Two distinct kinds on the same subject can never both match.
            prop_assert!(hits.is_empty());
        } else {
            // Kind-only query must return every live claim on matching subjects and zero None subjects.
            let mut all_by_subject: BTreeMap<[u8; 32], BTreeSet<[u8; 32]>> = BTreeMap::new();
            for claim in &claims {
                all_by_subject
                    .entry(*claim.subject.as_bytes())
                    .or_default()
                    .insert(*claim.id.as_bytes());
            }
            for hit in &hits {
                let resolved = kind_map.get(hit.subject.as_bytes()).and_then(|o| *o);
                prop_assert_eq!(resolved, Some(target_kind));
                let actual_ids: Vec<[u8; 32]> = hit.claims.iter().map(|c| *c.id.as_bytes()).collect();
                let expected_ids: Vec<[u8; 32]> = all_by_subject
                    .get(hit.subject.as_bytes())
                    .unwrap()
                    .iter()
                    .copied()
                    .collect();
                prop_assert_eq!(actual_ids, expected_ids);
            }
        }
    }

    #[test]
    fn prop_term_order_invariance_and_conjunction_monotonicity(
        claims in arb_claims(),
        name_idx in 0usize..NAMES.len(),
        val_idx in 0usize..VALUES.len(),
        author_byte in 0u8..3u8,
        kind_idx in 0usize..KINDS.len(),
    ) {
        let value_match = match VALUES[val_idx] {
            None => ValueMatch::Bare,
            Some(v) => ValueMatch::Exact(v),
        };
        let t1 = Term::Name {
            name: NAMES[name_idx],
            value: value_match,
        };
        let t2 = Term::Author([author_byte; 32]);
        let t3 = Term::SubjectKind(KINDS[kind_idx]);

        let kind_fn = |subj: &Hash| {
            let b = subj.as_bytes()[0];
            if b == 4 {
                None
            } else {
                Some(KINDS[usize::from(b) % KINDS.len()].to_owned())
            }
        };

        let hits_123 = search_terms(&claims, &[t1, t2, t3], kind_fn);
        let hits_312 = search_terms(&claims, &[t3, t1, t2], kind_fn);
        let hits_231 = search_terms(&claims, &[t2, t3, t1], kind_fn);
        prop_assert_eq!(&hits_123, &hits_312);
        prop_assert_eq!(&hits_123, &hits_231);

        // Monotonicity: subjects(t1 AND t2 AND t3) <= subjects(t1 AND t2) <= subjects(t1).
        let s1: BTreeSet<[u8; 32]> = search_terms(&claims, &[t1], kind_fn)
            .into_iter()
            .map(|h| *h.subject.as_bytes())
            .collect();
        let s12: BTreeSet<[u8; 32]> = search_terms(&claims, &[t1, t2], kind_fn)
            .into_iter()
            .map(|h| *h.subject.as_bytes())
            .collect();
        let s123: BTreeSet<[u8; 32]> = hits_123
            .into_iter()
            .map(|h| *h.subject.as_bytes())
            .collect();
        prop_assert!(s123.is_subset(&s12));
        prop_assert!(s12.is_subset(&s1));
    }

    #[test]
    fn prop_value_match_any_equals_disjoint_union_of_bare_and_exact(
        claims in arb_claims(),
        name_idx in 0usize..NAMES.len(),
    ) {
        let name = NAMES[name_idx];
        let any_pairs: BTreeSet<([u8; 32], [u8; 32])> = search(&claims, name, ValueMatch::Any)
            .into_iter()
            .flat_map(|h| {
                let s = *h.subject.as_bytes();
                h.claims.into_iter().map(move |c| (s, *c.id.as_bytes()))
            })
            .collect();

        let bare_pairs: BTreeSet<([u8; 32], [u8; 32])> = search(&claims, name, ValueMatch::Bare)
            .into_iter()
            .flat_map(|h| {
                let s = *h.subject.as_bytes();
                h.claims.into_iter().map(move |c| (s, *c.id.as_bytes()))
            })
            .collect();

        let mut union_pairs = bare_pairs.clone();
        for val in VALUES.iter().flatten() {
            let exact_pairs: BTreeSet<([u8; 32], [u8; 32])> =
                search(&claims, name, ValueMatch::Exact(val))
                    .into_iter()
                    .flat_map(|h| {
                        let s = *h.subject.as_bytes();
                        h.claims.into_iter().map(move |c| (s, *c.id.as_bytes()))
                    })
                    .collect();
            // Bare and Exact must never overlap.
            prop_assert!(bare_pairs.is_disjoint(&exact_pairs));
            union_pairs.extend(exact_pairs);
        }

        prop_assert_eq!(any_pairs, union_pairs);
    }
}
