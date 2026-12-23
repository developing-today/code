#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::navigation::{
    Bound, Bounds, Direction, Edge, EdgeKind, NavCursor, NavError, NavGraph, Node, NodeId,
    NodeKind, Request, Truncation, neighbors,
};

fn star_graph(count: usize) -> NavGraph {
    let mut g = NavGraph::new();
    g.insert_node(Node {
        id: NodeId::new("hub"),
        kind: NodeKind::Note,
        created_at: 0,
        disputed: false,
    })
    .unwrap();
    for i in 0..count {
        let id = format!("leaf-{i:02}");
        g.insert_node(Node {
            id: NodeId::new(id.clone()),
            kind: NodeKind::Note,
            created_at: (i + 1) as u64,
            disputed: false,
        })
        .unwrap();
        g.insert_edge(Edge {
            kind: EdgeKind::References,
            from: NodeId::new("hub"),
            to: NodeId::new(id),
            created_at: (i + 1) as u64,
            part_anchor: None,
            disputed: false,
        })
        .unwrap();
    }
    g
}

#[test]
fn cursor_pagination_resumes_cleanly_and_enforces_binding_and_generation() {
    let g = star_graph(5);
    let bounds = Bounds::default();

    let req1 = Request::new(NodeId::new("hub"), 2)
        .with_direction(Direction::Out)
        .with_authority_generation(7);
    let p1 = neighbors(&g, &req1, &|_| true, &bounds).unwrap();
    assert_eq!(p1.items.len(), 2);
    assert!(!p1.is_end());
    let cursor = p1.next.clone().unwrap();

    // Resuming under same generation succeeds.
    let p2 = neighbors(&g, &req1.clone().after(cursor.clone()), &|_| true, &bounds).unwrap();
    assert_eq!(p2.items.len(), 2);
    let p3 = neighbors(
        &g,
        &req1.clone().after(p2.next.clone().unwrap()),
        &|_| true,
        &bounds,
    )
    .unwrap();
    assert_eq!(p3.items.len(), 1);
    assert!(p3.is_end());

    // Different authority generation yields CursorExpired.
    let stale_req = Request::new(NodeId::new("hub"), 2)
        .with_direction(Direction::Out)
        .with_authority_generation(8)
        .after(cursor.clone());
    assert_eq!(
        neighbors(&g, &stale_req, &|_| true, &bounds),
        Err(NavError::CursorExpired)
    );

    // Different direction/filter yields InvalidCursor.
    let wrong_req = Request::new(NodeId::new("hub"), 2)
        .with_direction(Direction::Both)
        .with_authority_generation(7)
        .after(cursor);
    assert_eq!(
        neighbors(&g, &wrong_req, &|_| true, &bounds),
        Err(NavError::InvalidCursor)
    );

    // Malformed bytes yield InvalidCursor.
    let bad_cursor = NavCursor::from_bytes(vec![0xFF, 0x00, 0x01]);
    assert_eq!(
        neighbors(&g, &req1.after(bad_cursor), &|_| true, &bounds),
        Err(NavError::InvalidCursor)
    );
}

#[test]
fn bounds_max_results_cuts_page_with_explicit_truncation() {
    let g = star_graph(5);
    let bounds = Bounds {
        max_fanout: 100,
        max_results: 3,
        max_depth: 6,
        max_page_size: 10,
    };
    let page = neighbors(
        &g,
        &Request::new(NodeId::new("hub"), 10).with_direction(Direction::Out),
        &|_| true,
        &bounds,
    )
    .unwrap();
    assert_eq!(page.items.len(), 3);
    assert_eq!(
        page.truncated,
        Some(Truncation {
            bound: Bound::Results,
            limit: 3,
        })
    );
}
