//! Spec-derived test table: Navigation Wire JSON API & Renderer (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/graph/navigation_wire.rs`.
//!
//! - `node_kind`, `edge_kind`, and `direction` parse canonical kebab-case
//!   names and reject unknown strings with `None`.
//! - `WireGraph::build` constructs a typed `NavGraph` and reports unknown
//!   kinds or invalid edges via `WireGraphError`; `WireGraph::can_see` hides
//!   nodes in `hidden`.
//! - `execute`, `execute_json`, `to_json`, and `render_text` return structured
//!   `WireResponse::Page`, `WireResponse::Path`, and `WireResponse::Error`
//!   (`NotFound`, `BadRequest`, `InvalidCursor`).
//!
//! Coverage statement: covers `DEFAULT_PAGE_SIZE`, `node_kind`, `edge_kind`,
//! `direction`, `WireNode`, `WireEdge`, `WireGraph`, `WireOp`, `WireRequest`,
//! `WireResponse`, `WireErrorCode`, `execute`, `execute_json`, `to_json`, and
//! `render_text`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::graph::navigation::{Bounds, Direction, EdgeKind, NodeId, NodeKind};
use id_core::graph::navigation_wire::{
    DEFAULT_PAGE_SIZE, WireEdge, WireErrorCode, WireGraph, WireNode, WireOp, WireRequest,
    WireResponse, direction, edge_kind, execute, execute_json, node_kind, render_text, to_json,
};

fn sample_wire_graph() -> WireGraph {
    WireGraph {
        nodes: vec![
            WireNode {
                id: "n1".to_owned(),
                kind: "note".to_owned(),
                created_at: 10,
            },
            WireNode {
                id: "n2".to_owned(),
                kind: "note".to_owned(),
                created_at: 20,
            },
            WireNode {
                id: "secret".to_owned(),
                kind: "note".to_owned(),
                created_at: 30,
            },
        ],
        edges: vec![
            WireEdge {
                kind: "references".to_owned(),
                from: "n1".to_owned(),
                to: "n2".to_owned(),
                created_at: 100,
                part_anchor: None,
                disputed: false,
            },
            WireEdge {
                kind: "references".to_owned(),
                from: "n1".to_owned(),
                to: "secret".to_owned(),
                created_at: 200,
                part_anchor: None,
                disputed: false,
            },
        ],
        disputed_threads: vec![],
        hidden: BTreeSet::from(["secret".to_owned()]),
    }
}

#[test]
fn wire_parser_helpers_table() {
    assert_eq!(DEFAULT_PAGE_SIZE, 20);
    assert_eq!(node_kind("note"), Some(NodeKind::Note));
    assert_eq!(node_kind("chat-thread"), Some(NodeKind::ChatThread));
    assert_eq!(node_kind("unknown"), None);

    assert_eq!(edge_kind("references"), Some(EdgeKind::References));
    assert_eq!(edge_kind("authored-by"), Some(EdgeKind::AuthoredBy));
    assert_eq!(edge_kind("bogus"), None);

    assert_eq!(direction("out"), Some(Direction::Out));
    assert_eq!(direction("in"), Some(Direction::In));
    assert_eq!(direction("both"), Some(Direction::Both));
    assert_eq!(direction("sideways"), None);
}

#[test]
fn wire_graph_execute_json_and_error_codes_table() {
    let wg = sample_wire_graph();
    let nav = wg.build().unwrap();
    assert!(wg.can_see(&NodeId::new("n1")));
    assert!(!wg.can_see(&NodeId::new("secret")));

    let bounds = Bounds::default();
    let can_see = |id: &NodeId| wg.can_see(id);

    // Neighbors of n1 only exposes visible n2 (not hidden secret)
    let req = WireRequest::new(WireOp::Neighbors, "n1");
    let resp = execute(&nav, &req, &can_see, &bounds);
    match &resp {
        WireResponse::Page { items, next, .. } => {
            assert_eq!(items.len(), 1);
            assert!(next.is_none());
        }
        other => panic!("expected Page, got {other:?}"),
    }
    let json_str = to_json(&resp);
    assert!(json_str.contains("\"page\""));
    let text = render_text(&resp);
    assert!(text.contains("n2"));

    // Hidden target returns NotFound
    let hidden_resp = execute(
        &nav,
        &WireRequest::new(WireOp::Neighbors, "secret"),
        &can_see,
        &bounds,
    );
    assert!(matches!(
        hidden_resp,
        WireResponse::Error {
            code: WireErrorCode::NotFound,
            ..
        }
    ));

    // Path without `to` returns BadRequest
    let bad_path = execute(
        &nav,
        &WireRequest::new(WireOp::Path, "n1"),
        &can_see,
        &bounds,
    );
    assert!(matches!(
        bad_path,
        WireResponse::Error {
            code: WireErrorCode::BadRequest,
            ..
        }
    ));

    // Unreadable JSON returns bad-request error JSON
    let bad_json = execute_json(&nav, "{not-json", &can_see, &bounds);
    assert!(bad_json.contains("bad-request"));
}
