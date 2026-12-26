//! Property-based audit tests for `id_store::tag_index` (slice 094116).
//!
//! Validates exact oracle equivalence across all 10 `TagIndex` query methods,
//! input-order permutation invariance, cross-index alpha/omega/author consistency,
//! and tuple-encoding prefix isolation under embedded NUL bytes and bare (`None`)
//! vs empty-string (`Some("")`) tag values.
//!
//! Refs #800, #1793, #4405, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeSet;

use id_core::waiting::AuthorKey;
use id_store::tag_claims::{Claim, TagScope};
use id_store::tag_index::{Entry, TagIndex};
use p2panda_core::Hash;
use proptest::prelude::*;

fn arb_tag_str() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        Just("a".to_owned()),
        Just("ab".to_owned()),
        Just("a\0b".to_owned()),
        Just("a\0".to_owned()),
        Just("\0".to_owned()),
        Just("status".to_owned()),
        Just("status\x01".to_owned()),
        "[a-c0-2]{0,4}".prop_map(|s| s),
    ]
}

fn arb_claims() -> impl Strategy<Value = Vec<Claim>> {
    prop::collection::vec(
        (
            0u8..=4u8,
            0u8..=4u8,
            arb_tag_str(),
            prop::option::of(arb_tag_str()),
            any::<bool>(),
        ),
        0..=24,
    )
    .prop_map(|items| {
        items
            .into_iter()
            .enumerate()
            .map(|(idx, (subj, auth, name, value, is_local))| {
                let mut id_bytes = [0u8; 32];
                id_bytes[..8].copy_from_slice(&(idx as u64).to_le_bytes());
                let author: AuthorKey = [auth; 32];
                Claim {
                    id: Hash::from_bytes(id_bytes),
                    author,
                    subject: Hash::from_bytes([subj; 32]),
                    name,
                    value,
                    scope: if is_local {
                        TagScope::Local
                    } else {
                        TagScope::Shared
                    },
                }
            })
            .collect()
    })
}

fn claim_ids(entries: &[Entry]) -> BTreeSet<Hash> {
    entries.iter().map(|e| e.claim).collect()
}

