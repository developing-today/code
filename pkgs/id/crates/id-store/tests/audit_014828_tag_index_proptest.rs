//! Property-based audit suite for `id_store::tag_index` (run 014828).
//!
//! Audited module: `pkgs/id/crates/id-store/src/tag_index.rs`
//! Refs #800, #1793, #4405, #20785

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeSet;

use id_store::tag_claims::{Claim, TagScope};
use id_store::tag_index::{Entry, TagIndex};
use p2panda_core::Hash;
use proptest::prelude::*;

fn tag_text_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("city".to_owned()),
        Just("cityx".to_owned()),
        Just("a".to_owned()),
        Just("a\0b".to_owned()),
        Just(String::new()),
        "[a-z0-9_-]{1,8}",
    ]
}

fn claim_strategy() -> impl Strategy<Value = (u8, u8, String, Option<String>, bool)> {
    (
        1u8..=4u8,
        1u8..=4u8,
        tag_text_strategy(),
        prop::option::of(tag_text_strategy()),
        any::<bool>(),
    )
}

fn id_set(entries: &[Entry]) -> BTreeSet<[u8; 32]> {
    entries.iter().map(|e| *e.claim.as_bytes()).collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Every α, Ω, and author query on `TagIndex` matches an independent filter
    /// over the input `Claim` slice, including NUL-containing strings and bare (`None`) tags.
    #[test]
    fn all_index_queries_match_reference_filter(
        specs in prop::collection::vec(claim_strategy(), 0..24),
        q_subject in 1u8..=5u8,
        q_author in 1u8..=5u8,
        q_name in tag_text_strategy(),
        q_value in prop::option::of(tag_text_strategy()),
    ) {
        let claims: Vec<Claim> = specs
            .into_iter()
            .enumerate()
            .map(|(idx, (subj, auth, name, value, is_local))| {
                let mut id_bytes = [0u8; 32];
                id_bytes[0..8].copy_from_slice(&(idx as u64).to_be_bytes());
                Claim {
                    id: Hash::from_bytes(id_bytes),
                    author: [auth; 32],
                    subject: Hash::from_bytes([subj; 32]),
                    name,
                    value,
                    scope: if is_local { TagScope::Local } else { TagScope::Shared },
                }
            })
            .collect();

        let index = TagIndex::new(&claims);
        prop_assert_eq!(index.len(), claims.len());
        prop_assert_eq!(index.is_empty(), claims.is_empty());

        let subj = Hash::from_bytes([q_subject; 32]);
        let auth = [q_author; 32];

        // α queries
        let exp_subj: BTreeSet<[u8; 32]> = claims
            .iter()
            .filter(|c| c.subject == subj)
            .map(|c| *c.id.as_bytes())
            .collect();
        prop_assert_eq!(id_set(&index.subject(&subj)), exp_subj);

        let exp_subj_name: BTreeSet<[u8; 32]> = claims
            .iter()
            .filter(|c| c.subject == subj && c.name == q_name)
            .map(|c| *c.id.as_bytes())
            .collect();
        prop_assert_eq!(id_set(&index.subject_name(&subj, &q_name)), exp_subj_name);

        let exp_snv: BTreeSet<[u8; 32]> = claims
            .iter()
            .filter(|c| c.subject == subj && c.name == q_name && c.value.as_deref() == q_value.as_deref())
            .map(|c| *c.id.as_bytes())
            .collect();
        prop_assert_eq!(
            id_set(&index.subject_name_value(&subj, &q_name, q_value.as_deref())),
            exp_snv
        );

        // Ω queries
        let exp_named: BTreeSet<[u8; 32]> = claims
            .iter()
            .filter(|c| c.name == q_name)
            .map(|c| *c.id.as_bytes())
            .collect();
        prop_assert_eq!(id_set(&index.named(&q_name)), exp_named);

        let exp_val: BTreeSet<[u8; 32]> = claims
            .iter()
            .filter(|c| c.value.as_deref() == q_value.as_deref())
            .map(|c| *c.id.as_bytes())
            .collect();
        prop_assert_eq!(id_set(&index.value(q_value.as_deref())), exp_val);

        let exp_vn: BTreeSet<[u8; 32]> = claims
            .iter()
            .filter(|c| c.value.as_deref() == q_value.as_deref() && c.name == q_name)
            .map(|c| *c.id.as_bytes())
            .collect();
        prop_assert_eq!(id_set(&index.value_name(q_value.as_deref(), &q_name)), exp_vn);

        // α and Ω triple-field queries must agree identically
        prop_assert_eq!(
            id_set(&index.value_name_subject(q_value.as_deref(), &q_name, &subj)),
            id_set(&index.subject_name_value(&subj, &q_name, q_value.as_deref()))
        );

        // Author queries
        let exp_auth: BTreeSet<[u8; 32]> = claims
            .iter()
            .filter(|c| c.author == auth)
            .map(|c| *c.id.as_bytes())
            .collect();
        prop_assert_eq!(id_set(&index.author(&auth)), exp_auth);

        let exp_auth_name: BTreeSet<[u8; 32]> = claims
            .iter()
            .filter(|c| c.author == auth && c.name == q_name)
            .map(|c| *c.id.as_bytes())
            .collect();
        prop_assert_eq!(id_set(&index.author_name(&auth, &q_name)), exp_auth_name);

        let exp_anv: BTreeSet<[u8; 32]> = claims
            .iter()
            .filter(|c| c.author == auth && c.name == q_name && c.value.as_deref() == q_value.as_deref())
            .map(|c| *c.id.as_bytes())
            .collect();
        prop_assert_eq!(
            id_set(&index.author_name_value(&auth, &q_name, q_value.as_deref())),
            exp_anv
        );
    }

    /// Tuple encoding terminates fields so prefix `x` never matches `x\0y` or `xy`,
    /// and bare (`None`) tags never collide with `Some("")`.
    #[test]
    fn prefix_isolation_and_bare_vs_empty_string_disjointness(
        prefix in "[a-z]{1,6}",
        suffix in "[a-z]{1,6}",
    ) {
        let subj = Hash::from_bytes([0x11; 32]);
        let claims = vec![
            Claim {
                id: Hash::from_bytes([1; 32]),
                author: [1; 32],
                subject: subj,
                name: format!("{prefix}\0{suffix}"),
                value: None,
                scope: TagScope::Shared,
            },
            Claim {
                id: Hash::from_bytes([2; 32]),
                author: [1; 32],
                subject: subj,
                name: format!("{prefix}{suffix}"),
                value: Some(String::new()),
                scope: TagScope::Local,
            },
            Claim {
                id: Hash::from_bytes([3; 32]),
                author: [1; 32],
                subject: subj,
                name: prefix.clone(),
                value: None,
                scope: TagScope::Shared,
            },
            Claim {
                id: Hash::from_bytes([4; 32]),
                author: [1; 32],
                subject: subj,
                name: prefix.clone(),
                value: Some(String::new()),
                scope: TagScope::Local,
            },
        ];

        let index = TagIndex::new(&claims);
        let bare = index.subject_name_value(&subj, &prefix, None);
        let empty = index.subject_name_value(&subj, &prefix, Some(""));
        prop_assert_eq!(bare.len(), 1);
        prop_assert_eq!(bare[0].claim, Hash::from_bytes([3; 32]));
        prop_assert_eq!(empty.len(), 1);
        prop_assert_eq!(empty[0].claim, Hash::from_bytes([4; 32]));
    }
}
