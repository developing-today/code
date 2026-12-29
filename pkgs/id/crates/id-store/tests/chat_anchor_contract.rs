#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::chat_anchor::{
    AnchorOp, AnchorRecord, AnchorRelation, CHAT_ANCHOR_KIND, ChatAnchor, LinkState, ObjectRef,
    PartAnchor, PartSelector, check_chat_anchor, is_chat_anchor_kind, project_anchors,
};
use p2panda_core::Hash;

#[test]
fn part_selector_v1_round_trip_and_chat_anchor_validation() {
    assert!(is_chat_anchor_kind(CHAT_ANCHOR_KIND));
    assert!(!is_chat_anchor_kind("chat.other.v1"));
    assert!(AnchorRelation::AnchoredToPart.needs_part());
    assert!(!AnchorRelation::About.needs_part());

    let rev = Hash::digest(b"revision-1");
    let selector = PartSelector::TextRange {
        part_id: "body".to_owned(),
        start: 4,
        end: 12,
    };
    selector.check().unwrap();

    let encoded = selector.encode_v1(&rev);
    let (decoded_rev, decoded_sel) = PartSelector::parse_v1(&encoded).unwrap();
    assert_eq!(decoded_rev, rev);
    assert_eq!(decoded_sel, selector);

    let part = PartAnchor {
        origin_revision_id: rev,
        selector,
    };
    let target = ObjectRef::new(Hash::digest(b"doc-1"), [1u8; 32]);
    let anchor = ChatAnchor::bind(target, AnchorRelation::AnchoredToPart, Some(part)).unwrap();
    assert!(check_chat_anchor(CHAT_ANCHOR_KIND, &anchor).is_ok());
    assert!(check_chat_anchor("wrong.kind", &anchor).is_err());

    assert!(ChatAnchor::bind(target, AnchorRelation::AnchoredToPart, None).is_err());
}

#[test]
fn project_anchors_folds_bind_and_tombstones_target() {
    let target = ObjectRef::new(Hash::digest(b"doc-2"), [2u8; 32]);
    let bind_id = Hash::digest(b"bind-1");
    let conv = Hash::digest(b"conv-1");

    let mut projection = project_anchors([AnchorRecord {
        id: bind_id,
        author: [2u8; 32],
        conversation: conv,
        after: Vec::new(),
        anchor: AnchorOp::Bind {
            target,
            relation: AnchorRelation::About,
            part: None,
        },
    }]);

    assert_eq!(projection.links.len(), 1);
    assert_eq!(projection.links[0].link_id, bind_id);
    assert_eq!(projection.links[0].state, LinkState::Current);

    projection.tombstone(&target);
    assert_eq!(projection.links[0].state, LinkState::Tombstoned);
}
