#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::navigation::{
    Bound, Bounds, Direction, Edge, EdgeKind, NavError, NavGraph, Node, NodeId, NodeKind, Request,
    Truncation, history_for_object, path,
};

#[test]
fn history_for_object_combines_edited_as_and_forked_from() {
    let mut g = NavGraph::new();
    for (id, kind, ts) in [
        ("n1", NodeKind::Note, 1),
        ("v1", NodeKind::Version, 2),
        ("f1", NodeKind::Fork, 3),
        ("n2", NodeKind::Note, 4),
    ] {
        g.insert_node(Node {
            id: NodeId::new(id),
            kind,
            created_at: ts,
            disputed: false,
        })
        .unwrap();
    }
    g.insert_edge(Edge {
        kind: EdgeKind::EditedAs,
        from: NodeId::new("n1"),
        to: NodeId::new("v1"),
        created_at: 10,
        part_anchor: None,
        disputed: false,
    })
    .unwrap();
    g.insert_edge(Edge {
        kind: EdgeKind::ForkedFrom,
        from: NodeId::new("f1"),
        to: NodeId::new("n1"),
        created_at: 20,
        part_anchor: None,
        disputed: false,
    })
    .unwrap();
    // Unrelated References edge should not appear in history.
    g.insert_edge(Edge {
        kind: EdgeKind::References,
        from: NodeId::new("n1"),
        to: NodeId::new("n2"),
        created_at: 15,
        part_anchor: None,
        disputed: false,
    })
    .unwrap();

    let page = history_for_object(
        &g,
        &Request::new(NodeId::new("n1"), 10),
        &|_| true,
        &Bounds::default(),
    )
    .unwrap();
    let ids: Vec<&str> = page.items.iter().map(|s| s.node.id.as_str()).collect();
    assert_eq!(ids, vec!["v1", "f1"]);
}

#[test]
fn path_finds_shortest_handles_same_node_unreachable_and_depth_truncation() {
    let mut g = NavGraph::new();
    for id in ["a", "b", "c", "d", "iso"] {
        g.insert_node(Node {
            id: NodeId::new(id),
            kind: NodeKind::Note,
            created_at: 1,
            disputed: false,
        })
        .unwrap();
    }
    for (from, to, ts) in [("a", "b", 1), ("b", "c", 2), ("c", "d", 3)] {
        g.insert_edge(Edge {
            kind: EdgeKind::References,
            from: NodeId::new(from),
            to: NodeId::new(to),
            created_at: ts,
            part_anchor: None,
            disputed: false,
        })
        .unwrap();
    }

    let bounds = Bounds::default();
    let req = Request::new(NodeId::new("a"), 10).with_direction(Direction::Out);

    let same = path(&g, &req, &NodeId::new("a"), 4, &|_| true, &bounds).unwrap();
    assert_eq!(same.steps.as_ref().map(Vec::len), Some(0));
    assert_eq!(same.truncated, None);

    let found = path(&g, &req, &NodeId::new("d"), 4, &|_| true, &bounds).unwrap();
    assert_eq!(found.steps.as_ref().map(Vec::len), Some(3));
    assert_eq!(found.truncated, None);

    let cut = path(&g, &req, &NodeId::new("d"), 2, &|_| true, &bounds).unwrap();
    assert!(cut.steps.is_none());
    assert_eq!(
        cut.truncated,
        Some(Truncation {
            bound: Bound::Depth,
            limit: 2,
        })
    );

    let none = path(&g, &req, &NodeId::new("iso"), 4, &|_| true, &bounds).unwrap();
    assert!(none.steps.is_none());
    assert_eq!(none.truncated, None);

    assert_eq!(
        path(&g, &req, &NodeId::new("missing"), 4, &|_| true, &bounds),
        Err(NavError::NotFound)
    );
}
