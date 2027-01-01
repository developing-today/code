//! Pass-5 property-based audit tests for `id_store::search`.
//!
//! Covers permutation invariance and canonical byte ordering of `search` and
//! `search_terms`, whole-field isolation (no NUL/prefix bleeding), `ValueMatch`
//! (`Any` / `Bare` / `Exact`) oracle equivalence, multi-term AND semantics, and
//! `subject_kind` per-subject memoization.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::waiting::AuthorKey;
use id_store::search::{Term, ValueMatch, search, search_terms};
use id_store::tag_claims::{Claim, TagScope};
use p2panda_core::Hash;
use proptest::prelude::*;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

fn make_claim(
    id_tag: u16,
    author_tag: u8,
    subject_tag: u8,
    name: &str,
    value: Option<&str>,
) -> Claim {
    let mut id_bytes = [0u8; 32];
    id_bytes[0..2].copy_from_slice(&id_tag.to_be_bytes());
    let author: AuthorKey = [author_tag; 32];
    Claim {
        id: Hash::from_bytes(id_bytes),
        author,
        subject: Hash::from_bytes([subject_tag; 32]),
        name: name.to_owned(),
        value: value.map(str::to_owned),
        scope: TagScope::Shared,
    }
}

fn tag_name_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("city".to_owned()),
        Just("topic".to_owned()),
        Just("a".to_owned()),
        Just("a\0b".to_owned()),
    ]
}

fn tag_value_strategy() -> impl Strategy<Value = Option<String>> {
    prop_oneof![
        Just(None),
        Just(Some("v1".to_owned())),
        Just(Some("v2".to_owned())),
        Just(Some("a".to_owned())),
        Just(Some("a\0b".to_owned())),
    ]
}

proptest! {
    #[test]
    fn search_is_permutation_invariant_and_matches_oracle(
        specs in prop::collection::vec(
            (1u8..6u8, 1u8..6u8, tag_name_strategy(), tag_value_strategy()),
            0..25
        ),
        query_name in tag_name_strategy(),
        mode in 0u8..3u8,
        exact_val in prop_oneof![Just("v1"), Just("v2"), Just("a"), Just("a\0b")],
    ) {
        let claims: Vec<Claim> = specs
            .into_iter()
            .enumerate()
            .map(|(idx, (auth, subj, name, val))| {
                let id_tag = u16::try_from(idx + 1).unwrap_or(u16::MAX);
                make_claim(id_tag, auth, subj, &name, val.as_deref())
            })
            .collect();

        let value_match = match mode {
            0 => ValueMatch::Any,
            1 => ValueMatch::Bare,
            _ => ValueMatch::Exact(exact_val),
        };

        let hits_fwd = search(&claims, &query_name, value_match);
        let mut reversed = claims.clone();
        reversed.reverse();
        let hits_rev = search(&reversed, &query_name, value_match);

        prop_assert_eq!(&hits_fwd, &hits_rev);

        // Hits sorted by subject bytes; claims within each hit sorted by claim id bytes.
        for pair in hits_fwd.windows(2) {
            prop_assert!(pair[0].subject.as_bytes() < pair[1].subject.as_bytes());
        }
        for hit in &hits_fwd {
            for pair in hit.claims.windows(2) {
                prop_assert!(pair[0].id.as_bytes() < pair[1].id.as_bytes());
            }
        }

        // Reference oracle check.
        let mut expected_by_subject: BTreeMap<[u8; 32], BTreeSet<[u8; 32]>> = BTreeMap::new();
        for c in &claims {
            let matches_val = match value_match {
                ValueMatch::Any => true,
                ValueMatch::Bare => c.value.is_none(),
                ValueMatch::Exact(v) => c.value.as_deref() == Some(v),
            };
            if c.name == query_name && matches_val {
                expected_by_subject
                    .entry(*c.subject.as_bytes())
                    .or_default()
                    .insert(*c.id.as_bytes());
            }
        }

        prop_assert_eq!(hits_fwd.len(), expected_by_subject.len());
        for (hit, (exp_subj, exp_ids)) in hits_fwd.iter().zip(expected_by_subject.iter()) {
            prop_assert_eq!(hit.subject.as_bytes(), exp_subj);
            let got_ids: BTreeSet<[u8; 32]> = hit.claims.iter().map(|c| *c.id.as_bytes()).collect();
            prop_assert_eq!(&got_ids, exp_ids);
        }
    }

    #[test]
    fn search_terms_combines_and_and_memoizes_subject_kind(
        subj_tags in prop::collection::btree_set(1u8..8u8, 1..6),
        target_author in 1u8..4u8,
    ) {
        let mut claims = Vec::new();
        let mut next_id = 1u16;
        for &subj in &subj_tags {
            claims.push(make_claim(next_id, target_author, subj, "topic", Some("rust")));
            next_id = next_id.saturating_add(1);
            claims.push(make_claim(next_id, target_author.wrapping_add(1), subj, "flag", None));
            next_id = next_id.saturating_add(1);
        }

        // Empty term set matches every subject with all its live claims.
        let all_hits = search_terms(&claims, &[], |_| None);
        prop_assert_eq!(all_hits.len(), subj_tags.len());
        for hit in &all_hits {
            prop_assert_eq!(hit.claims.len(), 2);
        }

        // Multi-term AND with repeated SubjectKind calls lookup at most once per subject.
        let call_counts: RefCell<BTreeMap<[u8; 32], usize>> = RefCell::new(BTreeMap::new());
        let even_subjects: BTreeSet<[u8; 32]> = subj_tags
            .iter()
            .copied()
            .filter(|s| s.is_multiple_of(2))
            .map(|s| *Hash::from_bytes([s; 32]).as_bytes())
            .collect();

        let hits = search_terms(
            &claims,
            &[
                Term::Name {
                    name: "topic",
                    value: ValueMatch::Exact("rust"),
                },
                Term::Author([target_author; 32]),
                Term::SubjectKind("document.put"),
                Term::SubjectKind("document.put"),
            ],
            |subject| {
                let key = *subject.as_bytes();
                *call_counts.borrow_mut().entry(key).or_insert(0) += 1;
                if even_subjects.contains(&key) {
                    Some("document.put".to_owned())
                } else {
                    Some("note.put".to_owned())
                }
            },
        );

        prop_assert_eq!(hits.len(), even_subjects.len());
        for count in call_counts.borrow().values() {
            prop_assert!(*count <= 1, "subject_kind called more than once for a subject");
        }
    }
}
