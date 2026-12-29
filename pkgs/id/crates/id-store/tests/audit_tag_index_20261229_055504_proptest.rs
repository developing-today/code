//! Property-based audit tests for `id_store::tag_index`.
//!
//! Validates oracle equivalence across all 10 query methods (with `TagScope`
//! preservation), permutation invariance of `TagIndex::new`, bare (`None`) vs.
//! empty-string (`Some("")`) value disjointness, embedded NUL-byte and prefix
//! isolation in tuple keys, α/Ω three-field lookup parity, and per-author
//! partitioning invariants.
//!
//! Refs #4405, #800, #1793.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeSet;

use id_store::tag_claims::{Claim, TagScope};
use id_store::tag_index::{Entry, TagIndex};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash_from_u8(b: u8) -> Hash {
    Hash::from_bytes([b; 32])
}

fn entry_from_claim(claim: &Claim) -> Entry {
    Entry {
        subject: claim.subject,
        author: claim.author,
        name: claim.name.clone(),
        value: claim.value.clone(),
        scope: claim.scope,
        claim: claim.id,
    }
}

fn claim_id_set(entries: &[Entry]) -> BTreeSet<[u8; 32]> {
    entries.iter().map(|e| *e.claim.as_bytes()).collect()
}

fn arb_scope() -> impl Strategy<Value = TagScope> {
    prop_oneof![Just(TagScope::Shared), Just(TagScope::Local)]
}

fn arb_value() -> impl Strategy<Value = Option<String>> {
    prop_oneof![
        Just(None),
        Just(Some(String::new())),
        "[a-z0-9_.-]{1,12}".prop_map(Some),
    ]
}

fn arb_unique_id_claims() -> impl Strategy<Value = Vec<Claim>> {
    prop::collection::vec(
        (
            0u8..=4u8,
            0u8..=4u8,
            "[a-z]{1,6}",
            arb_value(),
            arb_scope(),
        ),
        0..=24,
    )
    .prop_map(|rows| {
        rows.into_iter()
            .enumerate()
            .map(|(idx, (subj, auth, name, value, scope))| {
                let mut id_bytes = [0u8; 32];
                let idx_bytes = idx.to_be_bytes();
                let start = id_bytes.len() - idx_bytes.len();
                id_bytes[start..].copy_from_slice(&idx_bytes);
                Claim {
                    id: Hash::from_bytes(id_bytes),
                    author: [auth; 32],
                    subject: hash_from_u8(subj),
                    name,
                    value,
                    scope,
                }
            })
            .collect()
    })
}

