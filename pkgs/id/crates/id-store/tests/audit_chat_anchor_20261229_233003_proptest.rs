//! Property-based audit invariants for `id_store::chat_anchor` (#5872, #5870, #6222, #4405).
//!
//! Producer telemetry:
//! - Model: Gemini (session runtime exposes only the generic name `Gemini`)
//! - Timestamp: 2026-12-29T23:30:03Z (2026-12-29T17:30:03-0600 America/Chicago)
//! - Selection seed: `Gemini|2026-12-29T23:30:03Z|2026-12-29T17:30:03-0600`
//! - Target module: `pkgs/id/crates/id-store/src/chat_anchor.rs`
//!
//! Validates:
//! 1. `PartSelector` / `PartAnchor` v1 fragment encode/parse round-trip and canonical
//!    idempotence across `TextRange`, `Block`, and `Region` (including interior tildes,
//!    percent-encoded characters, and boundary lengths).
//! 2. Boundary and malformed-input rejections in `PartSelector::check`,
//!    `PartSelector::parse_v1`, `AnchorOp::check`, and `check_chat_anchor`.
//! 3. Lossless `serde_json` round-trip for `ChatAnchor`, `ObjectRef`, `ProjectedLink`,
//!    `TalkPageBinding`, and `AnchorProjection`.
//! 4. `project_anchors` permutation invariance and duplicate-delivery idempotence over
//!    generated causal DAGs of ordinary links and `talk-for` bindings.
//! 5. Unbind dominance over causally later `Relocate` mutations and `LinkState::Disputed`
//!    visibility for concurrent maximal mutations.
//! 6. `AnchorProjection::tombstone` idempotence, target scoping, and preservation of
//!    `LinkState::Unbound`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::chat_anchor::{
    AnchorError, AnchorOp, AnchorProjection, AnchorRecord, AnchorRelation, CHAT_ANCHOR_KIND,
    ChatAnchor, LinkState, MAX_IDENTIFIER_BYTES, MAX_REGION_VALUE_BYTES, ObjectRef, PartAnchor,
    PartSelector, TalkBindingState, check_chat_anchor, is_chat_anchor_kind, project_anchors,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn arb_hash() -> impl Strategy<Value = Hash> {
    any::<[u8; 32]>().prop_map(Hash::from_bytes)
}

fn arb_object_ref() -> impl Strategy<Value = ObjectRef> {
    (arb_hash(), any::<[u8; 32]>())
        .prop_map(|(object_id, author)| ObjectRef::new(object_id, author))
}

/// Valid NFC identifier with no leading or trailing `~` and byte length in `1..=64`,
/// optionally containing interior `~`, spaces, or punctuation.
fn arb_valid_identifier() -> impl Strategy<Value = String> {
    (
        "[a-zA-Z0-9._-]{1,12}",
        prop::option::of("[a-zA-Z0-9._~:/ %+-]{1,20}"),
        "[a-zA-Z0-9._-]{1,12}",
    )
        .prop_map(|(head, mid, tail)| match mid {
            Some(m) => format!("{head}{m}{tail}"),
            None => format!("{head}{tail}"),
        })
}

fn arb_base64url() -> impl Strategy<Value = String> {
    "[A-Za-z0-9_-]{1,64}"
}

