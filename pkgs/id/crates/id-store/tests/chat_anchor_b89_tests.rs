#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::chat_anchor::{
    AnchorError, AnchorRecord, AnchorRelation, CHAT_ANCHOR_KIND, ChatAnchor, LinkState, ObjectRef,
    PartAnchor, PartSelector, check_chat_anchor, is_chat_anchor_kind, project_anchors,
};
use p2panda_core::Hash;

#[test]
fn part_selector_and_anchor_v1_roundtrip() {
    let rev = Hash::digest(b"rev-1");
    let selector = PartSelector::TextRange {
        part_id: "body".to_owned(),
        start: 10,
        end: 25,
    };
    selector.check().unwrap();
    let encoded = selector.encode_v1(&rev);
    let (parsed_rev, parsed_sel) = PartSelector::parse_v1(&encoded).unwrap();
    assert_eq!(parsed_rev, rev);
    assert_eq!(parsed_sel, selector);

    let anchor = PartAnchor {
        origin_revision_id: rev,
        selector: PartSelector::Block {
            part_id: "doc".to_owned(),
            block_id: "b1".to_owned(),
        },
    };
    anchor.check().unwrap();
    let roundtrip = PartAnchor::parse_v1(&anchor.encode_v1()).unwrap();
    assert_eq!(roundtrip, anchor);
}

#[test]
fn chat_anchor_bind_enforces_part_requirement_and_kind_check() {
    assert!(is_chat_anchor_kind(CHAT_ANCHOR_KIND));
    assert!(AnchorRelation::AnchoredToPart.needs_part());
    assert!(!AnchorRelation::About.needs_part());

    let target = ObjectRef::new(Hash::digest(b"obj-1"), [2u8; 32]);
    assert!(ChatAnchor::bind(target, AnchorRelation::AnchoredToPart, None).is_err());

    let about = ChatAnchor::bind(target, AnchorRelation::About, None).unwrap();
    check_chat_anchor(CHAT_ANCHOR_KIND, &about).unwrap();
    assert!(matches!(
        check_chat_anchor("wrong.kind", &about),
        Err(AnchorError::KindMismatch { .. })
    ));
}

#[test]
fn project_anchors_tracks_bind_unbind_and_tombstone() {
    let target = ObjectRef::new(Hash::digest(b"obj-2"), [3u8; 32]);
    let conv = Hash::digest(b"conv-1");
    let bind_id = Hash::digest(b"bind-1");
    let unbind_id = Hash::digest(b"unbind-1");

    let bind = ChatAnchor::bind(target, AnchorRelation::About, None).unwrap();
    let unbind = ChatAnchor::unbind(bind_id);

    let mut proj = project_anchors(vec![
        AnchorRecord {
            id: bind_id,
            author: [3u8; 32],
            conversation: conv,
            after: vec![],
            anchor: bind.op.clone(),
        },
        AnchorRecord {
            id: unbind_id,
            author: [3u8; 32],
            conversation: conv,
            after: vec![bind_id],
            anchor: unbind.op,
        },
    ]);
    assert_eq!(proj.links.len(), 1);
    assert_eq!(proj.links[0].state, LinkState::Unbound);

    // Production guard (chat_anchor.rs AnchorProjection::tombstone): an
    // already-Unbound link is NOT tombstoned.
    proj.tombstone(&target);
    assert_eq!(proj.links[0].state, LinkState::Unbound);

    // A still-bound link IS tombstoned.
    let mut bound_proj = project_anchors(vec![AnchorRecord {
        id: bind_id,
        author: [3u8; 32],
        conversation: conv,
        after: vec![],
        anchor: bind.op,
    }]);
    bound_proj.tombstone(&target);
    assert_eq!(bound_proj.links[0].state, LinkState::Tombstoned);
}
