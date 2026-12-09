#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::navigation::{
    Edge, EdgeKind, NAV_CURSOR_VERSION, NodeId, NodeKind, PartAnchorRef,
};

#[test]
fn node_kind_all_names_and_is_object() {
    assert_eq!(NAV_CURSOR_VERSION, 2);
    assert_eq!(NodeKind::ALL.len(), 8);
    for kind in NodeKind::ALL {
        assert!(!kind.name().is_empty());
        assert_eq!(kind.is_object(), kind != NodeKind::Actor);
    }
    assert_eq!(NodeKind::ChatThread.name(), "chat-thread");
    assert_eq!(NodeKind::Actor.name(), "actor");
}

#[test]
fn edge_kind_allows_matrix_and_backlinks_set() {
    assert_eq!(EdgeKind::ALL.len(), 11);
    assert_eq!(EdgeKind::BACKLINKS.len(), 7);

    assert!(EdgeKind::References.allows(NodeKind::Note, NodeKind::Post));
    assert!(!EdgeKind::References.allows(NodeKind::Note, NodeKind::Actor));
    assert!(!EdgeKind::References.allows(NodeKind::Post, NodeKind::Note));

    assert!(EdgeKind::SharedAs.allows(NodeKind::Note, NodeKind::Post));
    assert!(!EdgeKind::SharedAs.allows(NodeKind::Post, NodeKind::Note));

    assert!(EdgeKind::Contains.allows(NodeKind::Board, NodeKind::Post));
    assert!(EdgeKind::Contains.allows(NodeKind::Post, NodeKind::Reply));
    assert!(!EdgeKind::Contains.allows(NodeKind::Board, NodeKind::Reply));

    assert!(EdgeKind::AuthoredBy.allows(NodeKind::Note, NodeKind::Actor));
    assert!(!EdgeKind::AuthoredBy.allows(NodeKind::Actor, NodeKind::Actor));

    assert!(EdgeKind::EditedAs.allows(NodeKind::Note, NodeKind::Version));
    assert!(!EdgeKind::EditedAs.allows(NodeKind::Version, NodeKind::Version));

    assert!(EdgeKind::ForkedFrom.allows(NodeKind::Fork, NodeKind::Note));
    assert!(EdgeKind::Mentions.allows(NodeKind::Note, NodeKind::Actor));
    assert!(!EdgeKind::Mentions.allows(NodeKind::Actor, NodeKind::Note));

    assert!(!EdgeKind::BACKLINKS.contains(&EdgeKind::Contains));
    assert!(!EdgeKind::BACKLINKS.contains(&EdgeKind::AuthoredBy));
    assert!(!EdgeKind::BACKLINKS.contains(&EdgeKind::EditedAs));
    assert!(!EdgeKind::BACKLINKS.contains(&EdgeKind::ForkedFrom));
}

#[test]
fn edge_id_reflects_plain_and_part_anchor_metadata() {
    let plain = Edge {
        kind: EdgeKind::References,
        from: NodeId::new("n1"),
        to: NodeId::new("n2"),
        created_at: 10,
        part_anchor: None,
        disputed: false,
    };
    assert_eq!(plain.id(), "references:n1>n2");

    let anchored = Edge {
        kind: EdgeKind::AnchoredTo,
        from: NodeId::new("t1"),
        to: NodeId::new("n1"),
        created_at: 11,
        part_anchor: Some(PartAnchorRef {
            revision: "aa".repeat(32),
            selector: "pa1:line:1".to_owned(),
        }),
        disputed: true,
    };
    let id = anchored.id();
    assert!(id.starts_with("anchored-to:t1>n1@"));
    assert!(id.ends_with("#pa1:line:1:disputed=true"));
}
