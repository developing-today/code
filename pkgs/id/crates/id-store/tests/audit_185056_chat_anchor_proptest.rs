#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit suite for `id_store::chat_anchor`.
//!
//! Verifies `PartSelector::encode_v1` / `parse_v1` round-trips, selector
//! validation bounds, `ChatAnchor` / `check_chat_anchor` relation and kind
//! rules, and `project_anchors` permutation invariance, duplicate idempotence,
//! concurrent dispute visibility, and tombstone behavior.

use id_store::chat_anchor::{
    AnchorError, AnchorOp, AnchorRecord, AnchorRelation, CHAT_ANCHOR_KIND, ChatAnchor, LinkState,
    ObjectRef, PartAnchor, PartSelector, TalkBindingState, check_chat_anchor, is_chat_anchor_kind,
    project_anchors,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn arb_hash() -> impl Strategy<Value = Hash> {
    prop::array::uniform32(any::<u8>()).prop_map(|b| Hash::try_from(b.as_slice()).unwrap())
}

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,24}"
}

fn arb_b64url() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,32}"
}

fn arb_selector() -> impl Strategy<Value = PartSelector> {
    prop_oneof![
        (arb_ident(), 0u64..=10_000u64, 1u64..=10_000u64).prop_map(|(part_id, start, len)| {
            PartSelector::TextRange {
                part_id,
                start,
                end: start.saturating_add(len),
            }
        }),
        (arb_ident(), arb_ident())
            .prop_map(|(part_id, block_id)| PartSelector::Block { part_id, block_id }),
        (prop::option::of(arb_ident()), arb_ident(), arb_b64url()).prop_map(
            |(part_id, selector_type, value)| PartSelector::Region {
                part_id,
                selector_type,
                value,
            }
        ),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn part_selector_encode_parse_v1_roundtrips(
        rev in arb_hash(),
        sel in arb_selector(),
    ) {
        prop_assert_eq!(sel.check(), Ok(()));
        let encoded = sel.encode_v1(&rev);
        prop_assert!(encoded.starts_with("pa1~"));
        let (parsed_rev, parsed_sel) = PartSelector::parse_v1(&encoded).unwrap();
        prop_assert_eq!(parsed_rev, rev);
        prop_assert_eq!(parsed_sel, sel.clone());

        let anchor = PartAnchor {
            origin_revision_id: rev,
            selector: sel,
        };
        prop_assert_eq!(PartAnchor::parse_v1(&anchor.encode_v1()), Ok(anchor));
    }

    #[test]
    fn part_selector_rejects_invalid_ranges_and_non_b64url_regions(
        part_id in arb_ident(),
        start in 0u64..=10_000u64,
        sel_type in arb_ident(),
    ) {
        let zero_range = PartSelector::TextRange {
            part_id: part_id.clone(),
            start,
            end: start,
        };
        prop_assert!(matches!(zero_range.check(), Err(AnchorError::Field(_))));

        let bad_region = PartSelector::Region {
            part_id: Some(part_id),
            selector_type: sel_type,
            value: "not+valid=b64".to_owned(),
        };
        prop_assert!(matches!(bad_region.check(), Err(AnchorError::Field(_))));
    }

    #[test]
    fn chat_anchor_bind_and_kind_check_enforce_part_rules(
        obj_id in arb_hash(),
        author in prop::array::uniform32(any::<u8>()),
        rev in arb_hash(),
        sel in arb_selector(),
    ) {
        let target = ObjectRef::new(obj_id, author);
        let part = PartAnchor {
            origin_revision_id: rev,
            selector: sel,
        };

        // AnchoredToPart requires a part; other relations forbid it.
        prop_assert!(ChatAnchor::bind(target, AnchorRelation::AnchoredToPart, None).is_err());
        let ok_part = ChatAnchor::bind(target, AnchorRelation::AnchoredToPart, Some(part.clone())).unwrap();
        prop_assert!(is_chat_anchor_kind(CHAT_ANCHOR_KIND));
        prop_assert_eq!(check_chat_anchor(CHAT_ANCHOR_KIND, &ok_part), Ok(()));
        prop_assert!(matches!(
            check_chat_anchor("chat.message.v1", &ok_part),
            Err(AnchorError::KindMismatch { .. })
        ), "expected AnchorError::KindMismatch");

        for rel in [
            AnchorRelation::About,
            AnchorRelation::DerivedFrom,
            AnchorRelation::TalkFor,
        ] {
            prop_assert!(ChatAnchor::bind(target, rel, Some(part.clone())).is_err());
            prop_assert!(ChatAnchor::bind(target, rel, None).is_ok());
        }
    }

    #[test]
    fn project_anchors_is_permutation_and_duplicate_invariant_and_detects_disputes(
        bind_id in arb_hash(),
        unbind_id in arb_hash(),
        reloc_id in arb_hash(),
        conv_a in arb_hash(),
        conv_b in arb_hash(),
        talk_a in arb_hash(),
        talk_b in arb_hash(),
        obj_id in arb_hash(),
        rev1 in arb_hash(),
        rev2 in arb_hash(),
        author in prop::array::uniform32(any::<u8>()),
        sel1 in arb_selector(),
        sel2 in arb_selector(),
    ) {
        prop_assume!(bind_id != unbind_id && bind_id != reloc_id && unbind_id != reloc_id);
        prop_assume!(talk_a != talk_b && talk_a != bind_id && talk_b != bind_id);
        prop_assume!(conv_a != conv_b);

        let target = ObjectRef::new(obj_id, author);
        let r_bind = AnchorRecord {
            id: bind_id,
            author,
            conversation: conv_a,
            after: vec![],
            anchor: AnchorOp::Bind {
                target,
                relation: AnchorRelation::AnchoredToPart,
                part: Some(PartAnchor {
                    origin_revision_id: rev1,
                    selector: sel1,
                }),
            },
        };
        let r_unbind = AnchorRecord {
            id: unbind_id,
            author,
            conversation: conv_a,
            after: vec![bind_id],
            anchor: AnchorOp::Unbind { link_id: bind_id },
        };
        let r_reloc = AnchorRecord {
            id: reloc_id,
            author,
            conversation: conv_a,
            after: vec![bind_id],
            anchor: AnchorOp::Relocate {
                link_id: bind_id,
                part: PartAnchor {
                    origin_revision_id: rev2,
                    selector: sel2,
                },
            },
        };
        let r_talk_a = AnchorRecord {
            id: talk_a,
            author,
            conversation: conv_a,
            after: vec![],
            anchor: AnchorOp::Bind {
                target,
                relation: AnchorRelation::TalkFor,
                part: None,
            },
        };
        let r_talk_b = AnchorRecord {
            id: talk_b,
            author,
            conversation: conv_b,
            after: vec![],
            anchor: AnchorOp::Bind {
                target,
                relation: AnchorRelation::TalkFor,
                part: None,
            },
        };

        let fwd = vec![
            r_bind.clone(),
            r_unbind.clone(),
            r_reloc.clone(),
            r_talk_a.clone(),
            r_talk_b.clone(),
        ];
        let mut rev_dup = fwd.clone();
        rev_dup.reverse();
        rev_dup.push(r_bind.clone());
        rev_dup.push(r_talk_a);

        let p1 = project_anchors(fwd);
        let p2 = project_anchors(rev_dup);
        prop_assert_eq!(&p1, &p2);

        // Concurrent unbind + relocate on bind_id yields Disputed.
        prop_assert_eq!(p1.links.len(), 1);
        prop_assert_eq!(p1.links[0].state, LinkState::Disputed);

        // Concurrent TalkFor from two conversations yields Disputed talk bindings.
        prop_assert!(p1.talk.iter().all(|t| t.state == TalkBindingState::Disputed));

        // Tombstone marks Current links Tombstoned, but leaves Unbound links Unbound.
        let mut unbound_proj = project_anchors(vec![r_bind, r_unbind]);
        prop_assert_eq!(unbound_proj.links[0].state, LinkState::Unbound);
        unbound_proj.tombstone(&target);
        prop_assert_eq!(unbound_proj.links[0].state, LinkState::Unbound);
    }
}
