#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for [`id_store::tag_claims`] (audit run `013441`, Refs #4405, #20785).

use std::collections::{HashMap, HashSet};

use id_store::tag_claims::{
    Applied, CLEAR_KIND, LocalClaim, MAX_CLEAR_CLAIMS, MAX_NAME_BYTES, MAX_VALUE_BYTES, SET_KIND,
    TagError, TagOp, TagScope, check_op, compacted_claims, is_tag_kind, live_claims,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash_of(tag: u8) -> Hash {
    Hash::from_bytes([tag; 32])
}

fn author_of(tag: u8) -> [u8; 32] {
    [tag; 32]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_live_and_compacted_claims_agree_on_dags_cycles_and_repeats(
        raw_events in prop::collection::vec(
            (
                1u8..12u8,
                1u8..4u8,
                any::<bool>(),
                prop::collection::vec(1u8..12u8, 0..4),
                prop::collection::vec(1u8..12u8, 0..4),
            ),
            1..20,
        )
    ) {
        let mut applied = Vec::new();
        let mut parents: HashMap<Hash, Vec<Hash>> = HashMap::new();

        for (id_byte, author_byte, is_set, target_bytes, parent_bytes) in raw_events {
            let id = hash_of(id_byte);
            let op = if is_set {
                TagOp::Set {
                    subject: hash_of(100),
                    name: format!("tag-{id_byte}"),
                    value: Some(format!("v-{author_byte}")),
                }
            } else {
                let claims: Vec<Hash> = target_bytes.into_iter().map(hash_of).collect();
                TagOp::Clear { claims }
            };
            applied.push(Applied {
                id,
                author: author_of(author_byte),
                op,
            });
            parents.insert(id, parent_bytes.into_iter().map(hash_of).collect());
        }

        let reference = live_claims(&applied, &parents);
        let compacted = compacted_claims(&applied, &parents);
        prop_assert_eq!(&compacted, &reference);

        // Output is sorted by claim ID, unique, and always TagScope::Shared.
        let mut seen = HashSet::new();
        for claim in &compacted {
            prop_assert_eq!(claim.scope, TagScope::Shared);
            prop_assert!(seen.insert(claim.id));
        }
        for pair in compacted.windows(2) {
            prop_assert!(pair[0].id.as_bytes() < pair[1].id.as_bytes());
        }
    }

    #[test]
    fn prop_check_op_enforces_lengths_uniqueness_nfc_and_kind(
        name_len in 1usize..=MAX_NAME_BYTES,
        val_len in 0usize..=MAX_VALUE_BYTES,
        clear_count in 1usize..=16usize,
        bad_kind in "[a-z]{3,12}",
    ) {
        prop_assume!(bad_kind != SET_KIND && bad_kind != CLEAR_KIND);
        prop_assert!(is_tag_kind(SET_KIND));
        prop_assert!(is_tag_kind(CLEAR_KIND));
        prop_assert!(!is_tag_kind(&bad_kind));

        let valid_name = "a".repeat(name_len);
        let valid_val = "b".repeat(val_len);
        let valid_set = TagOp::Set {
            subject: hash_of(1),
            name: valid_name.clone(),
            value: Some(valid_val),
        };
        prop_assert_eq!(check_op(SET_KIND, &valid_set), Ok(()));

        // Empty name and oversized name/value are rejected.
        let empty_name = TagOp::Set {
            subject: hash_of(1),
            name: String::new(),
            value: None,
        };
        prop_assert!(matches!(check_op(SET_KIND, &empty_name), Err(TagError::Field(_))));

        let over_name = TagOp::Set {
            subject: hash_of(1),
            name: "x".repeat(MAX_NAME_BYTES + 1),
            value: None,
        };
        prop_assert!(matches!(check_op(SET_KIND, &over_name), Err(TagError::Field(_))));

        let over_val = TagOp::Set {
            subject: hash_of(1),
            name: valid_name,
            value: Some("y".repeat(MAX_VALUE_BYTES + 1)),
        };
        prop_assert!(matches!(check_op(SET_KIND, &over_val), Err(TagError::Field(_))));

        // Non-NFC name is rejected.
        let nfd_set = TagOp::Set {
            subject: hash_of(1),
            name: "e\u{0301}".to_owned(),
            value: None,
        };
        prop_assert!(matches!(check_op(SET_KIND, &nfd_set), Err(TagError::Field(_))));

        // Clear uniqueness, non-empty, and max-count rules.
        let unique_claims: Vec<Hash> = (0..clear_count)
            .map(|i| {
                let mut b = [0u8; 32];
                b[..8].copy_from_slice(&(i as u64).to_be_bytes());
                Hash::from_bytes(b)
            })
            .collect();
        let valid_clear = TagOp::Clear {
            claims: unique_claims.clone(),
        };
        prop_assert_eq!(check_op(CLEAR_KIND, &valid_clear), Ok(()));

        let empty_clear = TagOp::Clear { claims: Vec::new() };
        prop_assert!(matches!(check_op(CLEAR_KIND, &empty_clear), Err(TagError::Field(_))));

        let mut dup_claims = unique_claims;
        dup_claims.push(dup_claims[0]);
        prop_assert!(matches!(
            check_op(CLEAR_KIND, &TagOp::Clear { claims: dup_claims }),
            Err(TagError::Field(_))
        ), "expected Field error for duplicate clear claims");

        let too_many: Vec<Hash> = (0..=MAX_CLEAR_CLAIMS)
            .map(|i| {
                let mut b = [0u8; 32];
                b[..8].copy_from_slice(&(i as u64).to_be_bytes());
                Hash::from_bytes(b)
            })
            .collect();
        prop_assert!(matches!(
            check_op(CLEAR_KIND, &TagOp::Clear { claims: too_many }),
            Err(TagError::Field(_))
        ), "expected Field error for too many clear claims");

        // Kind mismatches.
        prop_assert!(matches!(
            check_op(CLEAR_KIND, &valid_set),
            Err(TagError::KindMismatch { .. })
        ), "expected KindMismatch for set op under clear kind");
        prop_assert!(matches!(
            check_op(SET_KIND, &valid_clear),
            Err(TagError::KindMismatch { .. })
        ), "expected KindMismatch for clear op under set kind");
        prop_assert!(matches!(
            check_op(&bad_kind, &valid_set),
            Err(TagError::KindMismatch { .. })
        ), "expected KindMismatch for unknown kind");
    }

    #[test]
    fn prop_local_claim_id_is_deterministic_and_length_prefixed(
        author_b in any::<u8>(),
        subj_b in any::<u8>(),
        prefix in "[a-z]{1,6}",
        mid in "[a-z]{1,6}",
        suffix in "[a-z]{1,6}",
    ) {
        let author = author_of(author_b);
        let subject = hash_of(subj_b);

        let name1 = prefix.clone();
        let val1 = format!("{mid}{suffix}");
        let name2 = format!("{prefix}{mid}");
        let val2 = suffix;

        let id1 = LocalClaim::id_for(&author, &subject, &name1, Some(&val1));
        let id1_again = LocalClaim::id_for(&author, &subject, &name1, Some(&val1));
        let id2 = LocalClaim::id_for(&author, &subject, &name2, Some(&val2));
        prop_assert_eq!(id1, id1_again);
        prop_assert_ne!(id1, id2);

        let id_none = LocalClaim::id_for(&author, &subject, &name1, None);
        let id_empty = LocalClaim::id_for(&author, &subject, &name1, Some(""));
        prop_assert_ne!(id_none, id_empty);

        let local = LocalClaim {
            id: id1,
            author,
            subject,
            name: name1.clone(),
            value: Some(val1.clone()),
        };
        let claim = local.as_claim();
        prop_assert_eq!(claim.id, id1);
        prop_assert_eq!(claim.scope, TagScope::Local);
        prop_assert_eq!(claim.name, name1);
        prop_assert_eq!(claim.value, Some(val1));
    }

    #[test]
    fn prop_tag_scope_parse_roundtrip_and_rejection(
        bad_token in "[a-z]{1,12}",
    ) {
        prop_assert_eq!(TagScope::parse(TagScope::Shared.as_str()), Ok(TagScope::Shared));
        prop_assert_eq!(TagScope::parse("SHARED"), Ok(TagScope::Shared));
        prop_assert_eq!(TagScope::parse(TagScope::Local.as_str()), Ok(TagScope::Local));
        prop_assert_eq!(TagScope::parse("LoCaL"), Ok(TagScope::Local));

        let lower = bad_token.to_ascii_lowercase();
        if lower != "shared" && lower != "local" {
            prop_assert!(matches!(TagScope::parse(&bad_token), Err(TagError::Field(_))));
        }
    }
}
