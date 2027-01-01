//! Pass-5 Batch 23 (`005026`) property-based tests for `id_store::tag_index` (`Refs #1793`).
//!
//! Producer-complete and statically audited (`compiled_by_producer: false`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeSet;

use id_store::tag_claims::{Claim, TagScope};
use id_store::tag_index::{Entry, TagIndex};
use p2panda_core::Hash;
use proptest::prelude::*;

fn proptest_cfg(default_cases: u32) -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|raw| raw.parse::<u32>().ok())
        .filter(|&count| count > 0)
        .unwrap_or(default_cases);
    ProptestConfig::with_cases(cases)
}

fn arb_scope() -> impl Strategy<Value = TagScope> {
    prop_oneof![Just(TagScope::Shared), Just(TagScope::Local)]
}

fn arb_claim_spec() -> impl Strategy<Value = (u8, u8, String, Option<String>, TagScope)> {
    (
        0u8..4,
        0u8..4,
        prop_oneof![
            Just("city".to_owned()),
            Just("cityx".to_owned()),
            Just("a".to_owned()),
            Just("a\0b".to_owned()),
            Just("tag".to_owned()),
        ],
        prop_oneof![
            Just(None),
            Just(Some(String::new())),
            Just(Some("v1".to_owned())),
            Just(Some("v1\0extra".to_owned())),
            Just(Some("Seattle".to_owned())),
        ],
        arb_scope(),
    )
}

fn ids_of(entries: &[Entry]) -> BTreeSet<[u8; 32]> {
    entries.iter().map(|e| *e.claim.as_bytes()).collect()
}

