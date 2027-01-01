//! Property-based audit suite for `id_store::chat_anchor` (Pass 5 Batch 13, 2026-12-31T14:50:50Z).
//!
//! Covers:
//! - `PartAnchor` / `PartSelector` `encode_v1` / `parse_v1` round-trip and strict rejection of malformed fragments.
//! - `ChatAnchor::bind` relation/part coupling and `check_chat_anchor` kind enforcement.
//! - `project_anchors` permutation invariance and duplicate-delivery idempotence.
//! - Terminal `Unbind` dominance over later `Relocate` and concurrent-mutation `Disputed` folding.
//! - `TalkFor` canonical/unbound/disputed folding and `AnchorProjection::tombstone` idempotence.

use id_store::chat_anchor::{
    AnchorError, AnchorOp, AnchorRecord, AnchorRelation, CHAT_ANCHOR_KIND, ChatAnchor, LinkState,
    ObjectRef, PartAnchor, PartSelector, TalkBindingState, check_chat_anchor, is_chat_anchor_kind,
    project_anchors,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash_from_seed(seed: u8) -> Hash {
    let mut bytes = [0u8; 32];
    bytes[0] = seed;
    bytes[31] = seed.wrapping_mul(31).wrapping_add(7);
    Hash::from_bytes(bytes)
}

fn author_from_seed(seed: u8) -> [u8; 32] {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_add(1);
    bytes[1] = seed.wrapping_mul(17);
    bytes
}

fn arb_identifier() -> impl Strategy<Value = String> {
    // Valid NFC identifiers without leading or trailing `~` (interior `~` allowed).
    prop_oneof![
        "[a-zA-Z0-9._-]{1,16}",
        ("[a-z0-9]{1,6}", "[a-z0-9]{1,6}").prop_map(|(a, b)| format!("{a}~{b}")),
        ("[a-z0-9]{1,4}", "[a-z0-9]{1,4}").prop_map(|(a, b)| format!("{a} {b}/é")),
    ]
}

fn arb_base64url() -> impl Strategy<Value = String> {
    "[A-Za-z0-9_-]{1,32}"
}

fn arb_part_selector() -> impl Strategy<Value = PartSelector> {
    prop_oneof![
        (arb_identifier(), 0u64..10_000u64, 1u64..10_000u64).prop_map(|(part_id, start, len)| {
            PartSelector::TextRange {
                part_id,
                start,
                end: start.saturating_add(len),
            }
        }),
        (arb_identifier(), arb_identifier())
            .prop_map(|(part_id, block_id)| PartSelector::Block { part_id, block_id }),
        (
            prop::option::of(arb_identifier()),
            arb_identifier(),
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
    (any::<u8>(), arb_part_selector()).prop_map(|(rev, selector)| PartAnchor {
        origin_revision_id: hash_from_seed(rev),
        selector,
    })
}

fn arb_relation() -> impl Strategy<Value = AnchorRelation> {
    prop_oneof![
        Just(AnchorRelation::About),
        Just(AnchorRelation::AnchoredToPart),
        Just(AnchorRelation::DerivedFrom),
        Just(AnchorRelation::TalkFor),
    ]
}

proptest! {
    #[test]
    fn part_anchor_v1_roundtrip_and_strict_rejection(
        anchor in arb_part_anchor(),
        bad_prefix in "[a-z]{1,4}".prop_filter("not pa1", |p| p != "pa1"),
    ) {
        anchor
            .check()
            .map_err(|err| TestCaseError::fail(format!("valid anchor failed check: {err}")))?;

        let encoded = anchor.encode_v1();
        let parsed = PartAnchor::parse_v1(&encoded)
            .map_err(|err| TestCaseError::fail(format!("parse_v1 failed for {encoded:?}: {err}")))?;
        prop_assert_eq!(parsed, anchor);

        // Wrong prefix must be rejected
        let wrong_prefix = encoded.replacen("pa1~", &format!("{bad_prefix}~"), 1);
        prop_assert!(matches!(
            PartAnchor::parse_v1(&wrong_prefix),
            Err(AnchorError::Selector(_))
        ));

        // Edge-tilde identifier must be rejected by check()
        let edge_tilde = PartSelector::Block {
            part_id: "~leading".to_owned(),
            block_id: "blk".to_owned(),
        };
        prop_assert!(matches!(edge_tilde.check(), Err(AnchorError::Field(_))));

        // Inverted TextRange (end <= start) must be rejected
        let bad_range = PartSelector::TextRange {
            part_id: "body".to_owned(),
            start: 10,
            end: 10,
        };
        prop_assert!(matches!(bad_range.check(), Err(AnchorError::Field(_))));
    }

    #[test]
    fn bind_relation_part_coupling_and_kind_guard(
        obj_seed in any::<u8>(),
        auth_seed in any::<u8>(),
        relation in arb_relation(),
        part in prop::option::of(arb_part_anchor()),
        other_kind in "[a-z.0-9]{1,20}".prop_filter("not anchor kind", |k| k != CHAT_ANCHOR_KIND),
    ) {
        let target = ObjectRef::new(hash_from_seed(obj_seed), author_from_seed(auth_seed));
        let result = ChatAnchor::bind(target, relation, part.clone());
        let expected_ok = relation.needs_part() == part.is_some();
        prop_assert_eq!(result.is_ok(), expected_ok);

        if let Ok(anchor) = result {
            prop_assert!(is_chat_anchor_kind(CHAT_ANCHOR_KIND));
            prop_assert!(!is_chat_anchor_kind(&other_kind));
            prop_assert!(check_chat_anchor(CHAT_ANCHOR_KIND, &anchor).is_ok());
            prop_assert_eq!(
                check_chat_anchor(&other_kind, &anchor),
                Err(AnchorError::KindMismatch { kind: other_kind })
            );
            prop_assert_eq!(anchor.op.relation(), Some(relation));
            prop_assert_eq!(anchor.op.link_id(), None);
        }
    }

    #[test]
    fn project_anchors_is_permutation_and_duplicate_invariant(
        target_seed in any::<u8>(),
        part_a in arb_part_anchor(),
        part_b in arb_part_anchor(),
        shift in 0usize..16usize,
        duplicate_idx in 0usize..8usize,
    ) {
        let target = ObjectRef::new(hash_from_seed(target_seed), author_from_seed(1));
        let conv_1 = hash_from_seed(10);
        let conv_2 = hash_from_seed(11);

        let bind_1 = AnchorRecord {
            id: hash_from_seed(20),
            author: author_from_seed(2),
            conversation: conv_1,
            after: Vec::new(),
            anchor: AnchorOp::Bind {
                target,
                relation: AnchorRelation::AnchoredToPart,
                part: Some(part_a.clone()),
            },
        };
        let reloc_1 = AnchorRecord {
            id: hash_from_seed(21),
            author: author_from_seed(2),
            conversation: conv_1,
            after: vec![bind_1.id],
            anchor: AnchorOp::Relocate {
                link_id: bind_1.id,
                part: part_b.clone(),
            },
        };
        let bind_2 = AnchorRecord {
            id: hash_from_seed(22),
            author: author_from_seed(3),
            conversation: conv_2,
            after: Vec::new(),
            anchor: AnchorOp::Bind {
                target,
                relation: AnchorRelation::About,
                part: None,
            },
        };
        let unbind_2 = AnchorRecord {
            id: hash_from_seed(23),
            author: author_from_seed(3),
            conversation: conv_2,
            after: vec![bind_2.id],
            anchor: AnchorOp::Unbind { link_id: bind_2.id },
        };
        let talk_1 = AnchorRecord {
            id: hash_from_seed(24),
            author: author_from_seed(4),
            conversation: conv_1,
            after: Vec::new(),
            anchor: AnchorOp::Bind {
                target,
                relation: AnchorRelation::TalkFor,
                part: None,
            },
        };

        let base = vec![bind_1, reloc_1, bind_2, unbind_2, talk_1];
        let mut shuffled = base.clone();
        let rot = shift % shuffled.len();
        shuffled.rotate_left(rot);
        shuffled.reverse();
        let dup_item = base[duplicate_idx % base.len()].clone();
        shuffled.push(dup_item);

        let proj_a = project_anchors(base);
        let proj_b = project_anchors(shuffled);
        prop_assert_eq!(&proj_a, &proj_b);

        // Verify sorting invariants
        prop_assert!(
            proj_a
                .links
                .windows(2)
                .all(|w| w[0].link_id.as_bytes() < w[1].link_id.as_bytes())
        );
        prop_assert_eq!(proj_a.links.len(), 2);
        prop_assert_eq!(proj_a.talk.len(), 1);
        prop_assert_eq!(proj_a.talk[0].state, TalkBindingState::Canonical);
    }

    #[test]
    fn terminal_unbind_and_concurrent_dispute_invariants(
        target_seed in any::<u8>(),
        part_orig in arb_part_anchor(),
        part_reloc_1 in arb_part_anchor(),
        part_reloc_2 in arb_part_anchor(),
    ) {
        let target = ObjectRef::new(hash_from_seed(target_seed), author_from_seed(5));
        let conv = hash_from_seed(30);

        let bind_rec = AnchorRecord {
            id: hash_from_seed(40),
            author: author_from_seed(5),
            conversation: conv,
            after: Vec::new(),
            anchor: AnchorOp::Bind {
                target,
                relation: AnchorRelation::AnchoredToPart,
                part: Some(part_orig.clone()),
            },
        };
        let unbind_rec = AnchorRecord {
            id: hash_from_seed(41),
            author: author_from_seed(5),
            conversation: conv,
            after: vec![bind_rec.id],
            anchor: AnchorOp::Unbind {
                link_id: bind_rec.id,
            },
        };
        // A relocation that causally observes an unbind cannot resurrect the link.
        let late_reloc = AnchorRecord {
            id: hash_from_seed(42),
            author: author_from_seed(5),
            conversation: conv,
            after: vec![unbind_rec.id],
            anchor: AnchorOp::Relocate {
                link_id: bind_rec.id,
                part: part_reloc_1.clone(),
            },
        };

        let proj_terminal = project_anchors([bind_rec.clone(), unbind_rec, late_reloc]);
        prop_assert_eq!(proj_terminal.links.len(), 1);
        prop_assert_eq!(proj_terminal.links[0].state, LinkState::Unbound);
        prop_assert_eq!(proj_terminal.links[0].part.as_ref(), Some(&part_orig));

        // Two concurrent maximal relocations produce Disputed and keep original part.
        let conc_1 = AnchorRecord {
            id: hash_from_seed(43),
            author: author_from_seed(5),
            conversation: conv,
            after: vec![bind_rec.id],
            anchor: AnchorOp::Relocate {
                link_id: bind_rec.id,
                part: part_reloc_1,
            },
        };
        let conc_2 = AnchorRecord {
            id: hash_from_seed(44),
            author: author_from_seed(6),
            conversation: conv,
            after: vec![bind_rec.id],
            anchor: AnchorOp::Relocate {
                link_id: bind_rec.id,
                part: part_reloc_2,
            },
        };
        let proj_disputed = project_anchors([bind_rec, conc_1, conc_2]);
        prop_assert_eq!(proj_disputed.links.len(), 1);
        prop_assert_eq!(proj_disputed.links[0].state, LinkState::Disputed);
        prop_assert_eq!(proj_disputed.links[0].part.as_ref(), Some(&part_orig));
    }

    #[test]
    fn talk_dispute_and_tombstone_idempotence(
        target_seed in 1u8..200u8,
        other_seed in 201u8..=255u8,
        causal_second in any::<bool>(),
    ) {
        let target = ObjectRef::new(hash_from_seed(target_seed), author_from_seed(7));
        let other_target = ObjectRef::new(hash_from_seed(other_seed), author_from_seed(8));
        let conv_a = hash_from_seed(50);
        let conv_b = hash_from_seed(51);

        let talk_a = AnchorRecord {
            id: hash_from_seed(60),
            author: author_from_seed(7),
            conversation: conv_a,
            after: Vec::new(),
            anchor: AnchorOp::Bind {
                target,
                relation: AnchorRelation::TalkFor,
                part: None,
            },
        };
        let talk_b = AnchorRecord {
            id: hash_from_seed(61),
            author: author_from_seed(8),
            conversation: conv_b,
            after: if causal_second { vec![talk_a.id] } else { Vec::new() },
            anchor: AnchorOp::Bind {
                target,
                relation: AnchorRelation::TalkFor,
                part: None,
            },
        };
        let link_live = AnchorRecord {
            id: hash_from_seed(62),
            author: author_from_seed(7),
            conversation: conv_a,
            after: Vec::new(),
            anchor: AnchorOp::Bind {
                target,
                relation: AnchorRelation::About,
                part: None,
            },
        };
        let link_unbound_bind = AnchorRecord {
            id: hash_from_seed(63),
            author: author_from_seed(7),
            conversation: conv_a,
            after: Vec::new(),
            anchor: AnchorOp::Bind {
                target,
                relation: AnchorRelation::DerivedFrom,
                part: None,
            },
        };
        let link_unbound_op = AnchorRecord {
            id: hash_from_seed(64),
            author: author_from_seed(7),
            conversation: conv_a,
            after: vec![link_unbound_bind.id],
            anchor: AnchorOp::Unbind {
                link_id: link_unbound_bind.id,
            },
        };
        let link_other = AnchorRecord {
            id: hash_from_seed(65),
            author: author_from_seed(8),
            conversation: conv_b,
            after: Vec::new(),
            anchor: AnchorOp::Bind {
                target: other_target,
                relation: AnchorRelation::About,
                part: None,
            },
        };

        let mut proj = project_anchors([
            talk_a,
            talk_b,
            link_live.clone(),
            link_unbound_bind.clone(),
            link_unbound_op,
            link_other.clone(),
        ]);
        prop_assert_eq!(proj.talk.len(), 1);
        prop_assert_eq!(proj.talk[0].state, TalkBindingState::Disputed);

        proj.tombstone(&target);
        let after_first = proj.clone();
        proj.tombstone(&target);
        prop_assert_eq!(&proj, &after_first);

        for link in &proj.links {
            if link.link_id == link_live.id {
                prop_assert_eq!(link.state, LinkState::Tombstoned);
            } else if link.link_id == link_unbound_bind.id {
                prop_assert_eq!(link.state, LinkState::Unbound);
            } else if link.link_id == link_other.id {
                prop_assert_eq!(link.state, LinkState::Current);
            }
        }
    }
}
