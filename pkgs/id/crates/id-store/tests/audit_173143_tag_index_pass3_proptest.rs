//! Pass-3 property-based audit tests for `id_store::tag_index`.
//!
//! Covers α (`subject`), Ω (`value`), and `by_author` tuple-index agreement,
//! permutation invariance, tuple-prefix isolation against NUL/substring bleed,
//! bare-tag (`None`) vs empty-string (`Some("")`) separation, and cardinality.
//!
//! Refs #1793, #800.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_store::tag_claims::{Claim, TagScope};
use id_store::tag_index::TagIndex;
use p2panda_core::Hash;
use proptest::prelude::*;

fn arb_scope() -> impl Strategy<Value = TagScope> {
    prop_oneof![Just(TagScope::Shared), Just(TagScope::Local)]
}

fn arb_small_text() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        Just("a".to_owned()),
        Just("ab".to_owned()),
        Just("a\0b".to_owned()),
        "[a-z0-9_:-]{1,12}",
    ]
}

fn arb_claim(id_seed: u8) -> impl Strategy<Value = Claim> {
    (
        0_u8..4_u8,
        0_u8..4_u8,
        arb_small_text(),
        prop::option::of(arb_small_text()),
        arb_scope(),
    )
        .prop_map(move |(subj, auth, name, value, scope)| Claim {
            id: Hash::from_bytes([id_seed; 32]),
            author: [auth; 32],
            subject: Hash::from_bytes([subj; 32]),
            name: if name.is_empty() {
                "t".to_owned()
            } else {
                name
            },
            value,
            scope,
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
    /// Every α, Ω, and author query axis agrees identically with a linear filter
    /// over the underlying claims set.
    #[test]
    fn alpha_omega_author_indices_agree_with_reference_filter(
        claims in arb_claims(),
        q_subj in 0_u8..4_u8,
        q_auth in 0_u8..4_u8,
        q_name in arb_small_text(),
        q_val in prop::option::of(arb_small_text()),
    ) {
        let index = TagIndex::new(&claims);
        let subj = Hash::from_bytes([q_subj; 32]);
        let auth = [q_auth; 32];
        let name = if q_name.is_empty() { "t" } else { q_name.as_str() };
        let val_ref = q_val.as_deref();

        let ids = |entries: Vec<id_store::tag_index::Entry>| -> BTreeSet<[u8; 32]> {
            entries.into_iter().map(|e| *e.claim.as_bytes()).collect()
        };
        let ref_ids = |pred: &dyn Fn(&Claim) -> bool| -> BTreeSet<[u8; 32]> {
            claims.iter().filter(|c| pred(c)).map(|c| *c.id.as_bytes()).collect()
        };

        prop_assert_eq!(ids(index.subject(&subj)), ref_ids(&|c| c.subject == subj));
        prop_assert_eq!(
            ids(index.subject_name(&subj, name)),
            ref_ids(&|c| c.subject == subj && c.name == name)
        );
        prop_assert_eq!(
            ids(index.subject_name_value(&subj, name, val_ref)),
            ref_ids(&|c| c.subject == subj && c.name == name && c.value.as_deref() == val_ref)
        );
        prop_assert_eq!(ids(index.named(name)), ref_ids(&|c| c.name == name));
        prop_assert_eq!(ids(index.value(val_ref)), ref_ids(&|c| c.value.as_deref() == val_ref));
        prop_assert_eq!(
            ids(index.value_name(val_ref, name)),
            ref_ids(&|c| c.value.as_deref() == val_ref && c.name == name)
        );
        prop_assert_eq!(
            ids(index.value_name_subject(val_ref, name, &subj)),
            ref_ids(&|c| c.value.as_deref() == val_ref && c.name == name && c.subject == subj)
        );
        prop_assert_eq!(ids(index.author(&auth)), ref_ids(&|c| c.author == auth));
        prop_assert_eq!(
            ids(index.author_name(&auth, name)),
            ref_ids(&|c| c.author == auth && c.name == name)
        );
        prop_assert_eq!(
            ids(index.author_name_value(&auth, name, val_ref)),
            ref_ids(&|c| c.author == auth && c.name == name && c.value.as_deref() == val_ref)
        );
    }

    /// Building `TagIndex` over any reversed or rotated ordering of unique claims
    /// produces an equal `TagIndex`.
    #[test]
    fn tag_index_is_permutation_invariant(claims in arb_claims(), rot in 0_usize..6_usize) {
        let forward = TagIndex::new(&claims);
        let mut reversed = claims.clone();
        reversed.reverse();
        let mut rotated = claims;
        rotated.rotate_left(rot);

        prop_assert_eq!(&forward, &TagIndex::new(&reversed));
        prop_assert_eq!(&forward, &TagIndex::new(&rotated));
    }

    /// Tuple-encoded field termination prevents prefix bleed between `"a"`, `"ab"`,
    /// and `"a\0b"` on both tag names and tag values.
    #[test]
    fn tuple_prefix_isolation_prevents_nul_and_substring_bleed(
        subj_byte in any::<u8>(),
        auth_byte in any::<u8>(),
    ) {
        let subj = Hash::from_bytes([subj_byte; 32]);
        let auth = [auth_byte; 32];
        let claims = vec![
            Claim {
                id: Hash::from_bytes([1; 32]),
                author: auth,
                subject: subj,
                name: "a".to_owned(),
                value: Some("a".to_owned()),
                scope: TagScope::Shared,
            },
            Claim {
                id: Hash::from_bytes([2; 32]),
                author: auth,
                subject: subj,
                name: "ab".to_owned(),
                value: Some("ab".to_owned()),
                scope: TagScope::Shared,
            },
            Claim {
                id: Hash::from_bytes([3; 32]),
                author: auth,
                subject: subj,
                name: "a\0b".to_owned(),
                value: Some("a\0b".to_owned()),
                scope: TagScope::Local,
            },
        ];
        let idx = TagIndex::new(&claims);

        let by_name = idx.subject_name(&subj, "a");
        prop_assert_eq!(by_name.len(), 1);
        prop_assert_eq!(by_name[0].claim, Hash::from_bytes([1; 32]));

        let by_val = idx.value(Some("a"));
        prop_assert_eq!(by_val.len(), 1);
        prop_assert_eq!(by_val[0].claim, Hash::from_bytes([1; 32]));

        let by_nul = idx.author_name_value(&auth, "a\0b", Some("a\0b"));
        prop_assert_eq!(by_nul.len(), 1);
        prop_assert_eq!(by_nul[0].claim, Hash::from_bytes([3; 32]));
    }

    /// Bare tags (`None`) and empty-string values (`Some("")`) are strictly distinct
    /// across α, Ω, and author lookups.
    #[test]
    fn bare_tag_and_empty_string_value_are_strictly_distinct(
        subj_byte in any::<u8>(),
        auth_byte in any::<u8>(),
        name in "[a-z]{1,8}",
    ) {
        let subj = Hash::from_bytes([subj_byte; 32]);
        let auth = [auth_byte; 32];
        let claims = vec![
            Claim {
                id: Hash::from_bytes([10; 32]),
                author: auth,
                subject: subj,
                name: name.clone(),
                value: None,
                scope: TagScope::Shared,
            },
            Claim {
                id: Hash::from_bytes([11; 32]),
                author: auth,
                subject: subj,
                name: name.clone(),
                value: Some(String::new()),
                scope: TagScope::Shared,
            },
        ];
        let idx = TagIndex::new(&claims);

        let bare = idx.subject_name_value(&subj, &name, None);
        let empty = idx.subject_name_value(&subj, &name, Some(""));
        prop_assert_eq!(bare.len(), 1);
        prop_assert_eq!(empty.len(), 1);
        prop_assert_eq!(bare[0].claim, Hash::from_bytes([10; 32]));
        prop_assert_eq!(empty[0].claim, Hash::from_bytes([11; 32]));
        prop_assert_eq!(idx.value(None).len(), 1);
        prop_assert_eq!(idx.value(Some("")).len(), 1);
    }

    /// `len()` and `is_empty()` accurately reflect the number of distinct claims.
    #[test]
    fn len_and_is_empty_match_unique_claim_count(claims in arb_claims(), take_n in 0_usize..=6_usize) {
        let slice = &claims[..take_n];
        let idx = TagIndex::new(slice);
        prop_assert_eq!(idx.len(), take_n);
        prop_assert_eq!(idx.is_empty(), take_n == 0);
    }
}
