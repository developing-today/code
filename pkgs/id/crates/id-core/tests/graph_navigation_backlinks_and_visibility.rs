//! Host-side Rust integration tests for `id_core::graph::navigation` (`backlinks`, `NavGraph`).
//! Operates above the Wasm32 guest ABI (`pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::navigation::{
    Bounds, Direction, Edge, EdgeKind, NavGraph, Node, NodeId, NodeKind, Request, backlinks,
};

#[test]
fn backlinks_returns_only_incoming_backlink_kinds_and_ignores_direction() {
    let mut g = NavGraph::new();
    for (id, kind) in [
        ("board", NodeKind::Board),
        ("post", NodeKind::Post),
        ("note1", NodeKind::Note),
        ("note2", NodeKind::Note),
        ("thread", NodeKind::ChatThread),
    ] {
        g.insert_node(Node {
            id: NodeId::new(id),
            kind,
            created_at: 1,
            disputed: false,
        })
        .unwrap();
    }
    // Structural Contains (not a backlink)
    g.insert_edge(Edge {
        kind: EdgeKind::Contains,
        from: NodeId::new("board"),
        to: NodeId::new("post"),
        created_at: 5,
        part_anchor: None,
        disputed: false,
    })
    .unwrap();
    // Backlinks pointing at post
    g.insert_edge(Edge {
        kind: EdgeKind::References,
        from: NodeId::new("note1"),
        to: NodeId::new("post"),
        created_at: 10,
        part_anchor: None,
        disputed: false,
    })
    .unwrap();
    g.insert_edge(Edge {
        kind: EdgeKind::Discusses,
        from: NodeId::new("thread"),
        to: NodeId::new("post"),
        created_at: 20,
        part_anchor: None,
        disputed: false,
    })
    .unwrap();
    // Outgoing from post (not a backlink)
    g.insert_edge(Edge {
        kind: EdgeKind::Mentions,
        from: NodeId::new("post"),
        to: NodeId::new("note2"),
        created_at: 30,
        part_anchor: None,
        disputed: false,
    })
    .unwrap();

    let bounds = Bounds::default();
    let allow_all = |_: &NodeId| true;
    let req = Request::new(NodeId::new("post"), 10).with_direction(Direction::Out);
    let page = backlinks(&g, &req, &allow_all, &bounds).unwrap();
    let sources: Vec<&str> = page.items.iter().map(|s| s.node.id.as_str()).collect();
    assert_eq!(sources, vec!["note1", "thread"]);

    let narrowed = backlinks(
        &g,
        &Request::new(NodeId::new("post"), 10).with_edge_kinds([EdgeKind::Discusses]),
        &allow_all,
        &bounds,
    )
    .unwrap();
    assert_eq!(
        narrowed
            .items
            .iter()
            .map(|s| s.node.id.as_str())
            .collect::<Vec<_>>(),
        vec!["thread"]
    );

    let hide_thread = |id: &NodeId| id.as_str() != "thread";
    let visible = backlinks(
        &g,
        &Request::new(NodeId::new("post"), 10),
        &hide_thread,
        &bounds,
    )
    .unwrap();
    assert_eq!(
        visible
            .items
            .iter()
            .map(|s| s.node.id.as_str())
            .collect::<Vec<_>>(),
        vec!["note1"]
    );
}
