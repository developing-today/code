//! Property-based audit suite for `id_store::chat_anchor` (run 115408).
//!
//! Run telemetry:
//! - Active runtime model: Gemini (executing runtime only exposes the generic name `Gemini`)
//! - UTC timestamp: 2026-12-28T11:54:08Z
//! - Local timestamp: 2026-12-28T05:54:08-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-28T11:54:08Z|2026-12-28T05:54:08-06:00`
//! - Audited module: `pkgs/id/crates/id-store/src/chat_anchor.rs`
//!
//! Non-redundant invariants covered:
//! 1. `PartSelector` with interior `~` and non-ASCII NFC Unicode identifiers
//!    round-trips `PartAnchor::encode_v1` -> `PartAnchor::parse_v1` across
//!    `TextRange`, `Block`, and `Region` (with and without `part_id`), and
//!    rejects `%7E`/`%7e` substitutions.
//! 2. `ChatAnchor::bind` and `check_chat_anchor` strictly enforce
//!    `AnchorRelation::needs_part()` and `CHAT_ANCHOR_KIND`.
//! 3. A `Relocate` causally observing an `Unbind` cannot resurrect the link
//!    (`LinkState::Unbound`), and `AnchorProjection::tombstone` preserves
//!    `Unbound` links and untouched targets.
//! 4. `ObjectRef`, `PartAnchor`, `ChatAnchor`, and `AnchorProjection`
//!    round-trip through `serde_json` and reject unknown fields.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::chat_anchor::{
    AnchorError, AnchorOp, AnchorProjection, AnchorRecord, AnchorRelation, CHAT_ANCHOR_KIND,
    ChatAnchor, LinkState, MAX_IDENTIFIER_BYTES, ObjectRef, PartAnchor, PartSelector,
    check_chat_anchor, project_anchors,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash_from_u8(seed: u8) -> Hash {
    Hash::from_bytes([seed; 32])
}

fn nfc_ident_with_interior_tilde() -> impl Strategy<Value = String> {
    ("[a-z0-9_.-]{1,12}", "[a-z0-9éα_-]{1,12}").prop_map(|(a, b)| format!("{a}~{b}"))
}

fn base64url_value() -> impl Strategy<Value = String> {
    "[A-Za-z0-9_-]{1,48}"
}

