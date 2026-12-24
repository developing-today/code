//! Property-based invariants for [`id_store::chat_anchor`].
//!
//! Covers `PartSelector` / `PartAnchor` `encode_v1` / `parse_v1` round-trips
//! with special characters and NFC UTF-8, `MAX_IDENTIFIER_BYTES` and
//! `MAX_REGION_VALUE_BYTES` boundaries, arbitrary-input parser safety,
//! `ChatAnchor` serde round-trips and relation/kind guards, and
//! `AnchorProjection::tombstone` idempotence and preservation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::chat_anchor::{
    AnchorError, AnchorOp, AnchorProjection, AnchorRecord, AnchorRelation, CHAT_ANCHOR_KIND,
    ChatAnchor, LinkState, MAX_IDENTIFIER_BYTES, MAX_REGION_VALUE_BYTES, ObjectRef, PartAnchor,
    PartSelector, check_chat_anchor, is_chat_anchor_kind, project_anchors,
};
use p2panda_core::Hash;
use proptest::prelude::*;
use unicode_normalization::UnicodeNormalization;

fn arb_hash() -> impl Strategy<Value = Hash> {
    any::<[u8; 32]>().prop_map(Hash::from_bytes)
}

fn arb_object_ref() -> impl Strategy<Value = ObjectRef> {
    (arb_hash(), any::<[u8; 32]>()).prop_map(|(id, author)| ObjectRef::new(id, author))
}

fn arb_nfc_identifier() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![
            proptest::char::range('a', 'z'),
            proptest::char::range('A', 'Z'),
            proptest::char::range('0', '9'),
            Just('~'),
            Just('%'),
            Just(' '),
            Just('/'),
            Just('-'),
            Just('_'),
            Just('.'),
            Just('é'),
            Just('ü'),
            Just('日'),
        ],
        1..24,
    )
    .prop_map(|chars| {
        let s: String = chars.into_iter().collect::<String>().nfc().collect();
        let s = if s.len() > MAX_IDENTIFIER_BYTES {
            s.chars().take(16).collect()
        } else {
            s
        };
        // check_identifier rejects identifiers that begin or end with '~':
        // the v1 fragment grammar cannot represent edge tildes (#30164).
        // Interior tildes stay in the generated set.
        let trimmed = s.trim_matches('~');
        if trimmed.is_empty() {
            "a".to_owned()
        } else {
            trimmed.to_owned()
        }
    })
}

fn arb_base64url() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![
            proptest::char::range('a', 'z'),
            proptest::char::range('A', 'Z'),
            proptest::char::range('0', '9'),
            Just('-'),
            Just('_'),
        ],
        1..48,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

fn arb_part_selector() -> impl Strategy<Value = PartSelector> {
    prop_oneof![
        (arb_nfc_identifier(), 0u64..1_000_000, 1u64..1_000_000).prop_map(
            |(part_id, start, delta)| PartSelector::TextRange {
                part_id,
                start,
                end: start.saturating_add(delta).max(start.saturating_add(1)),
            }
        ),
        (arb_nfc_identifier(), arb_nfc_identifier())
            .prop_map(|(part_id, block_id)| PartSelector::Block { part_id, block_id }),
        (
            proptest::option::of(arb_nfc_identifier()),
            arb_nfc_identifier(),
            arb_base64url()
        )
            .prop_map(|(part_id, selector_type, value)| PartSelector::Region {
                part_id,
                selector_type,
                value,
            }),
    ]
}

