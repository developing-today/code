#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::navigation::Bounds;
use id_core::graph::navigation_wire::{
    WireBound, WireEdge, WireErrorCode, WireGraph, WireNode, WireOp, WireRequest, WireResponse,
    execute,
};

#[test]
fn cursor_paging_and_invalid_cursor_errors() {
    let mut nodes = vec![WireNode {
        id: "hub".to_owned(),
        kind: "note".to_owned(),
        created_at: 1,
    }];
    let mut edges = Vec::new();
    for i in 1..=3_u64 {
        let id = format!("n{i}");
        nodes.push(WireNode {
            id: id.clone(),
            kind: "note".to_owned(),
            created_at: i + 1,
        });
        edges.push(WireEdge {
            kind: "references".to_owned(),
            from: "hub".to_owned(),
            to: id,
            created_at: 10 + i,
            part_anchor: None,
            disputed: false,
        });
    }
    let graph = WireGraph {
        nodes,
        edges,
        ..WireGraph::default()
    }
    .build()
    .unwrap();
    let allow_all = |_: &id_core::graph::navigation::NodeId| true;

    let mut req = WireRequest::new(WireOp::Neighbors, "hub");
    req.page_size = Some(2);
    let WireResponse::Page { items, next, .. } =
        execute(&graph, &req, &allow_all, &Bounds::default())
    else {
        panic!("expected page");
    };
    assert_eq!(items.len(), 2);
    let cursor = next.unwrap();

    // Resume page 2.
    req.cursor = Some(cursor.clone());
    let WireResponse::Page { items, next, .. } =
        execute(&graph, &req, &allow_all, &Bounds::default())
    else {
        panic!("expected page");
    };
    assert_eq!(items.len(), 1);
    assert!(next.is_none());

    // Malformed base64 cursor -> InvalidCursor.
    let mut bad_b64 = WireRequest::new(WireOp::Neighbors, "hub");
    bad_b64.cursor = Some("!!!not-base64!!!".to_owned());
    assert!(matches!(
        execute(&graph, &bad_b64, &allow_all, &Bounds::default()),
        WireResponse::Error {
            code: WireErrorCode::InvalidCursor,
            ..
        }
    ));

    // Cross-op cursor reuse -> InvalidCursor.
    let mut wrong_op = WireRequest::new(WireOp::Backlinks, "hub");
    wrong_op.cursor = Some(cursor);
    assert!(matches!(
        execute(&graph, &wrong_op, &allow_all, &Bounds::default()),
        WireResponse::Error {
            code: WireErrorCode::InvalidCursor,
            ..
        }
    ));

    // Tight max_results bound sets WireBound::Results.
    let mut tight_req = WireRequest::new(WireOp::Neighbors, "hub");
    tight_req.page_size = Some(5);
    let tight_bounds = Bounds {
        max_results: 2,
        ..Bounds::default()
    };
    let WireResponse::Page {
        items, truncated, ..
    } = execute(&graph, &tight_req, &allow_all, &tight_bounds)
    else {
        panic!("expected page");
    };
    assert_eq!(items.len(), 2);
    assert_eq!(truncated.unwrap().bound, WireBound::Results);
}
