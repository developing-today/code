//! Property-based audit tests for [`id_store::tag_index`]
//! (`Refs #800`, `Refs #1793`, `Refs #4405`).
//!
//! Run slug: `id-store-audit-tag-index-20270101-154430-v1`
//!
//! Strictly additive, file-disjoint integration tests validating:
//! - Empty index invariants across all ten query methods
//! - Input permutation invariance and `PartialEq` consistency
//! - Oracle equivalence across α (`subject*`), Ω (`value*`, `named`), and
//!   author (`author*`) indexes
//! - Embedded NUL (`\0`), empty-string, and prefix-collision isolation
//! - Bare (`None`) vs valued (`Some`) separation and `TagScope` preservation
//! - Distinct-ID tie-breaking retention

use std::collections::BTreeSet;

use id_store::tag_claims::{Claim, TagScope};
use id_store::tag_index::{Entry, TagIndex};
use p2panda_core::Hash;
use proptest::prelude::*;

fn arb_tag_text() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        Just(String::from("a")),
        Just(String::from("a\0b")),
        Just(String::from("ab")),
        "[a-z0-9_\\-\0]{0,12}",
    ]
}

fn arb_scope() -> impl Strategy<Value = TagScope> {
    prop_oneof![Just(TagScope::Shared), Just(TagScope::Local)]
}

fn arb_unique_claims() -> impl Strategy<Value = Vec<Claim>> {
    prop::collection::vec(
        (
            any::<u8>(),
            any::<u8>(),
            any::<u8>(),
            arb_tag_text(),
            prop::option::of(arb_tag_text()),
            arb_scope(),
        ),
        0..=24,
    )
    .prop_map(|rows| {
        let mut seen = BTreeSet::new();
        rows.into_iter()
            .filter_map(|(id, author, subject, name, value, scope)| {
                if !seen.insert(id) {
                    return None;
                }
                Some(Claim {
                    id: Hash::from_bytes([id; 32]),
                    author: [author; 32],
                    subject: Hash::from_bytes([subject; 32]),
                    name,
                    value,
                    scope,
                })
            })
            .collect()
    })
}

fn entry_ids(entries: &[Entry]) -> BTreeSet<[u8; 32]> {
    entries
        .iter()
        .map(|entry| *entry.claim.as_bytes())
        .collect()
}

fn expected_entries<'a>(claims: &'a [Claim], pred: impl Fn(&Claim) -> bool) -> BTreeSet<[u8; 32]> {
    claims
        .iter()
        .filter(|claim| pred(claim))
        .map(|claim| *claim.id.as_bytes())
        .collect()
}

#[test]
fn empty_index_returns_empty_for_every_query() {
    let default_idx = TagIndex::default();
    let built_idx = TagIndex::new(&[]);
    assert_eq!(default_idx, built_idx);
    assert_eq!(built_idx.len(), 0);
    assert!(built_idx.is_empty());

    let subj = Hash::from_bytes([1; 32]);
    let author = [2; 32];
    assert!(built_idx.subject(&subj).is_empty());
    assert!(built_idx.subject_name(&subj, "a").is_empty());
    assert!(built_idx.subject_name_value(&subj, "a", None).is_empty());
    assert!(
        built_idx
            .subject_name_value(&subj, "a", Some("v"))
            .is_empty()
    );
    assert!(built_idx.named("a").is_empty());
    assert!(built_idx.value(None).is_empty());
    assert!(built_idx.value(Some("v")).is_empty());
    assert!(built_idx.value_name(None, "a").is_empty());
    assert!(
        built_idx
            .value_name_subject(Some("v"), "a", &subj)
            .is_empty()
    );
    assert!(built_idx.author(&author).is_empty());
    assert!(built_idx.author_name(&author, "a").is_empty());
    assert!(built_idx.author_name_value(&author, "a", None).is_empty());
}

