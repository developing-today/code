#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::navigation::{
    Bounds, Direction, Edge, EdgeKind, NavError, NavGraph, Node, NodeId, NodeKind, Request,
    neighbors,
};

fn build_graph() -> NavGraph {
    let mut g = NavGraph::new();
    for (id, kind, ts) in [
        ("n1", NodeKind::Note, 1),
        ("n2", NodeKind::Note, 2),
        ("n3", NodeKind::Note, 3),
        ("a1", NodeKind::Actor, 4),
    ] {
        g.insert_node(Node {
            id: NodeId::new(id),
            kind,
            created_at: ts,
            disputed: false,
        })
        .unwrap();
    }
    for (kind, from, to, ts) in [
        (EdgeKind::References, "n1", "n2", 10),
        (EdgeKind::AuthoredBy, "n1", "a1", 20),
        (EdgeKind::References, "n3", "n1", 15),
    ] {
        g.insert_edge(Edge {
            kind,
            from: NodeId::new(from),
            to: NodeId::new(to),
            created_at: ts,
            part_anchor: None,
            disputed: false,
        })
        .unwrap();
    }
    g
}

#[test]
fn neighbors_respects_direction_edge_kinds_and_visibility() {
    let g = build_graph();
    let bounds = Bounds::default();
    let allow_all = |_id: &NodeId| true;

    let both = neighbors(
        &g,
        &Request::new(NodeId::new("n1"), 10),
        &allow_all,
        &bounds,
    )
    .unwrap();
    let ids: Vec<&str> = both.items.iter().map(|s| s.node.id.as_str()).collect();
    assert_eq!(ids, vec!["n2", "n3", "a1"]);

    let out = neighbors(
        &g,
        &Request::new(NodeId::new("n1"), 10).with_direction(Direction::Out),
        &allow_all,
        &bounds,
    )
    .unwrap();
    assert_eq!(
        out.items
            .iter()
            .map(|s| s.node.id.as_str())
            .collect::<Vec<_>>(),
        vec!["n2", "a1"]
    );

    let incoming = neighbors(
        &g,
        &Request::new(NodeId::new("n1"), 10).with_direction(Direction::In),
        &allow_all,
        &bounds,
    )
    .unwrap();
    assert_eq!(
        incoming
            .items
            .iter()
            .map(|s| s.node.id.as_str())
            .collect::<Vec<_>>(),
        vec!["n3"]
    );

    let filtered = neighbors(
        &g,
        &Request::new(NodeId::new("n1"), 10).with_edge_kinds([EdgeKind::AuthoredBy]),
        &allow_all,
        &bounds,
    )
    .unwrap();
    assert_eq!(
        filtered
            .items
            .iter()
            .map(|s| s.node.id.as_str())
            .collect::<Vec<_>>(),
        vec!["a1"]
    );

    let hide_n3 = |id: &NodeId| id.as_str() != "n3";
    let hidden = neighbors(&g, &Request::new(NodeId::new("n1"), 10), &hide_n3, &bounds).unwrap();
    assert_eq!(
        hidden
            .items
            .iter()
            .map(|s| s.node.id.as_str())
            .collect::<Vec<_>>(),
        vec!["n2", "a1"]
    );

    let hide_target = |id: &NodeId| id.as_str() != "n1";
    assert_eq!(
        neighbors(
            &g,
            &Request::new(NodeId::new("n1"), 10),
            &hide_target,
            &bounds
        ),
        Err(NavError::NotFound)
    );
    assert_eq!(
        neighbors(
            &g,
            &Request::new(NodeId::new("unknown"), 10),
            &allow_all,
            &bounds
        ),
        Err(NavError::NotFound)
    );
}