proptest! {
    #![proptest_config(proptest_cfg(64))]

    #[test]
    fn prop_alpha_omega_and_author_queries_match_linear_oracle(
        specs in proptest::collection::vec(arb_claim_spec(), 0..=24),
        q_subject in 0u8..5,
        q_author in 0u8..5,
        q_name in prop_oneof![
            Just("city".to_owned()),
            Just("a".to_owned()),
            Just("a\0b".to_owned()),
            Just("missing".to_owned()),
        ],
        q_value in prop_oneof![
            Just(None),
            Just(Some(String::new())),
            Just(Some("v1".to_owned())),
            Just(Some("v1\0extra".to_owned())),
        ],
    ) {
        let claims: Vec<Claim> = specs
            .into_iter()
            .enumerate()
            .map(|(idx, (author_b, subj_b, name, value, scope))| {
                let mut id_bytes = [0u8; 32];
                let idx_bytes = (idx as u64 + 1).to_le_bytes();
                id_bytes[..8].copy_from_slice(&idx_bytes);
                Claim {
                    id: Hash::from_bytes(id_bytes),
                    author: [author_b; 32],
                    subject: Hash::from_bytes([subj_b; 32]),
                    name,
                    value,
                    scope,
                }
            })
            .collect();

        let index = TagIndex::new(&claims);
        prop_assert_eq!(index.len(), claims.len());
        prop_assert_eq!(index.is_empty(), claims.is_empty());

        let subj_hash = Hash::from_bytes([q_subject; 32]);
        let auth_key = [q_author; 32];
        let val_ref = q_value.as_deref();

        // Alpha queries
        let exp_subj: BTreeSet<[u8; 32]> = claims
            .iter()
            .filter(|c| c.subject == subj_hash)
            .map(|c| *c.id.as_bytes())
            .collect();
        prop_assert_eq!(ids_of(&index.subject(&subj_hash)), exp_subj);

        let exp_subj_name: BTreeSet<[u8; 32]> = claims
            .iter()
            .filter(|c| c.subject == subj_hash && c.name == q_name)
            .map(|c| *c.id.as_bytes())
            .collect();
        prop_assert_eq!(ids_of(&index.subject_name(&subj_hash, &q_name)), exp_subj_name);

        let exp_subj_name_val: BTreeSet<[u8; 32]> = claims
            .iter()
            .filter(|c| c.subject == subj_hash && c.name == q_name && c.value.as_deref() == val_ref)
            .map(|c| *c.id.as_bytes())
            .collect();
        prop_assert_eq!(
            ids_of(&index.subject_name_value(&subj_hash, &q_name, val_ref)),
            exp_subj_name_val
        );

        // Omega queries
        let exp_named: BTreeSet<[u8; 32]> = claims
            .iter()
            .filter(|c| c.name == q_name)
            .map(|c| *c.id.as_bytes())
            .collect();
        prop_assert_eq!(ids_of(&index.named(&q_name)), exp_named);

        let exp_val: BTreeSet<[u8; 32]> = claims
            .iter()
            .filter(|c| c.value.as_deref() == val_ref)
            .map(|c| *c.id.as_bytes())
            .collect();
        prop_assert_eq!(ids_of(&index.value(val_ref)), exp_val);

        let exp_val_name: BTreeSet<[u8; 32]> = claims
            .iter()
            .filter(|c| c.value.as_deref() == val_ref && c.name == q_name)
            .map(|c| *c.id.as_bytes())
            .collect();
        prop_assert_eq!(ids_of(&index.value_name(val_ref, &q_name)), exp_val_name);

        let exp_val_name_subj: BTreeSet<[u8; 32]> = claims
            .iter()
            .filter(|c| c.value.as_deref() == val_ref && c.name == q_name && c.subject == subj_hash)
            .map(|c| *c.id.as_bytes())
            .collect();
        prop_assert_eq!(
            ids_of(&index.value_name_subject(val_ref, &q_name, &subj_hash)),
            exp_val_name_subj
        );

        // Author queries
        let exp_auth: BTreeSet<[u8; 32]> = claims
            .iter()
            .filter(|c| c.author == auth_key)
            .map(|c| *c.id.as_bytes())
            .collect();
        prop_assert_eq!(ids_of(&index.author(&auth_key)), exp_auth);

        let exp_auth_name: BTreeSet<[u8; 32]> = claims
            .iter()
            .filter(|c| c.author == auth_key && c.name == q_name)
            .map(|c| *c.id.as_bytes())
            .collect();
        prop_assert_eq!(ids_of(&index.author_name(&auth_key, &q_name)), exp_auth_name);

        let exp_auth_name_val: BTreeSet<[u8; 32]> = claims
            .iter()
            .filter(|c| c.author == auth_key && c.name == q_name && c.value.as_deref() == val_ref)
            .map(|c| *c.id.as_bytes())
            .collect();
        prop_assert_eq!(
            ids_of(&index.author_name_value(&auth_key, &q_name, val_ref)),
            exp_auth_name_val
        );
    }

    #[test]
    fn prop_bare_tag_none_disjoint_from_empty_string_value(
        subj_b in any::<[u8; 32]>(),
        auth_b in any::<[u8; 32]>(),
        name in "[a-z0-9_-]{1,16}",
    ) {
        let subject = Hash::from_bytes(subj_b);
        let c_bare = Claim {
            id: Hash::from_bytes([1u8; 32]),
            author: auth_b,
            subject,
            name: name.clone(),
            value: None,
            scope: TagScope::Shared,
        };
        let c_empty = Claim {
            id: Hash::from_bytes([2u8; 32]),
            author: auth_b,
            subject,
            name: name.clone(),
            value: Some(String::new()),
            scope: TagScope::Local,
        };

        let index = TagIndex::new(&[c_bare, c_empty]);
        prop_assert_eq!(index.len(), 2);

        let bare_res = index.subject_name_value(&subject, &name, None);
        prop_assert_eq!(bare_res.len(), 1);
        prop_assert_eq!(&bare_res[0].value, &None);
        prop_assert_eq!(bare_res[0].scope, TagScope::Shared);

        let empty_res = index.subject_name_value(&subject, &name, Some(""));
        prop_assert_eq!(empty_res.len(), 1);
        prop_assert_eq!(empty_res[0].value.as_deref(), Some(""));
        prop_assert_eq!(empty_res[0].scope, TagScope::Local);

        prop_assert_eq!(index.value(None).len(), 1);
        prop_assert_eq!(index.value(Some("")).len(), 1);
        prop_assert_eq!(index.author_name_value(&auth_b, &name, None).len(), 1);
        prop_assert_eq!(index.author_name_value(&auth_b, &name, Some("")).len(), 1);
    }
}