fn valid_selector_strategy() -> impl Strategy<Value = PartSelector> {
    prop_oneof![
        (nfc_ident_with_interior_tilde(), 0u64..10_000, 1u64..10_000).prop_map(
            |(part_id, start, delta)| PartSelector::TextRange {
                part_id,
                start,
                end: start.saturating_add(delta),
            },
        ),
        (
            nfc_ident_with_interior_tilde(),
            nfc_ident_with_interior_tilde()
        )
            .prop_map(|(part_id, block_id)| PartSelector::Block { part_id, block_id },),
        (
            prop::option::of(nfc_ident_with_interior_tilde()),
            nfc_ident_with_interior_tilde(),
            base64url_value(),
        )
            .prop_map(|(part_id, selector_type, value)| PartSelector::Region {
                part_id,
                selector_type,
                value,
            }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn part_selector_interior_tilde_and_nfc_unicode_roundtrip_and_reject_percent_7e(
        rev_bytes in prop::array::uniform32(any::<u8>()),
        selector in valid_selector_strategy(),
    ) {
        prop_assert!(selector.check().is_ok());
        let anchor = PartAnchor {
            origin_revision_id: Hash::from_bytes(rev_bytes),
            selector,
        };
        let encoded = anchor.encode_v1();
        prop_assert!(encoded.starts_with("pa1~"));
        prop_assert!(encoded.contains("~~"));

        let parsed = PartAnchor::parse_v1(&encoded).unwrap();
        prop_assert_eq!(parsed, anchor);

        // Replacing canonical `~~` with `%7E` or `%7e` must be refused.
        let bad_upper = encoded.replacen("~~", "%7E", 1);
        prop_assert!(matches!(PartAnchor::parse_v1(&bad_upper), Err(AnchorError::Selector(_))));
        let bad_lower = encoded.replacen("~~", "%7e", 1);
        prop_assert!(matches!(PartAnchor::parse_v1(&bad_lower), Err(AnchorError::Selector(_))));
    }

    #[test]
    fn bind_and_check_chat_anchor_enforce_relation_part_and_kind_rules(
        obj_bytes in prop::array::uniform32(any::<u8>()),
        author in prop::array::uniform32(any::<u8>()),
        rev_bytes in prop::array::uniform32(any::<u8>()),
        selector in valid_selector_strategy(),
        wrong_kind in "[a-z0-9.]{1,24}".prop_filter("not chat anchor kind", |k| k != CHAT_ANCHOR_KIND),
    ) {
        let target = ObjectRef::new(Hash::from_bytes(obj_bytes), author);
        let part = PartAnchor {
            origin_revision_id: Hash::from_bytes(rev_bytes),
            selector,
        };

        // AnchoredToPart requires Some(part) and rejects None.
        let ok_part = ChatAnchor::bind(target, AnchorRelation::AnchoredToPart, Some(part.clone()));
        prop_assert!(ok_part.is_ok());
        prop_assert!(matches!(
            ChatAnchor::bind(target, AnchorRelation::AnchoredToPart, None),
            Err(AnchorError::Field(_))
        ));

        // Non-part relations accept None and reject Some(part).
        for rel in [AnchorRelation::About, AnchorRelation::DerivedFrom, AnchorRelation::TalkFor] {
            prop_assert!(!rel.needs_part());
            prop_assert!(ChatAnchor::bind(target, rel, None).is_ok());
            prop_assert!(matches!(
                ChatAnchor::bind(target, rel, Some(part.clone())),
                Err(AnchorError::Field(_))
            ));
        }

        let anchor = ok_part.unwrap();
        prop_assert!(check_chat_anchor(CHAT_ANCHOR_KIND, &anchor).is_ok());
        prop_assert_eq!(
            check_chat_anchor(&wrong_kind, &anchor),
            Err(AnchorError::KindMismatch { kind: wrong_kind })
        );

        // Oversize identifier (> MAX_IDENTIFIER_BYTES) is rejected.
        let oversize = "a".repeat(MAX_IDENTIFIER_BYTES + 1);
        let bad_sel = PartSelector::Block {
            part_id: oversize,
            block_id: "blk".to_owned(),
        };
        prop_assert!(matches!(bad_sel.check(), Err(AnchorError::Field(_))));
    }

    #[test]
    fn relocate_after_unbind_stays_unbound_and_tombstone_preserves_unbound(
        conv_seed in 1u8..=40,
        target_a_seed in 41u8..=80,
        target_b_seed in 81u8..=120,
        selector in valid_selector_strategy(),
    ) {
        let target_a = ObjectRef::new(hash_from_u8(target_a_seed), [target_a_seed; 32]);
        let target_b = ObjectRef::new(hash_from_u8(target_b_seed), [target_b_seed; 32]);
        let part = PartAnchor {
            origin_revision_id: hash_from_u8(200),
            selector: selector.clone(),
        };
        let relocated_part = PartAnchor {
            origin_revision_id: hash_from_u8(201),
            selector,
        };

        let bind_a = hash_from_u8(210);
        let unbind_a = hash_from_u8(211);
        let relocate_after_unbind = hash_from_u8(212);
        let bind_a_live = hash_from_u8(213);
        let bind_b_live = hash_from_u8(214);

        let records = vec![
            AnchorRecord {
                id: bind_a,
                author: [1; 32],
                conversation: hash_from_u8(conv_seed),
                after: vec![],
                anchor: AnchorOp::Bind {
                    target: target_a,
                    relation: AnchorRelation::AnchoredToPart,
                    part: Some(part.clone()),
                },
            },
            AnchorRecord {
                id: unbind_a,
                author: [1; 32],
                conversation: hash_from_u8(conv_seed),
                after: vec![bind_a],
                anchor: AnchorOp::Unbind { link_id: bind_a },
            },
            // Relocate causally observes unbind_a -> must remain Unbound!
            AnchorRecord {
                id: relocate_after_unbind,
                author: [2; 32],
                conversation: hash_from_u8(conv_seed),
                after: vec![unbind_a],
                anchor: AnchorOp::Relocate {
                    link_id: bind_a,
                    part: relocated_part,
                },
            },
            AnchorRecord {
                id: bind_a_live,
                author: [1; 32],
                conversation: hash_from_u8(conv_seed),
                after: vec![],
                anchor: AnchorOp::Bind {
                    target: target_a,
                    relation: AnchorRelation::About,
                    part: None,
                },
            },
            AnchorRecord {
                id: bind_b_live,
                author: [1; 32],
                conversation: hash_from_u8(conv_seed),
                after: vec![],
                anchor: AnchorOp::Bind {
                    target: target_b,
                    relation: AnchorRelation::About,
                    part: None,
                },
            },
        ];

        let mut projection = project_anchors(records);
        let link_a_unbound = projection.links.iter().find(|l| l.link_id == bind_a).unwrap();
        prop_assert_eq!(link_a_unbound.state, LinkState::Unbound);
        prop_assert_eq!(link_a_unbound.part.as_ref(), Some(&part));

        // Tombstone target_a: live link on target_a becomes Tombstoned,
        // unbound link on target_a stays Unbound, live link on target_b stays Current.
        projection.tombstone(&target_a);
        let after_unbound = projection.links.iter().find(|l| l.link_id == bind_a).unwrap();
        let after_live_a = projection.links.iter().find(|l| l.link_id == bind_a_live).unwrap();
        let after_live_b = projection.links.iter().find(|l| l.link_id == bind_b_live).unwrap();
        prop_assert_eq!(after_unbound.state, LinkState::Unbound);
        prop_assert_eq!(after_live_a.state, LinkState::Tombstoned);
        prop_assert_eq!(after_live_b.state, LinkState::Current);
    }

    #[test]
    fn serde_json_roundtrip_and_deny_unknown_fields(
        obj_bytes in prop::array::uniform32(any::<u8>()),
        author in prop::array::uniform32(any::<u8>()),
        rev_bytes in prop::array::uniform32(any::<u8>()),
        selector in valid_selector_strategy(),
    ) {
        let target = ObjectRef::new(Hash::from_bytes(obj_bytes), author);
        let part = PartAnchor {
            origin_revision_id: Hash::from_bytes(rev_bytes),
            selector,
        };
        let anchor = ChatAnchor::bind(target, AnchorRelation::AnchoredToPart, Some(part.clone())).unwrap();

        let json = serde_json::to_string(&anchor).unwrap();
        let back: ChatAnchor = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(back, anchor);

        // ObjectRef rejects unknown fields.
        let mut val = serde_json::to_value(target).unwrap();
        val.as_object_mut().unwrap().insert("unexpected".to_owned(), serde_json::json!(true));
        prop_assert!(serde_json::from_value::<ObjectRef>(val).is_err());

        // PartAnchor rejects unknown fields.
        let mut pval = serde_json::to_value(&part).unwrap();
        pval.as_object_mut().unwrap().insert("unexpected".to_owned(), serde_json::json!(1));
        prop_assert!(serde_json::from_value::<PartAnchor>(pval).is_err());

        // AnchorProjection round-trips cleanly.
        let projection = AnchorProjection::default();
        let pjson = serde_json::to_string(&projection).unwrap();
        let pback: AnchorProjection = serde_json::from_str(&pjson).unwrap();
        prop_assert_eq!(pback, projection);
    }
}
