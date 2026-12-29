//! Property-based invariants for `id_store::chat_anchor` (audit 2026-12-24T20:35:17Z).
//!
//! Validates:
//! - Lossless `PartAnchor::encode_v1` / `PartAnchor::parse_v1` round-trips across all
//!   `PartSelector` variants, interior tildes, percent-encoded UTF-8, and max boundaries.
//! - Strict rejection of malformed selectors, boundary violations, `%7E`/`%7e`, wrong event
//!   kinds, and relation/part mismatches.
//! - JSON serde round-trip fidelity for internally tagged `AnchorOp` and `ChatAnchor`.
//! - `project_anchors` permutation invariance, duplicate-delivery idempotence, terminal-unbind
//!   dominance, concurrent dispute visibility, and `AnchorProjection::tombstone` invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::chat_anchor::{
    AnchorError, AnchorOp, AnchorProjection, AnchorRecord, AnchorRelation, CHAT_ANCHOR_KIND,
    ChatAnchor, LinkState, MAX_IDENTIFIER_BYTES, MAX_REGION_VALUE_BYTES, ObjectRef, PartAnchor,
    PartSelector, TalkBindingState, check_chat_anchor, is_chat_anchor_kind, project_anchors,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash_from_u8(seed: u8) -> Hash {
    Hash::from_bytes([seed; 32])
}

fn arb_identifier() -> impl Strategy<Value = String> {
    (
        proptest::char::range('a', 'z'),
        proptest::collection::vec(
            prop_oneof![
                proptest::char::range('a', 'z'),
                proptest::char::range('A', 'Z'),
                proptest::char::range('0', '9'),
                Just('-'),
                Just('_'),
                Just('.'),
                Just('~'),
                Just('/'),
                Just(' '),
                Just('é'),
            ],
            0..24,
        ),
        proptest::char::range('a', 'z'),
    )
        .prop_map(|(head, mid, tail)| {
            let mut s = String::with_capacity(mid.len() + 2);
            s.push(head);
            for ch in mid {
                s.push(ch);
            }
            s.push(tail);
            s
        })
}

fn arb_base64url(max_len: usize) -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![
            proptest::char::range('a', 'z'),
            proptest::char::range('A', 'Z'),
            proptest::char::range('0', '9'),
            Just('-'),
            Just('_'),
        ],
        1..=max_len,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

fn arb_part_selector() -> impl Strategy<Value = PartSelector> {
    prop_oneof![
        (arb_identifier(), 0u64..100_000u64, 1u64..100_000u64).prop_map(
            |(part_id, start, delta)| PartSelector::TextRange {
                part_id,
                start,
                end: start.saturating_add(delta),
            }
        ),
        (arb_identifier(), arb_identifier()).prop_map(|(part_id, block_id)| PartSelector::Block {
            part_id,
            block_id,
        }),
        (
            proptest::option::of(arb_identifier()),
            arb_identifier(),
            arb_base64url(64),
        )
            .prop_map(|(part_id, selector_type, value)| PartSelector::Region {
                part_id,
                selector_type,
                value,
            }),
    ]
}

