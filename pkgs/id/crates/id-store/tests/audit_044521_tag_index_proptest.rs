#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit tests for `id_store::tag_index` (run 044521).
//!
//! Covers alpha/omega/author tuple-index equivalence against a linear scan
//! model, `subject_name_value` vs. `value_name_subject` symmetry, embedded-NUL
//! prefix isolation, and bare-tag (`None`) vs. empty-string (`Some("")`) separation.

use std::collections::BTreeSet;

use id_store::tag_claims::{Claim, TagScope};
use id_store::tag_index::{Entry, TagIndex};
use p2panda_core::Hash;
use proptest::prelude::*;

fn small_tag_str() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("city".to_owned()),
        Just("cityx".to_owned()),
        Just("a".to_owned()),
        Just("a\0b".to_owned()),
        Just(String::new()),
        Just("topic".to_owned()),
    ]
}

fn arb_claims() -> impl Strategy<Value = Vec<Claim>> {
    proptest::collection::vec(
        (
            0u8..4u8,
            0u8..4u8,
            small_tag_str(),
            proptest::option::of(small_tag_str()),
        ),
        0..32,
    )
    .prop_map(|items| {
        items
            .into_iter()
            .enumerate()
            .map(|(idx, (subj, auth, name, value))| {
                let mut id_bytes = [0u8; 32];
                id_bytes[..8].copy_from_slice(&(idx as u64).to_be_bytes());
                Claim {
                    id: Hash::from_bytes(id_bytes),
                    author: [auth; 32],
                    subject: Hash::from_bytes([subj; 32]),
                    name,
                    value,
                    scope: TagScope::Shared,
                }
            })
            .collect()
    })
}

fn ids_of(entries: &[Entry]) -> BTreeSet<[u8; 32]> {
    entries.iter().map(|e| *e.claim.as_bytes()).collect()
}

proptest! {
    #[test]
    fn all_index_queries_match_linear_filter_model(
        claims in arb_claims(),
        q_subj_byte in 0u8..5u8,
        q_auth_byte in 0u8..5u8,
        q_name in small_tag_str(),
        q_val in proptest::option::of(small_tag_str()),
    ) {
        let index = TagIndex::new(&claims);
        prop_assert_eq!(index.len(), claims.len());
        prop_assert_eq!(index.is_empty(), claims.is_empty());

        let q_subj = Hash::from_bytes([q_subj_byte; 32]);
        let q_auth = [q_auth_byte; 32];
        let q_val_ref = q_val.as_deref();

        let expected_subject: BTreeSet<[u8; 32]> = claims
            .iter()
            .filter(|c| c.subject == q_subj)
            .map(|c| *c.id.as_bytes())
            .collect();
        prop_assert_eq!(ids_of(&index.subject(&q_subj)), expected_subject);

        let expected_subject_name: BTreeSet<[u8; 32]> = claims
            .iter()
            .filter(|c| c.subject == q_subj && c.name == q_name)
            .map(|c| *c.id.as_bytes())
            .collect();
        prop_assert_eq!(
            ids_of(&index.subject_name(&q_subj, &q_name)),
            expected_subject_name
        );

        let expected_snv: BTreeSet<[u8; 32]> = claims
            .iter()
            .filter(|c| c.subject == q_subj && c.name == q_name && c.value.as_deref() == q_val_ref)
            .map(|c| *c.id.as_bytes())
            .collect();
        let alpha_snv = ids_of(&index.subject_name_value(&q_subj, &q_name, q_val_ref));
        let omega_vns = ids_of(&index.value_name_subject(q_val_ref, &q_name, &q_subj));
        prop_assert_eq!(&alpha_snv, &expected_snv);
        prop_assert_eq!(&omega_vns, &expected_snv);

        let expected_named: BTreeSet<[u8; 32]> = claims
            .iter()
            .filter(|c| c.name == q_name)
            .map(|c| *c.id.as_bytes())
            .collect();
        prop_assert_eq!(ids_of(&index.named(&q_name)), expected_named);

        let expected_value: BTreeSet<[u8; 32]> = claims
            .iter()
            .filter(|c| c.value.as_deref() == q_val_ref)
            .map(|c| *c.id.as_bytes())
            .collect();
        prop_assert_eq!(ids_of(&index.value(q_val_ref)), expected_value);

        let expected_vn: BTreeSet<[u8; 32]> = claims
            .iter()
            .filter(|c| c.value.as_deref() == q_val_ref && c.name == q_name)
            .map(|c| *c.id.as_bytes())
            .collect();
        prop_assert_eq!(ids_of(&index.value_name(q_val_ref, &q_name)), expected_vn);

        let expected_author: BTreeSet<[u8; 32]> = claims
            .iter()
            .filter(|c| c.author == q_auth)
            .map(|c| *c.id.as_bytes())
            .collect();
        prop_assert_eq!(ids_of(&index.author(&q_auth)), expected_author);

        let expected_an: BTreeSet<[u8; 32]> = claims
            .iter()
            .filter(|c| c.author == q_auth && c.name == q_name)
            .map(|c| *c.id.as_bytes())
            .collect();
        prop_assert_eq!(ids_of(&index.author_name(&q_auth, &q_name)), expected_an);

        let expected_anv: BTreeSet<[u8; 32]> = claims
            .iter()
            .filter(|c| c.author == q_auth && c.name == q_name && c.value.as_deref() == q_val_ref)
            .map(|c| *c.id.as_bytes())
            .collect();
        prop_assert_eq!(
            ids_of(&index.author_name_value(&q_auth, &q_name, q_val_ref)),
            expected_anv
        );
    }

    #[test]
    fn bare_tag_none_never_collides_with_empty_string_or_nul_value(
        subj_bytes in any::<[u8; 32]>(),
        auth_bytes in any::<[u8; 32]>(),
        name in "[a-z]{1,12}",
    ) {
        let subject = Hash::from_bytes(subj_bytes);
        let claims = [
            Claim {
                id: Hash::from_bytes([1u8; 32]),
                author: auth_bytes,
                subject,
                name: name.clone(),
                value: None,
                scope: TagScope::Shared,
            },
            Claim {
                id: Hash::from_bytes([2u8; 32]),
                author: auth_bytes,
                subject,
                name: name.clone(),
                value: Some(String::new()),
                scope: TagScope::Shared,
            },
            Claim {
                id: Hash::from_bytes([3u8; 32]),
                author: auth_bytes,
                subject,
                name: name.clone(),
                value: Some("\0".to_owned()),
                scope: TagScope::Shared,
            },
        ];
        let index = TagIndex::new(&claims);
        prop_assert_eq!(ids_of(&index.value(None)), BTreeSet::from([[1u8; 32]]));
        prop_assert_eq!(ids_of(&index.value(Some(""))), BTreeSet::from([[2u8; 32]]));
        prop_assert_eq!(ids_of(&index.value(Some("\0"))), BTreeSet::from([[3u8; 32]]));
    }
}