proptest! {
    #[test]
    fn all_ten_query_methods_match_oracle_filter_and_are_permutation_invariant(
        claims in arb_claims(),
        q_subj in 0u8..=4u8,
        q_auth in 0u8..=4u8,
        q_name in arb_tag_str(),
        q_val in prop::option::of(arb_tag_str()),
    ) {
        let index = TagIndex::new(&claims);
        let mut reversed = claims.clone();
        reversed.reverse();
        let rev_index = TagIndex::new(&reversed);

        prop_assert_eq!(index.len(), claims.len());
        prop_assert_eq!(index.is_empty(), claims.is_empty());
        prop_assert_eq!(&index, &rev_index);

        let subject = Hash::from_bytes([q_subj; 32]);
        let author: AuthorKey = [q_auth; 32];
        let val_ref = q_val.as_deref();

        let expect_ids = |pred: &dyn Fn(&Claim) -> bool| -> BTreeSet<Hash> {
            claims.iter().filter(|c| pred(c)).map(|c| c.id).collect()
        };

        prop_assert_eq!(
            claim_ids(&index.subject(&subject)),
            expect_ids(&|c| c.subject == subject)
        );
        prop_assert_eq!(
            claim_ids(&index.subject_name(&subject, &q_name)),
            expect_ids(&|c| c.subject == subject && c.name == q_name)
        );
        prop_assert_eq!(
            claim_ids(&index.subject_name_value(&subject, &q_name, val_ref)),
            expect_ids(&|c| c.subject == subject && c.name == q_name && c.value.as_deref() == val_ref)
        );
        prop_assert_eq!(
            claim_ids(&index.named(&q_name)),
            expect_ids(&|c| c.name == q_name)
        );
        prop_assert_eq!(
            claim_ids(&index.value(val_ref)),
            expect_ids(&|c| c.value.as_deref() == val_ref)
        );
        prop_assert_eq!(
            claim_ids(&index.value_name(val_ref, &q_name)),
            expect_ids(&|c| c.value.as_deref() == val_ref && c.name == q_name)
        );
        prop_assert_eq!(
            claim_ids(&index.value_name_subject(val_ref, &q_name, &subject)),
            expect_ids(&|c| c.value.as_deref() == val_ref && c.name == q_name && c.subject == subject)
        );
        prop_assert_eq!(
            claim_ids(&index.author(&author)),
            expect_ids(&|c| c.author == author)
        );
        prop_assert_eq!(
            claim_ids(&index.author_name(&author, &q_name)),
            expect_ids(&|c| c.author == author && c.name == q_name)
        );
        prop_assert_eq!(
            claim_ids(&index.author_name_value(&author, &q_name, val_ref)),
            expect_ids(&|c| c.author == author && c.name == q_name && c.value.as_deref() == val_ref)
        );

        // Alpha and Omega point queries must agree on claim set.
        prop_assert_eq!(
            claim_ids(&index.subject_name_value(&subject, &q_name, val_ref)),
            claim_ids(&index.value_name_subject(val_ref, &q_name, &subject))
        );
    }

    #[test]
    fn bare_none_value_never_collides_with_empty_or_nul_string_values(
        subject_byte in any::<u8>(),
        author_byte in any::<u8>(),
        base_name in "[a-z]{1,4}",
    ) {
        let subject = Hash::from_bytes([subject_byte; 32]);
        let author: AuthorKey = [author_byte; 32];
        let nul_name = format!("{base_name}\0tail");
        let claims = vec![
            Claim {
                id: Hash::from_bytes([1; 32]),
                author,
                subject,
                name: base_name.clone(),
                value: None,
                scope: TagScope::Shared,
            },
            Claim {
                id: Hash::from_bytes([2; 32]),
                author,
                subject,
                name: base_name.clone(),
                value: Some(String::new()),
                scope: TagScope::Local,
            },
            Claim {
                id: Hash::from_bytes([3; 32]),
                author,
                subject,
                name: base_name.clone(),
                value: Some("\0".to_owned()),
                scope: TagScope::Shared,
            },
            Claim {
                id: Hash::from_bytes([4; 32]),
                author,
                subject,
                name: nul_name.clone(),
                value: None,
                scope: TagScope::Local,
            },
        ];

        let index = TagIndex::new(&claims);
        prop_assert_eq!(index.len(), 4);

        // Bare tag vs Some("") vs Some("\0") must be strictly disjoint.
        let bare = index.subject_name_value(&subject, &base_name, None);
        prop_assert_eq!(bare.len(), 1);
        prop_assert_eq!(bare[0].claim, Hash::from_bytes([1; 32]));
        prop_assert_eq!(bare[0].scope, TagScope::Shared);

        let empty = index.subject_name_value(&subject, &base_name, Some(""));
        prop_assert_eq!(empty.len(), 1);
        prop_assert_eq!(empty[0].claim, Hash::from_bytes([2; 32]));
        prop_assert_eq!(empty[0].scope, TagScope::Local);

        let nul_val = index.subject_name_value(&subject, &base_name, Some("\0"));
        prop_assert_eq!(nul_val.len(), 1);
        prop_assert_eq!(nul_val[0].claim, Hash::from_bytes([3; 32]));

        // Prefix scan on base_name must never bleed into "{base_name}\0tail".
        let by_base = index.subject_name(&subject, &base_name);
        prop_assert_eq!(by_base.len(), 3);
        let by_nul_name = index.subject_name(&subject, &nul_name);
        prop_assert_eq!(by_nul_name.len(), 1);
        prop_assert_eq!(by_nul_name[0].claim, Hash::from_bytes([4; 32]));
    }
}
