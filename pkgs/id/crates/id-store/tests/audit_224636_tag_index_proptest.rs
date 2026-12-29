//! Property-based tests for `id_store::tag_index` (audit run 224636).

use std::collections::BTreeSet;

use id_core::waiting::AuthorKey;
use id_store::tag_claims::{Claim, TagScope};
use id_store::tag_index::{Entry, TagIndex};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash(b: u8) -> Hash {
    Hash::from_bytes([b; 32])
}

fn author(b: u8) -> AuthorKey {
    [b; 32]
}

fn name_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("a".to_owned()),
        Just("ab".to_owned()),
        Just("a\0b".to_owned()),
        Just("city".to_owned()),
        Just("".to_owned()),
    ]
}

fn value_strategy() -> impl Strategy<Value = Option<String>> {
    prop_oneof![
        Just(None),
        Just(Some("".to_owned())),
        Just(Some("v".to_owned())),
        Just(Some("v\0x".to_owned())),
        Just(Some("vx".to_owned())),
    ]
}

fn scope_strategy() -> impl Strategy<Value = TagScope> {
    prop_oneof![Just(TagScope::Shared), Just(TagScope::Local)]
}

fn claim_strategy(id: u8) -> impl Strategy<Value = Claim> {
    (
        1u8..=4u8,
        1u8..=4u8,
        name_strategy(),
        value_strategy(),
        scope_strategy(),
    )
        .prop_map(move |(subj, auth, name, value, scope)| Claim {
            id: hash(id),
            author: author(auth),
            subject: hash(subj),
            name,
            value,
            scope,
        })
}

fn claims_strategy() -> impl Strategy<Value = Vec<Claim>> {
    (0usize..=18usize).prop_flat_map(|len| {
        let strats: Vec<_> = (1u8..=u8::try_from(len).unwrap_or(18))
            .map(claim_strategy)
            .collect();
        strats
    })
}

fn entry_ids(entries: &[Entry]) -> BTreeSet<[u8; 32]> {
    entries.iter().map(|e| *e.claim.as_bytes()).collect()
}

fn claim_ids<'a>(claims: impl Iterator<Item = &'a Claim>) -> BTreeSet<[u8; 32]> {
    claims.map(|c| *c.id.as_bytes()).collect()
}

proptest! {
    #[test]
    fn prop_all_query_methods_match_linear_filter_oracle(
        claims in claims_strategy(),
        q_subject in 1u8..=5u8,
        q_author in 1u8..=5u8,
        q_name in name_strategy(),
        q_value in value_strategy(),
    ) {
        let index = TagIndex::new(&claims);
        prop_assert_eq!(index.len(), claims.len());
        prop_assert_eq!(index.is_empty(), claims.is_empty());

        let subj = hash(q_subject);
        let auth = author(q_author);
        let val_ref = q_value.as_deref();

        prop_assert_eq!(
            entry_ids(&index.subject(&subj)),
            claim_ids(claims.iter().filter(|c| c.subject == subj))
        );
        prop_assert_eq!(
            entry_ids(&index.subject_name(&subj, &q_name)),
            claim_ids(claims.iter().filter(|c| c.subject == subj && c.name == q_name))
        );
        prop_assert_eq!(
            entry_ids(&index.subject_name_value(&subj, &q_name, val_ref)),
            claim_ids(
                claims
                    .iter()
                    .filter(|c| c.subject == subj && c.name == q_name && c.value.as_deref() == val_ref)
            )
        );
        prop_assert_eq!(
            entry_ids(&index.named(&q_name)),
            claim_ids(claims.iter().filter(|c| c.name == q_name))
        );
        prop_assert_eq!(
            entry_ids(&index.value(val_ref)),
            claim_ids(claims.iter().filter(|c| c.value.as_deref() == val_ref))
        );
        prop_assert_eq!(
            entry_ids(&index.value_name(val_ref, &q_name)),
            claim_ids(
                claims
                    .iter()
                    .filter(|c| c.value.as_deref() == val_ref && c.name == q_name)
            )
        );
        prop_assert_eq!(
            entry_ids(&index.value_name_subject(val_ref, &q_name, &subj)),
            claim_ids(
                claims
                    .iter()
                    .filter(|c| c.value.as_deref() == val_ref && c.name == q_name && c.subject == subj)
            )
        );
        prop_assert_eq!(
            entry_ids(&index.author(&auth)),
            claim_ids(claims.iter().filter(|c| c.author == auth))
        );
        prop_assert_eq!(
            entry_ids(&index.author_name(&auth, &q_name)),
            claim_ids(claims.iter().filter(|c| c.author == auth && c.name == q_name))
        );
        prop_assert_eq!(
            entry_ids(&index.author_name_value(&auth, &q_name, val_ref)),
            claim_ids(
                claims
                    .iter()
                    .filter(|c| c.author == auth && c.name == q_name && c.value.as_deref() == val_ref)
            )
        );
    }

    #[test]
    fn prop_tuple_prefix_isolation_prevents_null_and_prefix_bleed(
        subj_id in 1u8..=4u8,
        auth_id in 1u8..=4u8,
    ) {
        let subj = hash(subj_id);
        let auth = author(auth_id);
        let claims = vec![
            Claim {
                id: hash(1),
                author: auth,
                subject: subj,
                name: "a".to_owned(),
                value: None,
                scope: TagScope::Shared,
            },
            Claim {
                id: hash(2),
                author: auth,
                subject: subj,
                name: "a".to_owned(),
                value: Some("".to_owned()),
                scope: TagScope::Shared,
            },
            Claim {
                id: hash(3),
                author: auth,
                subject: subj,
                name: "a\0b".to_owned(),
                value: Some("v\0x".to_owned()),
                scope: TagScope::Local,
            },
            Claim {
                id: hash(4),
                author: auth,
                subject: subj,
                name: "ab".to_owned(),
                value: Some("v".to_owned()),
                scope: TagScope::Shared,
            },
        ];
        let index = TagIndex::new(&claims);

        // Bare tag (None) is strictly distinct from empty string Some("").
        prop_assert_eq!(
            entry_ids(&index.subject_name_value(&subj, "a", None)),
            BTreeSet::from([[1; 32]])
        );
        prop_assert_eq!(
            entry_ids(&index.subject_name_value(&subj, "a", Some(""))),
            BTreeSet::from([[2; 32]])
        );
        // "a" must not bleed into "a\0b" or "ab".
        prop_assert_eq!(
            entry_ids(&index.subject_name(&subj, "a")),
            BTreeSet::from([[1; 32], [2; 32]])
        );
        // "v" must not bleed into "v\0x".
        prop_assert_eq!(
            entry_ids(&index.value(Some("v"))),
            BTreeSet::from([[4; 32]])
        );
        prop_assert_eq!(
            entry_ids(&index.author_name_value(&auth, "a\0b", Some("v\0x"))),
            BTreeSet::from([[3; 32]])
        );
    }

    #[test]
    fn prop_build_order_invariance_across_permutations(
        claims in claims_strategy(),
        seed in any::<u64>(),
    ) {
        let baseline = TagIndex::new(&claims);
        let mut shuffled = claims;
        let n = shuffled.len();
        for i in 0..n {
            let j = usize::try_from((seed.wrapping_add(i as u64 * 31)) % (n as u64)).unwrap_or(0);
            shuffled.swap(i, j);
        }
        let rebuilt = TagIndex::new(&shuffled);
        prop_assert_eq!(rebuilt, baseline);
    }
}