#[test]
fn nul_prefix_bare_and_duplicate_field_claims_stay_isolated() {
    let subj = Hash::from_bytes([9; 32]);
    let author = [7; 32];
    let claims = [
        Claim {
            id: Hash::from_bytes([1; 32]),
            author,
            subject: subj,
            name: String::from("a"),
            value: None,
            scope: TagScope::Shared,
        },
        Claim {
            id: Hash::from_bytes([2; 32]),
            author,
            subject: subj,
            name: String::from("a"),
            value: None,
            scope: TagScope::Shared,
        },
        Claim {
            id: Hash::from_bytes([3; 32]),
            author,
            subject: subj,
            name: String::from("a\0b"),
            value: Some(String::from("v\0w")),
            scope: TagScope::Local,
        },
        Claim {
            id: Hash::from_bytes([4; 32]),
            author,
            subject: subj,
            name: String::from("a"),
            value: Some(String::from("v")),
            scope: TagScope::Local,
        },
    ];
    let idx = TagIndex::new(&claims);
    assert_eq!(idx.len(), 4);
    assert!(!idx.is_empty());

    // Distinct claim IDs with identical metadata must both be retained.
    assert_eq!(
        entry_ids(&idx.subject_name_value(&subj, "a", None)),
        BTreeSet::from([[1; 32], [2; 32]])
    );
    // Embedded NUL terminates exact field match.
    assert_eq!(
        entry_ids(&idx.subject_name(&subj, "a")),
        BTreeSet::from([[1; 32], [2; 32], [4; 32]])
    );
    assert_eq!(entry_ids(&idx.value(Some("v"))), BTreeSet::from([[4; 32]]));
    assert_eq!(
        entry_ids(&idx.value(Some("v\0w"))),
        BTreeSet::from([[3; 32]])
    );
    let local_entries = idx.value_name_subject(Some("v\0w"), "a\0b", &subj);
    assert_eq!(local_entries.len(), 1);
    assert_eq!(local_entries[0].scope, TagScope::Local);
}

proptest! {
    #[test]
    fn permutation_invariant_and_matches_oracle_across_all_three_indices(
        claims in arb_unique_claims(),
        q_subject in any::<u8>(),
        q_author in any::<u8>(),
        q_name in arb_tag_text(),
        q_value in prop::option::of(arb_tag_text()),
    ) {
        let index = TagIndex::new(&claims);
        let mut reversed = claims.clone();
        reversed.reverse();
        let rev_index = TagIndex::new(&reversed);

        prop_assert_eq!(&index, &rev_index);
        prop_assert_eq!(index.len(), claims.len());
        prop_assert_eq!(index.is_empty(), claims.is_empty());

        let subj = Hash::from_bytes([q_subject; 32]);
        let author = [q_author; 32];
        let val_ref = q_value.as_deref();

        prop_assert_eq!(
            entry_ids(&index.subject(&subj)),
            expected_entries(&claims, |c| c.subject == subj)
        );
        prop_assert_eq!(
            entry_ids(&index.subject_name(&subj, &q_name)),
            expected_entries(&claims, |c| c.subject == subj && c.name == q_name)
        );
        prop_assert_eq!(
            entry_ids(&index.subject_name_value(&subj, &q_name, val_ref)),
            expected_entries(&claims, |c| {
                c.subject == subj && c.name == q_name && c.value.as_deref() == val_ref
            })
        );
        prop_assert_eq!(
            entry_ids(&index.named(&q_name)),
            expected_entries(&claims, |c| c.name == q_name)
        );
        prop_assert_eq!(
            entry_ids(&index.value(val_ref)),
            expected_entries(&claims, |c| c.value.as_deref() == val_ref)
        );
        prop_assert_eq!(
            entry_ids(&index.value_name(val_ref, &q_name)),
            expected_entries(&claims, |c| c.value.as_deref() == val_ref && c.name == q_name)
        );
        prop_assert_eq!(
            entry_ids(&index.value_name_subject(val_ref, &q_name, &subj)),
            expected_entries(&claims, |c| {
                c.value.as_deref() == val_ref && c.name == q_name && c.subject == subj
            })
        );
        prop_assert_eq!(
            entry_ids(&index.author(&author)),
            expected_entries(&claims, |c| c.author == author)
        );
        prop_assert_eq!(
            entry_ids(&index.author_name(&author, &q_name)),
            expected_entries(&claims, |c| c.author == author && c.name == q_name)
        );
        prop_assert_eq!(
            entry_ids(&index.author_name_value(&author, &q_name, val_ref)),
            expected_entries(&claims, |c| {
                c.author == author && c.name == q_name && c.value.as_deref() == val_ref
            })
        );

        // Every returned entry preserves its exact scope and author provenance.
        for entry in index.subject(&subj) {
            if let Some(orig) = claims.iter().find(|c| c.id == entry.claim) {
                prop_assert_eq!(entry.scope, orig.scope);
                prop_assert_eq!(entry.author, orig.author);
                prop_assert_eq!(entry.name.as_str(), orig.name.as_str());
                prop_assert_eq!(entry.value.as_deref(), orig.value.as_deref());
            }
        }
    }
}