proptest! {
    #[test]
    fn all_ten_query_methods_match_oracle_filter_and_preserve_scope(
        claims in arb_unique_id_claims(),
        q_subj in 0u8..=5u8,
        q_auth in 0u8..=5u8,
        q_name in "[a-z]{1,6}",
        q_val in arb_value(),
    ) {
        let index = TagIndex::new(&claims);
        prop_assert_eq!(index.len(), claims.len());
        prop_assert_eq!(index.is_empty(), claims.is_empty());

        let subj = hash_from_u8(q_subj);
        let auth = [q_auth; 32];
        let val_ref = q_val.as_deref();

        let expected_subject: Vec<Entry> = claims
            .iter()
            .filter(|c| c.subject == subj)
            .map(entry_from_claim)
            .collect();
        let got_subject = index.subject(&subj);
        prop_assert_eq!(got_subject.len(), expected_subject.len());
        prop_assert_eq!(claim_id_set(&got_subject), claim_id_set(&expected_subject));

        let expected_subject_name: Vec<Entry> = claims
            .iter()
            .filter(|c| c.subject == subj && c.name == q_name)
            .map(entry_from_claim)
            .collect();
        let got_subject_name = index.subject_name(&subj, &q_name);
        prop_assert_eq!(
            claim_id_set(&got_subject_name),
            claim_id_set(&expected_subject_name)
        );

        let expected_snv: Vec<Entry> = claims
            .iter()
            .filter(|c| c.subject == subj && c.name == q_name && c.value.as_deref() == val_ref)
            .map(entry_from_claim)
            .collect();
        let got_snv = index.subject_name_value(&subj, &q_name, val_ref);
        prop_assert_eq!(claim_id_set(&got_snv), claim_id_set(&expected_snv));

        let expected_named: Vec<Entry> = claims
            .iter()
            .filter(|c| c.name == q_name)
            .map(entry_from_claim)
            .collect();
        let got_named = index.named(&q_name);
        prop_assert_eq!(claim_id_set(&got_named), claim_id_set(&expected_named));

        let expected_value: Vec<Entry> = claims
            .iter()
            .filter(|c| c.value.as_deref() == val_ref)
            .map(entry_from_claim)
            .collect();
        let got_value = index.value(val_ref);
        prop_assert_eq!(claim_id_set(&got_value), claim_id_set(&expected_value));

        let expected_vn: Vec<Entry> = claims
            .iter()
            .filter(|c| c.value.as_deref() == val_ref && c.name == q_name)
            .map(entry_from_claim)
            .collect();
        let got_vn = index.value_name(val_ref, &q_name);
        prop_assert_eq!(claim_id_set(&got_vn), claim_id_set(&expected_vn));

        let expected_vns: Vec<Entry> = claims
            .iter()
            .filter(|c| c.value.as_deref() == val_ref && c.name == q_name && c.subject == subj)
            .map(entry_from_claim)
            .collect();
        let got_vns = index.value_name_subject(val_ref, &q_name, &subj);
        prop_assert_eq!(claim_id_set(&got_vns), claim_id_set(&expected_vns));

        let expected_author: Vec<Entry> = claims
            .iter()
            .filter(|c| c.author == auth)
            .map(entry_from_claim)
            .collect();
        let got_author = index.author(&auth);
        prop_assert_eq!(claim_id_set(&got_author), claim_id_set(&expected_author));

        let expected_an: Vec<Entry> = claims
            .iter()
            .filter(|c| c.author == auth && c.name == q_name)
            .map(entry_from_claim)
            .collect();
        let got_an = index.author_name(&auth, &q_name);
        prop_assert_eq!(claim_id_set(&got_an), claim_id_set(&expected_an));

        let expected_anv: Vec<Entry> = claims
            .iter()
            .filter(|c| c.author == auth && c.name == q_name && c.value.as_deref() == val_ref)
            .map(entry_from_claim)
            .collect();
        let got_anv = index.author_name_value(&auth, &q_name, val_ref);
        prop_assert_eq!(claim_id_set(&got_anv), claim_id_set(&expected_anv));

        // Verify scope and full entry fields are preserved verbatim.
        for entry in &got_subject {
            prop_assert!(expected_subject.contains(entry));
        }
        for entry in &got_author {
            prop_assert!(expected_author.contains(entry));
        }
    }

    #[test]
    fn index_equality_and_queries_are_permutation_invariant(
        claims in arb_unique_id_claims(),
        rot_seed in any::<usize>(),
    ) {
        let forward = TagIndex::new(&claims);

        let mut reversed = claims.clone();
        reversed.reverse();
        let rev_idx = TagIndex::new(&reversed);
        prop_assert_eq!(&forward, &rev_idx);

        let mut rotated = claims;
        if !rotated.is_empty() {
            let k = rot_seed % rotated.len();
            rotated.rotate_left(k);
        }
        let rot_idx = TagIndex::new(&rotated);
        prop_assert_eq!(&forward, &rot_idx);
    }

    #[test]
    fn bare_tag_none_is_disjoint_from_empty_string_value(
        subj_byte in any::<u8>(),
        auth_byte in any::<u8>(),
        name in "[a-z0-9_-]{1,16}",
        scope_bare in arb_scope(),
        scope_empty in arb_scope(),
    ) {
        let subj = hash_from_u8(subj_byte);
        let auth = [auth_byte; 32];
        let bare = Claim {
            id: hash_from_u8(1),
            author: auth,
            subject: subj,
            name: name.clone(),
            value: None,
            scope: scope_bare,
        };
        let empty = Claim {
            id: hash_from_u8(2),
            author: auth,
            subject: subj,
            name: name.clone(),
            value: Some(String::new()),
            scope: scope_empty,
        };

        let index = TagIndex::new(&[bare.clone(), empty.clone()]);
        prop_assert_eq!(index.len(), 2);

        prop_assert_eq!(
            index.subject_name_value(&subj, &name, None),
            vec![entry_from_claim(&bare)]
        );
        prop_assert_eq!(
            index.subject_name_value(&subj, &name, Some("")),
            vec![entry_from_claim(&empty)]
        );
        prop_assert_eq!(index.value(None), vec![entry_from_claim(&bare)]);
        prop_assert_eq!(index.value(Some("")), vec![entry_from_claim(&empty)]);
        prop_assert_eq!(
            index.value_name(None, &name),
            vec![entry_from_claim(&bare)]
        );
        prop_assert_eq!(
            index.value_name(Some(""), &name),
            vec![entry_from_claim(&empty)]
        );
        prop_assert_eq!(
            index.author_name_value(&auth, &name, None),
            vec![entry_from_claim(&bare)]
        );
        prop_assert_eq!(
            index.author_name_value(&auth, &name, Some("")),
            vec![entry_from_claim(&empty)]
        );
        prop_assert_eq!(index.subject_name(&subj, &name).len(), 2);
        prop_assert_eq!(index.author_name(&auth, &name).len(), 2);
    }

    #[test]
    fn embedded_nul_bytes_and_prefixes_never_collide_across_fields(
        prefix in "[a-z]{1,8}",
        tail in "[a-z]{1,8}",
    ) {
        let subj = hash_from_u8(10);
        let auth = [20u8; 32];
        let with_nul = format!("{prefix}\0{tail}");
        let extended = format!("{prefix}{tail}");

        let c_exact = Claim {
            id: hash_from_u8(1),
            author: auth,
            subject: subj,
            name: prefix.clone(),
            value: Some(prefix.clone()),
            scope: TagScope::Shared,
        };
        let c_nul = Claim {
            id: hash_from_u8(2),
            author: auth,
            subject: subj,
            name: with_nul.clone(),
            value: Some(with_nul.clone()),
            scope: TagScope::Local,
        };
        let c_ext = Claim {
            id: hash_from_u8(3),
            author: auth,
            subject: subj,
            name: extended.clone(),
            value: Some(extended.clone()),
            scope: TagScope::Shared,
        };

        let index = TagIndex::new(&[c_exact.clone(), c_nul.clone(), c_ext.clone()]);
        prop_assert_eq!(index.len(), 3);

        prop_assert_eq!(
            index.subject_name(&subj, &prefix),
            vec![entry_from_claim(&c_exact)]
        );
        prop_assert_eq!(
            index.subject_name(&subj, &with_nul),
            vec![entry_from_claim(&c_nul)]
        );
        prop_assert_eq!(
            index.subject_name(&subj, &extended),
            vec![entry_from_claim(&c_ext)]
        );
        prop_assert_eq!(
            index.value(Some(&prefix)),
            vec![entry_from_claim(&c_exact)]
        );
        prop_assert_eq!(
            index.value(Some(&with_nul)),
            vec![entry_from_claim(&c_nul)]
        );
        prop_assert_eq!(
            index.author_name(&auth, &prefix),
            vec![entry_from_claim(&c_exact)]
        );
        prop_assert_eq!(
            index.author_name(&auth, &with_nul),
            vec![entry_from_claim(&c_nul)]
        );
    }

    #[test]
    fn alpha_and_omega_three_field_lookups_agree_for_every_claim(
        claims in arb_unique_id_claims(),
    ) {
        let index = TagIndex::new(&claims);
        for claim in &claims {
            let from_alpha =
                index.subject_name_value(&claim.subject, &claim.name, claim.value.as_deref());
            let from_omega =
                index.value_name_subject(claim.value.as_deref(), &claim.name, &claim.subject);
            prop_assert_eq!(&from_alpha, &from_omega);
            prop_assert!(from_alpha.contains(&entry_from_claim(claim)));
        }
    }

    #[test]
    fn author_queries_partition_unique_id_index_and_isolate_absent_author(
        claims in arb_unique_id_claims(),
    ) {
        let index = TagIndex::new(&claims);
        let authors: BTreeSet<[u8; 32]> = claims.iter().map(|c| c.author).collect();

        let mut total = 0usize;
        for auth in &authors {
            let rows = index.author(auth);
            for row in &rows {
                prop_assert_eq!(row.author, *auth);
            }
            total += rows.len();
        }
        prop_assert_eq!(total, index.len());

        // arb_unique_id_claims uses author bytes 0..=4, so [255; 32] is always absent.
        prop_assert!(index.author(&[255u8; 32]).is_empty());
    }
}