fn arb_part_anchor() -> impl Strategy<Value = PartAnchor> {
    (any::<[u8; 32]>(), arb_part_selector()).prop_map(|(rev, selector)| PartAnchor {
        origin_revision_id: Hash::from_bytes(rev),
        selector,
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Every valid `PartAnchor` (including interior tildes and percent-encoded NFC UTF-8)
    /// passes `check()`, round-trips cleanly through `encode_v1` / `parse_v1`, and
    /// round-trips through `serde_json`.
    #[test]
    fn part_anchor_encode_parse_v1_and_json_roundtrip(anchor in arb_part_anchor()) {
        prop_assert!(anchor.check().is_ok());

        let fragment = anchor.encode_v1();
        prop_assert!(fragment.starts_with("pa1~"));
        prop_assert!(!fragment.contains("%7E"));
        prop_assert!(!fragment.contains("%7e"));

        let parsed = PartAnchor::parse_v1(&fragment).unwrap();
        prop_assert_eq!(parsed, anchor.clone());

        let json = serde_json::to_string(&anchor).unwrap();
        let from_json: PartAnchor = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(from_json, anchor);
    }

    /// Boundary limits (`MAX_IDENTIFIER_BYTES`, `MAX_REGION_VALUE_BYTES`), edge tildes,
    /// inverted ranges (`end <= start`), `%7E` escapes, and relation/part mismatches are
    /// strictly rejected.
    #[test]
    fn selector_and_anchor_op_reject_invalid_boundaries(
        start in 0u64..10_000u64,
        rev_bytes in any::<[u8; 32]>(),
        obj_bytes in any::<[u8; 32]>(),
        author in any::<[u8; 32]>(),
    ) {
        let rev = Hash::from_bytes(rev_bytes);
        let exact_id = "a".repeat(MAX_IDENTIFIER_BYTES);
        let over_id = "a".repeat(MAX_IDENTIFIER_BYTES + 1);
        let exact_val = "A".repeat(MAX_REGION_VALUE_BYTES);
        let over_val = "A".repeat(MAX_REGION_VALUE_BYTES + 1);

        let ok_region = PartSelector::Region {
            part_id: Some(exact_id.clone()),
            selector_type: exact_id.clone(),
            value: exact_val.clone(),
        };
        prop_assert!(ok_region.check().is_ok());
        let encoded = ok_region.encode_v1(&rev);
        prop_assert_eq!(PartSelector::parse_v1(&encoded).unwrap(), (rev, ok_region));

        prop_assert!(matches!(
            PartSelector::TextRange {
                part_id: exact_id.clone(),
                start,
                end: start,
            }
            .check(),
            Err(AnchorError::Field(_))
        ), "expected start");
        prop_assert!(matches!(
            PartSelector::Block {
                part_id: over_id,
                block_id: "b".to_owned(),
            }
            .check(),
            Err(AnchorError::Field(_))
        ), "expected block_id:");
        prop_assert!(matches!(
            PartSelector::Block {
                part_id: "~leading".to_owned(),
                block_id: "b".to_owned(),
            }
            .check(),
            Err(AnchorError::Field(_))
        ), "expected block_id:");
        prop_assert!(matches!(
            PartSelector::Region {
                part_id: None,
                selector_type: "rect".to_owned(),
                value: over_val,
            }
            .check(),
            Err(AnchorError::Field(_))
        ), "expected selector_type:");

        let bad_escape = format!("pa1~b~{}~part%7Eid~blk", hex::encode(rev_bytes));
        prop_assert!(matches!(
            PartSelector::parse_v1(&bad_escape),
            Err(AnchorError::Selector(_))
        ));

        let target = ObjectRef::new(Hash::from_bytes(obj_bytes), author);
        prop_assert_eq!(target.object_hash(), Hash::from_bytes(obj_bytes));
        prop_assert!(matches!(
            ChatAnchor::bind(target, AnchorRelation::AnchoredToPart, None),
            Err(AnchorError::Field(_))
        ));
        let valid_part = PartAnchor {
            origin_revision_id: rev,
            selector: PartSelector::Block {
                part_id: "p1".to_owned(),
                block_id: "b1".to_owned(),
            },
        };
        prop_assert!(matches!(
            ChatAnchor::bind(target, AnchorRelation::About, Some(valid_part)),
            Err(AnchorError::Field(_))
        ));

        let valid_anchor = ChatAnchor::bind(target, AnchorRelation::About, None).unwrap();
        prop_assert!(is_chat_anchor_kind(CHAT_ANCHOR_KIND));
        prop_assert!(check_chat_anchor(CHAT_ANCHOR_KIND, &valid_anchor).is_ok());
        prop_assert!(matches!(
            check_chat_anchor("chat.message.v1", &valid_anchor),
            Err(AnchorError::KindMismatch { .. })
        ), "expected the asserted condition to hold");
    }

    /// `project_anchors` is invariant to delivery order and duplicate deliveries, enforces
    /// terminal unbind dominance over causally later relocations, marks concurrent maximal
    /// mutations `Disputed`, marks competing `talk-for` conversations `Disputed`, and
    /// `tombstone()` leaves already-unbound links unbound.
    #[test]
    fn project_anchors_is_permutation_and_duplicate_invariant(
        shift in 0usize..16usize,
        part_a in arb_part_anchor(),
        part_b in arb_part_anchor(),
    ) {
        let author = [1u8; 32];
        let conv_a = hash_from_u8(10);
        let conv_b = hash_from_u8(11);
        let obj_1 = ObjectRef::new(hash_from_u8(20), author);
        let obj_2 = ObjectRef::new(hash_from_u8(21), author);

        let bind_disputed = hash_from_u8(30);
        let reloc_1 = hash_from_u8(31);
        let reloc_2 = hash_from_u8(32);

        let bind_unbound = hash_from_u8(40);
        let unbind_evt = hash_from_u8(41);
        let late_reloc = hash_from_u8(42);

        let talk_1 = hash_from_u8(50);
        let talk_2 = hash_from_u8(51);

        let base_records = vec![
            AnchorRecord {
                id: bind_disputed,
                author,
                conversation: conv_a,
                after: vec![],
                anchor: AnchorOp::Bind {
                    target: obj_1,
                    relation: AnchorRelation::AnchoredToPart,
                    part: Some(part_a.clone()),
                },
            },
            AnchorRecord {
                id: reloc_1,
                author,
                conversation: conv_a,
                after: vec![bind_disputed],
                anchor: AnchorOp::Relocate {
                    link_id: bind_disputed,
                    part: part_b.clone(),
                },
            },
            AnchorRecord {
                id: reloc_2,
                author,
                conversation: conv_a,
                after: vec![bind_disputed],
                anchor: AnchorOp::Relocate {
                    link_id: bind_disputed,
                    part: part_a.clone(),
                },
            },
            AnchorRecord {
                id: bind_unbound,
                author,
                conversation: conv_a,
                after: vec![],
                anchor: AnchorOp::Bind {
                    target: obj_1,
                    relation: AnchorRelation::AnchoredToPart,
                    part: Some(part_a),
                },
            },
            AnchorRecord {
                id: unbind_evt,
                author,
                conversation: conv_a,
                after: vec![bind_unbound],
                anchor: AnchorOp::Unbind {
                    link_id: bind_unbound,
                },
            },
            AnchorRecord {
                id: late_reloc,
                author,
                conversation: conv_a,
                after: vec![unbind_evt],
                anchor: AnchorOp::Relocate {
                    link_id: bind_unbound,
                    part: part_b,
                },
            },
            AnchorRecord {
                id: talk_1,
                author,
                conversation: conv_a,
                after: vec![],
                anchor: AnchorOp::Bind {
                    target: obj_2,
                    relation: AnchorRelation::TalkFor,
                    part: None,
                },
            },
            AnchorRecord {
                id: talk_2,
                author,
                conversation: conv_b,
                after: vec![talk_1],
                anchor: AnchorOp::Bind {
                    target: obj_2,
                    relation: AnchorRelation::TalkFor,
                    part: None,
                },
            },
        ];

        let proj_base = project_anchors(base_records.clone());

        let mut permuted = base_records.clone();
        let len = permuted.len();
        permuted.rotate_left(shift % len);
        permuted.extend(base_records);
        let proj_perm_dup = project_anchors(permuted);
        prop_assert_eq!(proj_base.clone(), proj_perm_dup);

        let disputed_link = proj_base
            .links
            .iter()
            .find(|l| l.link_id == bind_disputed)
            .unwrap();
        prop_assert_eq!(disputed_link.state, LinkState::Disputed);

        let unbound_link = proj_base
            .links
            .iter()
            .find(|l| l.link_id == bind_unbound)
            .unwrap();
        prop_assert_eq!(unbound_link.state, LinkState::Unbound);

        prop_assert_eq!(proj_base.talk.len(), 1);
        prop_assert_eq!(proj_base.talk[0].state, TalkBindingState::Disputed);

        let mut tombstoned: AnchorProjection = proj_base;
        tombstoned.tombstone(&obj_1);
        let after_disputed = tombstoned
            .links
            .iter()
            .find(|l| l.link_id == bind_disputed)
            .unwrap();
        let after_unbound = tombstoned
            .links
            .iter()
            .find(|l| l.link_id == bind_unbound)
            .unwrap();
        prop_assert_eq!(after_disputed.state, LinkState::Tombstoned);
        prop_assert_eq!(after_unbound.state, LinkState::Unbound);
    }
}