fn arb_part_selector() -> impl Strategy<Value = PartSelector> {
    prop_oneof![
        (arb_valid_identifier(), 0u64..1_000_000u64, 1u64..10_000u64).prop_map(
            |(part_id, start, len)| PartSelector::TextRange {
                part_id,
                start,
                end: start.saturating_add(len),
            }
        ),
        (arb_valid_identifier(), arb_valid_identifier())
            .prop_map(|(part_id, block_id)| PartSelector::Block { part_id, block_id }),
        (
            prop::option::of(arb_valid_identifier()),
            arb_valid_identifier(),
            arb_base64url(),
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

fn arb_non_part_relation() -> impl Strategy<Value = AnchorRelation> {
    prop_oneof![
        Just(AnchorRelation::About),
        Just(AnchorRelation::DerivedFrom),
        Just(AnchorRelation::TalkFor),
    ]
}

fn hash_from_tag(tag: u8, idx: u8) -> Hash {
    let mut bytes = [0u8; 32];
    bytes[0] = tag;
    bytes[1] = idx;
    Hash::from_bytes(bytes)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_part_selector_v1_roundtrip_and_canonical_idempotence(
        anchor in arb_part_anchor(),
    ) {
        prop_assert!(anchor.check().is_ok());
        let encoded = anchor.encode_v1();
        let parsed = PartAnchor::parse_v1(&encoded).unwrap();
        prop_assert_eq!(&parsed, &anchor);
        prop_assert_eq!(parsed.encode_v1(), encoded);
    }

    #[test]
    fn prop_part_selector_and_anchor_op_boundary_rejections(
        rev in arb_hash(),
        target in arb_object_ref(),
        valid_part in arb_part_anchor(),
        non_part_rel in arb_non_part_relation(),
        start in 0u64..100_000u64,
        extra_bytes in 1usize..=16usize,
        bad_kind in "[a-z.]{1,20}".prop_filter("must not equal chat.anchor.v1", |k| k != CHAT_ANCHOR_KIND),
    ) {
        // Max-length identifiers and region values succeed; +1 byte fails.
        let max_id = "a".repeat(MAX_IDENTIFIER_BYTES);
        let over_id = "a".repeat(MAX_IDENTIFIER_BYTES + extra_bytes);
        let max_region = "A".repeat(MAX_REGION_VALUE_BYTES);
        let over_region = "A".repeat(MAX_REGION_VALUE_BYTES + extra_bytes);

        let ok_block = PartSelector::Block {
            part_id: max_id.clone(),
            block_id: max_id.clone(),
        };
        prop_assert!(ok_block.check().is_ok());
        let ok_region = PartSelector::Region {
            part_id: Some(max_id),
            selector_type: "rect".to_owned(),
            value: max_region,
        };
        prop_assert!(ok_region.check().is_ok());

        prop_assert!(matches!(
            PartSelector::Block {
                part_id: over_id,
                block_id: "b1".to_owned(),
            }.check(),
            Err(AnchorError::Field(_))
        ), "assertion failed");
        prop_assert!(matches!(
            PartSelector::Region {
                part_id: None,
                selector_type: "rect".to_owned(),
                value: over_region,
            }.check(),
            Err(AnchorError::Field(_))
        ), "assertion failed");

        // Edge tildes and non-NFC strings are rejected.
        prop_assert!(matches!(
            PartSelector::Block {
                part_id: "~lead".to_owned(),
                block_id: "ok".to_owned(),
            }.check(),
            Err(AnchorError::Field(_))
        ), "assertion failed");
        prop_assert!(matches!(
            PartSelector::Block {
                part_id: "ok".to_owned(),
                block_id: "trail~".to_owned(),
            }.check(),
            Err(AnchorError::Field(_))
        ), "assertion failed");
        prop_assert!(matches!(
            PartSelector::Block {
                part_id: "e\u{0301}".to_owned(),
                block_id: "ok".to_owned(),
            }.check(),
            Err(AnchorError::Field(_))
        ), "assertion failed");

        // TextRange end <= start rejected.
        prop_assert!(matches!(
            PartSelector::TextRange {
                part_id: "p1".to_owned(),
                start,
                end: start,
            }.check(),
            Err(AnchorError::Field(_))
        ), "assertion failed");

        // Non-base64url region value rejected.
        prop_assert!(matches!(
            PartSelector::Region {
                part_id: None,
                selector_type: "rect".to_owned(),
                value: "abc=".to_owned(),
            }.check(),
            Err(AnchorError::Field(_))
        ), "assertion failed");

        // Canonical %7E escape and bare percent rejected in parse_v1.
        let rev_hex = hex::encode(rev.as_bytes());
        let with_pct7e = format!("pa1~b~{rev_hex}~a%7Eb~blk");
        prop_assert!(matches!(
            PartSelector::parse_v1(&with_pct7e),
            Err(AnchorError::Selector(_))
        ));
        let with_bare_pct = format!("pa1~b~{rev_hex}~abc%~blk");
        prop_assert!(matches!(
            PartSelector::parse_v1(&with_bare_pct),
            Err(AnchorError::Selector(_))
        ));

        // AnchorOp::Bind relation/part agreement and check_chat_anchor kind check.
        prop_assert!(matches!(
            ChatAnchor::bind(target, AnchorRelation::AnchoredToPart, None),
            Err(AnchorError::Field(_))
        ));
        prop_assert!(matches!(
            ChatAnchor::bind(target, non_part_rel, Some(valid_part.clone())),
            Err(AnchorError::Field(_))
        ));
        let valid_anchor =
            ChatAnchor::bind(target, AnchorRelation::AnchoredToPart, Some(valid_part)).unwrap();
        prop_assert!(is_chat_anchor_kind(CHAT_ANCHOR_KIND));
        prop_assert!(!is_chat_anchor_kind(&bad_kind));
        prop_assert!(check_chat_anchor(CHAT_ANCHOR_KIND, &valid_anchor).is_ok());
        prop_assert_eq!(
            check_chat_anchor(&bad_kind, &valid_anchor),
            Err(AnchorError::KindMismatch { kind: bad_kind })
        );
    }

    #[test]
    fn prop_chat_anchor_and_projection_serde_json_roundtrip(
        target in arb_object_ref(),
        part in arb_part_anchor(),
        link_id in arb_hash(),
        conv in arb_hash(),
        author in any::<[u8; 32]>(),
    ) {
        let anchors = vec![
            ChatAnchor::bind(target, AnchorRelation::AnchoredToPart, Some(part.clone())).unwrap(),
            ChatAnchor::bind(target, AnchorRelation::About, None).unwrap(),
            ChatAnchor::unbind(link_id),
            ChatAnchor::relocate(link_id, part.clone()).unwrap(),
        ];
        for anchor in &anchors {
            let json = serde_json::to_string(anchor).unwrap();
            let decoded: ChatAnchor = serde_json::from_str(&json).unwrap();
            prop_assert_eq!(&decoded, anchor);
        }

        let record = AnchorRecord {
            id: link_id,
            author,
            conversation: conv,
            after: Vec::new(),
            anchor: AnchorOp::Bind {
                target,
                relation: AnchorRelation::AnchoredToPart,
                part: Some(part),
            },
        };
        let projection = project_anchors([record]);
        let proj_json = serde_json::to_string(&projection).unwrap();
        let proj_decoded: AnchorProjection = serde_json::from_str(&proj_json).unwrap();
        prop_assert_eq!(proj_decoded, projection);
    }

    #[test]
    fn prop_project_anchors_permutation_and_duplicate_idempotence(
        target in arb_object_ref(),
        part_a in arb_part_anchor(),
        part_b in arb_part_anchor(),
        author in any::<[u8; 32]>(),
        conv_a in arb_hash(),
        conv_b in arb_hash(),
        perm_seed in any::<u64>(),
    ) {
        let bind_ordinary = hash_from_tag(1, 1);
        let reloc_ordinary = hash_from_tag(1, 2);
        let bind_talk_a = hash_from_tag(2, 1);
        let bind_talk_b = hash_from_tag(2, 2);

        let base = vec![
            AnchorRecord {
                id: bind_ordinary,
                author,
                conversation: conv_a,
                after: Vec::new(),
                anchor: AnchorOp::Bind {
                    target,
                    relation: AnchorRelation::AnchoredToPart,
                    part: Some(part_a),
                },
            },
            AnchorRecord {
                id: reloc_ordinary,
                author,
                conversation: conv_a,
                after: vec![bind_ordinary],
                anchor: AnchorOp::Relocate {
                    link_id: bind_ordinary,
                    part: part_b,
                },
            },
            AnchorRecord {
                id: bind_talk_a,
                author,
                conversation: conv_a,
                after: Vec::new(),
                anchor: AnchorOp::Bind {
                    target,
                    relation: AnchorRelation::TalkFor,
                    part: None,
                },
            },
            AnchorRecord {
                id: bind_talk_b,
                author,
                conversation: conv_b,
                after: vec![bind_talk_a],
                anchor: AnchorOp::Bind {
                    target,
                    relation: AnchorRelation::TalkFor,
                    part: None,
                },
            },
        ];

        let expected = project_anchors(base.clone());

        // Permute and duplicate every record using a deterministic key derived from perm_seed.
        let mut expanded: Vec<AnchorRecord> = Vec::new();
        for rec in &base {
            expanded.push(rec.clone());
            expanded.push(rec.clone());
        }
        expanded.sort_by_key(|rec| {
            let b = rec.id.as_bytes();
            let k = u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
            k.wrapping_mul(6364136223846793005).wrapping_add(perm_seed)
        });

        let actual = project_anchors(expanded);
        prop_assert_eq!(&actual, &expected);

        // Talk binding state must be Disputed when conv_a != conv_b, Canonical when equal.
        prop_assert_eq!(actual.talk.len(), 1);
        let expected_talk_state = if conv_a == conv_b {
            TalkBindingState::Canonical
        } else {
            TalkBindingState::Disputed
        };
        prop_assert_eq!(actual.talk[0].state, expected_talk_state);
    }

    #[test]
    fn prop_unbind_dominates_later_relocate_and_concurrent_mutations_dispute(
        target in arb_object_ref(),
        part_orig in arb_part_anchor(),
        part_a in arb_part_anchor(),
        part_b in arb_part_anchor(),
        author in any::<[u8; 32]>(),
        conv in arb_hash(),
    ) {
        let bind_id = hash_from_tag(10, 1);
        let unbind_id = hash_from_tag(10, 2);
        let reloc_after_unbind_id = hash_from_tag(10, 3);

        // Linear bind -> unbind -> relocate: unbind is terminal.
        let dominated_proj = project_anchors([
            AnchorRecord {
                id: bind_id,
                author,
                conversation: conv,
                after: Vec::new(),
                anchor: AnchorOp::Bind {
                    target,
                    relation: AnchorRelation::AnchoredToPart,
                    part: Some(part_orig.clone()),
                },
            },
            AnchorRecord {
                id: unbind_id,
                author,
                conversation: conv,
                after: vec![bind_id],
                anchor: AnchorOp::Unbind { link_id: bind_id },
            },
            AnchorRecord {
                id: reloc_after_unbind_id,
                author,
                conversation: conv,
                after: vec![unbind_id],
                anchor: AnchorOp::Relocate {
                    link_id: bind_id,
                    part: part_a.clone(),
                },
            },
        ]);
        prop_assert_eq!(dominated_proj.links.len(), 1);
        prop_assert_eq!(dominated_proj.links[0].state, LinkState::Unbound);
        prop_assert_eq!(dominated_proj.links[0].part.as_ref(), Some(&part_orig));

        // Concurrent relocations (both after bind_id, neither after the other) -> Disputed.
        let reloc_a = hash_from_tag(11, 2);
        let reloc_b = hash_from_tag(11, 3);
        let disputed_proj = project_anchors([
            AnchorRecord {
                id: bind_id,
                author,
                conversation: conv,
                after: Vec::new(),
                anchor: AnchorOp::Bind {
                    target,
                    relation: AnchorRelation::AnchoredToPart,
                    part: Some(part_orig.clone()),
                },
            },
            AnchorRecord {
                id: reloc_a,
                author,
                conversation: conv,
                after: vec![bind_id],
                anchor: AnchorOp::Relocate {
                    link_id: bind_id,
                    part: part_a,
                },
            },
            AnchorRecord {
                id: reloc_b,
                author,
                conversation: conv,
                after: vec![bind_id],
                anchor: AnchorOp::Relocate {
                    link_id: bind_id,
                    part: part_b,
                },
            },
        ]);
        prop_assert_eq!(disputed_proj.links.len(), 1);
        prop_assert_eq!(disputed_proj.links[0].state, LinkState::Disputed);
        prop_assert_eq!(disputed_proj.links[0].part.as_ref(), Some(&part_orig));
    }

    #[test]
    fn prop_tombstone_preserves_unbound_and_marks_all_live_links(
        victim in arb_object_ref(),
        bystander in arb_object_ref(),
        author in any::<[u8; 32]>(),
        conv in arb_hash(),
    ) {
        prop_assume!(victim != bystander);

        let live_id = hash_from_tag(20, 1);
        let unbound_id = hash_from_tag(20, 2);
        let unbind_op_id = hash_from_tag(20, 3);
        let other_id = hash_from_tag(20, 4);

        let mut proj = project_anchors([
            AnchorRecord {
                id: live_id,
                author,
                conversation: conv,
                after: Vec::new(),
                anchor: AnchorOp::Bind {
                    target: victim,
                    relation: AnchorRelation::About,
                    part: None,
                },
            },
            AnchorRecord {
                id: unbound_id,
                author,
                conversation: conv,
                after: Vec::new(),
                anchor: AnchorOp::Bind {
                    target: victim,
                    relation: AnchorRelation::DerivedFrom,
                    part: None,
                },
            },
            AnchorRecord {
                id: unbind_op_id,
                author,
                conversation: conv,
                after: vec![unbound_id],
                anchor: AnchorOp::Unbind {
                    link_id: unbound_id,
                },
            },
            AnchorRecord {
                id: other_id,
                author,
                conversation: conv,
                after: Vec::new(),
                anchor: AnchorOp::Bind {
                    target: bystander,
                    relation: AnchorRelation::About,
                    part: None,
                },
            },
        ]);

        proj.tombstone(&victim);
        let after_first = proj.clone();
        proj.tombstone(&victim);
        prop_assert_eq!(&proj, &after_first);

        for link in &proj.links {
            if link.link_id == live_id {
                prop_assert_eq!(link.state, LinkState::Tombstoned);
            } else if link.link_id == unbound_id {
                prop_assert_eq!(link.state, LinkState::Unbound);
            } else if link.link_id == other_id {
                prop_assert_eq!(link.state, LinkState::Current);
            }
        }
    }
}
