//! Spec-derived test table: Typed Navigation Graph & Cursors (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/graph/navigation.rs`.
//!
//! - `NodeKind::ALL` (8 kinds) and `EdgeKind::ALL` (11 kinds) have unique
//!   kebab-case names; `NodeKind::is_object` is false only for `Actor`.
//! - `NavGraph::insert_node` and `insert_edge` enforce unique node IDs
//!   (`DuplicateNode`), endpoint existence (`MissingEndpoint`), typed
//!   relationships (`UntypedRelationship`), and duplicate edge rejection.
//! - `neighbors`, `backlinks`, and `path` honor visibility predicates
//!   (`NavError::NotFound` for invisible/missing targets), deterministic
//!   `(created_at, id)` paging via `NavCursor`, and authority generation
//!   checks (`NavError::CursorExpired`).
//!
//! Coverage statement: covers `NodeKind`, `EdgeKind`, `NodeId`, `Node`,
//! `Edge`, `GraphError`, `NavGraph`, `Direction`, `Bounds`, `Request`,
//! `NavError`, `neighbors`, `backlinks`, and `path`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::graph::navigation::{
    Bounds, Direction, Edge, EdgeKind, GraphError, NAV_CURSOR_VERSION, NavError, NavGraph, Node,
    NodeId, NodeKind, Request, backlinks, neighbors, path,
};

fn node(id: &str, kind: NodeKind, created_at: u64) -> Node {
    Node {
        id: NodeId::new(id),
        kind,
        created_at,
        disputed: false,
    }
}

fn edge(kind: EdgeKind, from: &str, to: &str, created_at: u64) -> Edge {
    Edge {
        kind,
        from: NodeId::new(from),
        to: NodeId::new(to),
        created_at,
        part_anchor: None,
        disputed: false,
    }
}

#[test]
fn node_and_edge_kind_catalog_table() {
    assert_eq!(NAV_CURSOR_VERSION, 2);
    assert_eq!(NodeKind::ALL.len(), 8);
    assert_eq!(EdgeKind::ALL.len(), 11);

    let node_names: BTreeSet<&str> = NodeKind::ALL.iter().map(|k| k.name()).collect();
    assert_eq!(node_names.len(), NodeKind::ALL.len());

    for k in NodeKind::ALL {
        assert_eq!(k.is_object(), k != NodeKind::Actor);
    }

    let edge_names: BTreeSet<&str> = EdgeKind::ALL.iter().map(|k| k.name()).collect();
    assert_eq!(edge_names.len(), EdgeKind::ALL.len());

    // Typed relationship checks
    assert!(EdgeKind::AuthoredBy.allows(NodeKind::Note, NodeKind::Actor));
    assert!(!EdgeKind::AuthoredBy.allows(NodeKind::Actor, NodeKind::Note));
    assert!(EdgeKind::Contains.allows(NodeKind::Board, NodeKind::Post));
    assert!(!EdgeKind::Contains.allows(NodeKind::Note, NodeKind::Actor));
}

#[test]
fn graph_insertion_errors_and_paging_cursor_table() {
    let mut g = NavGraph::new();
    g.insert_node(node("n1", NodeKind::Note, 10)).unwrap();
    g.insert_node(node("n2", NodeKind::Note, 20)).unwrap();
    g.insert_node(node("n3", NodeKind::Note, 30)).unwrap();
    g.insert_node(node("alice", NodeKind::Actor, 5)).unwrap();

    assert_eq!(
        g.insert_node(node("n1", NodeKind::Note, 10)),
        Err(GraphError::DuplicateNode(NodeId::new("n1")))
    );
    assert_eq!(
        g.insert_edge(edge(EdgeKind::References, "n1", "missing", 15)),
        Err(GraphError::MissingEndpoint(NodeId::new("missing")))
    );
    assert!(matches!(
        g.insert_edge(edge(EdgeKind::AuthoredBy, "alice", "n1", 15)),
        Err(GraphError::UntypedRelationship { .. })
    ));

    g.insert_edge(edge(EdgeKind::References, "n1", "n2", 100))
        .unwrap();
    g.insert_edge(edge(EdgeKind::References, "n1", "n3", 200))
        .unwrap();
    g.insert_edge(edge(EdgeKind::References, "n2", "n3", 300))
        .unwrap();
    assert_eq!(g.node_count(), 4);
    assert_eq!(g.edge_count(), 3);

    let see_all = |_: &NodeId| true;
    let bounds = Bounds::default();

    // Paging neighbors of n1 (out) with page_size 1
    let req1 = Request::new(NodeId::new("n1"), 1)
        .with_direction(Direction::Out)
        .with_authority_generation(1);
    let page1 = neighbors(&g, &req1, &see_all, &bounds).unwrap();
    assert_eq!(page1.items.len(), 1);
    assert_eq!(page1.items[0].node.id, NodeId::new("n2"));
    assert!(!page1.is_end());

    let cursor = page1.next.clone().unwrap();
    let page2 = neighbors(&g, &req1.clone().after(cursor.clone()), &see_all, &bounds).unwrap();
    assert_eq!(page2.items.len(), 1);
    assert_eq!(page2.items[0].node.id, NodeId::new("n3"));
    assert!(page2.is_end());

    // Authority generation mismatch -> CursorExpired
    let stale_req = Request::new(NodeId::new("n1"), 1)
        .with_direction(Direction::Out)
        .with_authority_generation(2)
        .after(cursor);
    assert_eq!(
        neighbors(&g, &stale_req, &see_all, &bounds),
        Err(NavError::CursorExpired)
    );

    // Backlinks to n3 returns n1 and n2
    let bl = backlinks(&g, &Request::new(NodeId::new("n3"), 10), &see_all, &bounds).unwrap();
    assert_eq!(bl.items.len(), 2);

    // Invisible target returns NotFound
    let hide_n3 = |id: &NodeId| id.as_str() != "n3";
    assert_eq!(
        backlinks(&g, &Request::new(NodeId::new("n3"), 10), &hide_n3, &bounds),
        Err(NavError::NotFound)
    );

    // Shortest path n1 -> n3 is 1 direct step
    let p_res = path(
        &g,
        &Request::new(NodeId::new("n1"), 10).with_direction(Direction::Out),
        &NodeId::new("n3"),
        4,
        &see_all,
        &bounds,
    )
    .unwrap();
    assert_eq!(p_res.steps.unwrap().len(), 1);
}