fn arb_part_anchor() -> impl Strategy<Value = PartAnchor> {
    (arb_hash(), arb_part_selector()).prop_map(|(origin_revision_id, selector)| PartAnchor {
        origin_revision_id,
        selector,
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Every valid `PartSelector` and `PartAnchor` (including interior `~`,
    /// `%`, spaces, and multi-byte NFC UTF-8) round-trips losslessly through
    /// `encode_v1` / `parse_v1`, and canonical encodings never emit `%7E` or
    /// `%7e`. Identifiers with edge tildes are outside the representable set
    /// (#30164) and are not generated.
    #[test]
    fn part_selector_and_anchor_v1_roundtrip(
        anchor in arb_part_anchor(),
    ) {
        prop_assert!(anchor.check().is_ok());
        let encoded = anchor.encode_v1();
        prop_assert!(!encoded.contains("%7E") && !encoded.contains("%7e"));
        prop_assert!(encoded.starts_with("pa1~"));

        let parsed_anchor = PartAnchor::parse_v1(&encoded).unwrap();
        prop_assert_eq!(&parsed_anchor, &anchor);
        prop_assert_eq!(parsed_anchor.encode_v1(), encoded.clone());

        let (rev, sel) = PartSelector::parse_v1(&encoded).unwrap();
        prop_assert_eq!(rev, anchor.origin_revision_id);
        prop_assert_eq!(sel, anchor.selector);
    }

    /// `PartSelector::parse_v1` never panics on arbitrary fuzz inputs and any
    /// accepted fragment passes `PartSelector::check`.
    #[test]
    fn parse_v1_never_panics_on_arbitrary_input(
        input in ".*",
    ) {
        if let Ok((_rev, sel)) = PartSelector::parse_v1(&input) {
            prop_assert!(sel.check().is_ok());
        }
    }

    /// Exact boundary checks for `MAX_IDENTIFIER_BYTES`, `MAX_REGION_VALUE_BYTES`,
    /// and `TextRange` `end <= start` rejection.
    #[test]
    fn selector_boundaries_and_invalid_ranges_are_enforced(
        start in any::<u64>(),
        extra in 1usize..16,
    ) {
        let max_id = "a".repeat(MAX_IDENTIFIER_BYTES);
        let over_id = "a".repeat(MAX_IDENTIFIER_BYTES + extra);
        let max_val = "A".repeat(MAX_REGION_VALUE_BYTES);
        let over_val = "A".repeat(MAX_REGION_VALUE_BYTES + extra);

        // Exact limits pass.
        let block_at_limit_ok = PartSelector::Block {
            part_id: max_id.clone(),
            block_id: max_id.clone(),
        }
        .check()
        .is_ok();
        prop_assert!(block_at_limit_ok);
        let region_at_limit_ok = PartSelector::Region {
            part_id: Some(max_id.clone()),
            selector_type: max_id,
            value: max_val,
        }
        .check()
        .is_ok();
        prop_assert!(region_at_limit_ok);

        // Oversize identifiers / values fail with AnchorError::Field.
        let over_block_check = PartSelector::Block {
            part_id: over_id,
            block_id: "b".to_owned(),
        }
        .check();
        prop_assert!(matches!(over_block_check, Err(AnchorError::Field(_))));
        let over_region_check = PartSelector::Region {
            part_id: None,
            selector_type: "t".to_owned(),
            value: over_val,
        }
        .check();
        prop_assert!(matches!(over_region_check, Err(AnchorError::Field(_))));

        // TextRange with end <= start is always rejected.
        let empty_range_check = PartSelector::TextRange {
            part_id: "p".to_owned(),
            start,
            end: start,
        }
        .check();
        prop_assert!(matches!(empty_range_check, Err(AnchorError::Field(_))));
        if start > 0 {
            let reversed_range_check = PartSelector::TextRange {
                part_id: "p".to_owned(),
                start,
                end: start - 1,
            }
            .check();
            prop_assert!(matches!(reversed_range_check, Err(AnchorError::Field(_))));
        }
    }

    /// `ChatAnchor::bind` enforces the exact part-presence rule for all four
    /// `AnchorRelation` variants, JSON serde round-trips losslessly, and
    /// `check_chat_anchor` rejects every non-`CHAT_ANCHOR_KIND` event kind.
    #[test]
    fn chat_anchor_bind_serde_and_kind_guard_invariants(
        target in arb_object_ref(),
        part in arb_part_anchor(),
        rel_idx in 0u8..4,
        bad_kind in "[a-z0-9._-]{0,24}",
    ) {
        let relation = match rel_idx {
            0 => AnchorRelation::About,
            1 => AnchorRelation::AnchoredToPart,
            2 => AnchorRelation::DerivedFrom,
            _ => AnchorRelation::TalkFor,
        };
        let valid_part = if relation.needs_part() {
            Some(part.clone())
        } else {
            None
        };
        let invalid_part = if relation.needs_part() {
            None
        } else {
            Some(part)
        };

        let anchor = ChatAnchor::bind(target, relation, valid_part).unwrap();
        prop_assert!(check_chat_anchor(CHAT_ANCHOR_KIND, &anchor).is_ok());
        prop_assert!(is_chat_anchor_kind(CHAT_ANCHOR_KIND));
        prop_assert_eq!(anchor.op.relation(), Some(relation));
        prop_assert_eq!(anchor.op.link_id(), None);

        // Opposite part presence is rejected.
        prop_assert!(matches!(
            ChatAnchor::bind(target, relation, invalid_part),
            Err(AnchorError::Field(_))
        ));

        // JSON round-trip preserves exact value.
        let json = serde_json::to_string(&anchor).unwrap();
        let decoded: ChatAnchor = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&decoded, &anchor);

        // Non-matching kind is rejected with KindMismatch.
        if bad_kind != CHAT_ANCHOR_KIND {
            prop_assert!(!is_chat_anchor_kind(&bad_kind));
            let kind_check = check_chat_anchor(&bad_kind, &anchor);
            let kind_mismatch = matches!(kind_check, Err(AnchorError::KindMismatch { .. }));
            prop_assert!(kind_mismatch);
        }
    }

    /// `AnchorProjection::tombstone` transitions every non-`Unbound` link on
    /// the target to `LinkState::Tombstoned`, preserves `LinkState::Unbound`
    /// and unrelated targets, keeps link count/conversations intact, and is
    /// idempotent.
    #[test]
    fn projection_tombstone_is_idempotent_and_preserves_unbound_and_other_targets(
        target_a in arb_object_ref(),
        target_b in arb_object_ref(),
        unbind_first in any::<bool>(),
    ) {
        prop_assume!(target_a != target_b);
        let conv = Hash::digest([7]);
        let id_a1 = Hash::digest([1]);
        let id_a2 = Hash::digest([2]);
        let id_b1 = Hash::digest([3]);
        let id_u = Hash::digest([4]);

        let mut records = vec![
            AnchorRecord {
                id: id_a1,
                author: [1; 32],
                conversation: conv,
                after: vec![],
                anchor: AnchorOp::Bind {
                    target: target_a,
                    relation: AnchorRelation::About,
                    part: None,
                },
            },
            AnchorRecord {
                id: id_a2,
                author: [2; 32],
                conversation: conv,
                after: vec![],
                anchor: AnchorOp::Bind {
                    target: target_a,
                    relation: AnchorRelation::DerivedFrom,
                    part: None,
                },
            },
            AnchorRecord {
                id: id_b1,
                author: [3; 32],
                conversation: conv,
                after: vec![],
                anchor: AnchorOp::Bind {
                    target: target_b,
                    relation: AnchorRelation::About,
                    part: None,
                },
            },
        ];
        if unbind_first {
            records.push(AnchorRecord {
                id: id_u,
                author: [1; 32],
                conversation: conv,
                after: vec![id_a1],
                anchor: AnchorOp::Unbind { link_id: id_a1 },
            });
        }

        let mut proj: AnchorProjection = project_anchors(records);
        let orig_len = proj.links.len();
        proj.tombstone(&target_a);
        let after_once = proj.clone();
        proj.tombstone(&target_a);

        prop_assert_eq!(&proj, &after_once);
        prop_assert_eq!(proj.links.len(), orig_len);
        for link in &proj.links {
            prop_assert_eq!(link.conversation, conv);
            if link.target == target_b {
                prop_assert_eq!(link.state, LinkState::Current);
            } else if unbind_first && link.link_id == id_a1 {
                prop_assert_eq!(link.state, LinkState::Unbound);
            } else {
                prop_assert_eq!(link.state, LinkState::Tombstoned);
            }
        }
    }
}
