#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based audit tests for `id_store::tag_claims` (run 073204).
//!
//! Covers `LocalClaim::id_for` length-prefixed domain separation, `check_op` and
//! `check_text` boundary/NFC enforcement, `causal_past` reflexivity/monotonicity,
//! and exact equivalence between `live_claims` and `compacted_claims` over random
//! DAGs, cyclic graphs (#6709), and duplicate event IDs (#4359).
//!
//! Refs #6709, #4359, #20785.

use std::collections::{HashMap, HashSet};

use id_store::tag_claims::{
    Applied, CLEAR_KIND, LocalClaim, MAX_CLEAR_CLAIMS, MAX_NAME_BYTES, MAX_VALUE_BYTES, SET_KIND,
    TagError, TagOp, TagScope, causal_past, check_op, check_text, compacted_claims, is_tag_kind,
    live_claims,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash_from_u16(n: u16) -> Hash {
    let mut bytes = [0u8; 32];
    bytes[30..32].copy_from_slice(&n.to_be_bytes());
    Hash::from_bytes(bytes)
}

proptest! {
    #[test]
    fn prop_local_claim_id_domain_separation_and_as_claim(
        author in any::<[u8; 32]>(),
        subject_bytes in any::<[u8; 32]>(),
        prefix in "[a-z]{1,8}",
        mid in "[a-z]{1,8}",
        suffix in "[a-z]{1,8}",
    ) {
        let subject = Hash::from_bytes(subject_bytes);
        let name1 = prefix.clone();
        let val1 = format!("{mid}{suffix}");
        let name2 = format!("{prefix}{mid}");
        let val2 = suffix;

        let id1 = LocalClaim::id_for(&author, &subject, &name1, Some(&val1));
        let id2 = LocalClaim::id_for(&author, &subject, &name2, Some(&val2));
        prop_assert_ne!(id1, id2);
        prop_assert_eq!(id1, LocalClaim::id_for(&author, &subject, &name1, Some(&val1)));

        // Some("") must differ from None.
        let id_empty = LocalClaim::id_for(&author, &subject, &name1, Some(""));
        let id_none = LocalClaim::id_for(&author, &subject, &name1, None);
        prop_assert_ne!(id_empty, id_none);

        let local = LocalClaim {
            id: id1,
            author,
            subject,
            name: name1.clone(),
            value: Some(val1.clone()),
        };
        let as_claim = local.as_claim();
        prop_assert_eq!(as_claim.id, id1);
        prop_assert_eq!(as_claim.author, author);
        prop_assert_eq!(as_claim.subject, subject);
        prop_assert_eq!(as_claim.name, name1);
        prop_assert_eq!(as_claim.value, Some(val1));
        prop_assert_eq!(as_claim.scope, TagScope::Local);
    }

    #[test]
    fn prop_check_op_and_check_text_boundaries(
        name_len in 1usize..=MAX_NAME_BYTES,
        val_len in 0usize..=MAX_VALUE_BYTES,
        clear_count in 1usize..=16,
        bad_kind in "[a-z]{1,10}",
    ) {
        prop_assert!(is_tag_kind(SET_KIND));
        prop_assert!(is_tag_kind(CLEAR_KIND));

        let name = "a".repeat(name_len);
        let value = "b".repeat(val_len);
        let set_op = TagOp::Set {
            subject: hash_from_u16(1),
            name: name.clone(),
            value: Some(value.clone()),
        };
        prop_assert!(check_op(SET_KIND, &set_op).is_ok());

        // Empty name and oversized name/value rejected.
        let empty_name = TagOp::Set {
            subject: hash_from_u16(1),
            name: String::new(),
            value: None,
        };
        prop_assert!(matches!(check_op(SET_KIND, &empty_name), Err(TagError::Field(_))));

        let too_long_name = "a".repeat(MAX_NAME_BYTES + 1);
        prop_assert!(matches!(
            check_text("name", &too_long_name, 1, MAX_NAME_BYTES),
            Err(TagError::Field(_))
        ));

        let too_long_val = "b".repeat(MAX_VALUE_BYTES + 1);
        prop_assert!(matches!(
            check_text("value", &too_long_val, 0, MAX_VALUE_BYTES),
            Err(TagError::Field(_))
        ));

        // Non-NFC (NFD e + combining acute) rejected.
        let matched = matches!(
            check_text("name", "e\u{0301}", 1, MAX_NAME_BYTES),
            Err(TagError::Field(_))
        );
        prop_assert!(matched);

        // Clear validation: unique 1..=MAX_CLEAR_CLAIMS succeeds; empty, duplicate, or >MAX fails.
        let claims: Vec<Hash> = (0..clear_count)
            .map(|i| hash_from_u16(u16::try_from(i).unwrap_or(0)))
            .collect();
        let matched = check_op(CLEAR_KIND, &TagOp::Clear { claims: claims.clone() }).is_ok();
        prop_assert!(matched);
        let matched = matches!(
            check_op(CLEAR_KIND, &TagOp::Clear { claims: Vec::new() }),
            Err(TagError::Field(_))
        );
        prop_assert!(matched);
        let mut dup = claims;
        dup.push(hash_from_u16(0));
        let matched = matches!(
            check_op(CLEAR_KIND, &TagOp::Clear { claims: dup }),
            Err(TagError::Field(_))
        );
        prop_assert!(matched);
        let over_max: Vec<Hash> = (0..=MAX_CLEAR_CLAIMS)
            .map(|i| hash_from_u16(u16::try_from(i).unwrap_or(0)))
            .collect();
        let matched = matches!(
            check_op(CLEAR_KIND, &TagOp::Clear { claims: over_max }),
            Err(TagError::Field(_))
        );
        prop_assert!(matched);

        // Kind mismatches.
        let matched = matches!(
            check_op(CLEAR_KIND, &set_op),
            Err(TagError::KindMismatch { .. })
        );
        prop_assert!(matched);
        if !is_tag_kind(&bad_kind) {
            let matched = matches!(
                check_op(&bad_kind, &set_op),
                Err(TagError::KindMismatch { .. })
            );
            prop_assert!(matched);
        }
    }

    #[test]
    fn prop_live_and_compacted_claims_agree_on_random_dags(
        node_count in 1usize..14,
        is_clear_flags in prop::collection::vec(any::<bool>(), 14),
        edge_mask in prop::collection::vec(any::<u16>(), 14),
        target_mask in prop::collection::vec(any::<u16>(), 14),
    ) {
        let mut applied = Vec::with_capacity(node_count);
        let mut parents: HashMap<Hash, Vec<Hash>> = HashMap::new();

        for i in 0..node_count {
            let id = hash_from_u16(u16::try_from(i + 1).unwrap());
            // DAG edges only point to strictly smaller indices.
            let mut ps = Vec::new();
            for j in 0..i {
                if (edge_mask[i] & (1u16 << j)) != 0 {
                    ps.push(hash_from_u16(u16::try_from(j + 1).unwrap()));
                }
            }
            parents.insert(id, ps);

            let op = if is_clear_flags[i] {
                let mut claims = Vec::new();
                for j in 0..node_count {
                    if (target_mask[i] & (1u16 << j)) != 0 {
                        claims.push(hash_from_u16(u16::try_from(j + 1).unwrap()));
                    }
                }
                TagOp::Clear { claims }
            } else {
                TagOp::Set {
                    subject: hash_from_u16(999),
                    name: format!("k{i}"),
                    value: Some(format!("v{i}")),
                }
            };
            applied.push(Applied {
                id,
                author: [u8::try_from(i).unwrap_or(0); 32],
                op,
            });
        }

        let expected = live_claims(&applied, &parents);
        let actual = compacted_claims(&applied, &parents);
        prop_assert_eq!(&actual, &expected);

        // Strictly sorted by claim ID bytes and all Shared scope.
        for w in actual.windows(2) {
            prop_assert!(w[0].id.as_bytes() < w[1].id.as_bytes());
        }
        for c in &actual {
            prop_assert_eq!(c.scope, TagScope::Shared);
        }
    }

    #[test]
    fn prop_live_and_compacted_agree_on_cycles_and_duplicate_ids(
        node_count in 2usize..8,
        raw_edges in prop::collection::vec((0usize..8, 0usize..8), 1..16),
        duplicate_idx in 0usize..8,
    ) {
        let mut applied = Vec::new();
        let mut parents: HashMap<Hash, Vec<Hash>> = HashMap::new();

        for i in 0..node_count {
            let id = hash_from_u16(u16::try_from(i + 1).unwrap());
            let op = if i % 2 == 0 {
                TagOp::Set {
                    subject: hash_from_u16(500),
                    name: format!("tag{i}"),
                    value: None,
                }
            } else {
                TagOp::Clear {
                    claims: vec![hash_from_u16(u16::try_from(i).unwrap())],
                }
            };
            applied.push(Applied {
                id,
                author: [u8::try_from(i).unwrap_or(0); 32],
                op,
            });
        }

        // Duplicate an event ID with a new Set operation to test last-entry-wins (#4359).
        let dup_slot = duplicate_idx % node_count;
        let dup_id = hash_from_u16(u16::try_from(dup_slot + 1).unwrap());
        applied.push(Applied {
            id: dup_id,
            author: [0xEE; 32],
            op: TagOp::Set {
                subject: hash_from_u16(501),
                name: "override".to_owned(),
                value: Some("last".to_owned()),
            },
        });

        // Build potentially cyclic graph (#6709), including an explicit 2-cycle.
        parents.entry(hash_from_u16(1)).or_default().push(hash_from_u16(2));
        parents.entry(hash_from_u16(2)).or_default().push(hash_from_u16(1));
        for (u, v) in raw_edges {
            let a = hash_from_u16(u16::try_from((u % node_count) + 1).unwrap());
            let b = hash_from_u16(u16::try_from((v % node_count) + 1).unwrap());
            parents.entry(a).or_default().push(b);
        }

        let expected = live_claims(&applied, &parents);
        let actual = compacted_claims(&applied, &parents);
        prop_assert_eq!(actual, expected);
    }

    #[test]
    fn prop_causal_past_reflexive_and_monotonic(
        start_ids in prop::collection::vec(1u16..10, 0..4),
        edges in prop::collection::vec((1u16..10, 1u16..10), 0..12),
        extra_u in 1u16..10,
        extra_v in 1u16..10,
    ) {
        let starts: Vec<Hash> = start_ids.into_iter().map(hash_from_u16).collect();
        let mut parents: HashMap<Hash, Vec<Hash>> = HashMap::new();
        for (u, v) in edges {
            parents.entry(hash_from_u16(u)).or_default().push(hash_from_u16(v));
        }
        let past_before = causal_past(&starts, &parents);
        for s in &starts {
            prop_assert!(past_before.contains(s));
        }

        parents
            .entry(hash_from_u16(extra_u))
            .or_default()
            .push(hash_from_u16(extra_v));
        let past_after: HashSet<Hash> = causal_past(&starts, &parents);
        prop_assert!(past_before.is_subset(&past_after));
    }
}
