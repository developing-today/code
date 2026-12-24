#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::navigation::Bounds;
use id_core::graph::navigation_wire::{
    WireErrorCode, WireGraph, WireNode, WireOp, WireRequest, WireResponse, execute, execute_json,
};

#[test]
fn execute_json_handles_valid_and_invalid_requests_consistently() {
    let wg = WireGraph {
        nodes: vec![WireNode {
            id: "a".to_owned(),
            kind: "note".to_owned(),
            created_at: 1,
        }],
        ..WireGraph::default()
    };
    let graph = wg.build().unwrap();
    let allow_all = |_: &id_core::graph::navigation::NodeId| true;

    let bad_json = execute_json(&graph, "{not valid json", &allow_all, &Bounds::default());
    let parsed: WireResponse = serde_json::from_str(&bad_json).unwrap();
    assert!(matches!(
        parsed,
        WireResponse::Error {
            code: WireErrorCode::BadRequest,
            ..
        }
    ));

    let valid_json = r#"{"op":"neighbors","target":"a"}"#;
    let out = execute_json(&graph, valid_json, &allow_all, &Bounds::default());
    let parsed: WireResponse = serde_json::from_str(&out).unwrap();
    assert!(matches!(parsed, WireResponse::Page { items, .. } if items.is_empty()));

    // Unknown edge kind and unknown direction -> BadRequest.
    let mut bad_edge = WireRequest::new(WireOp::Neighbors, "a");
    bad_edge.edge_kinds = Some(vec!["no-such-edge".to_owned()]);
    assert!(matches!(
        execute(&graph, &bad_edge, &allow_all, &Bounds::default()),
        WireResponse::Error {
            code: WireErrorCode::BadRequest,
            ..
        }
    ));

    let mut bad_dir = WireRequest::new(WireOp::Neighbors, "a");
    bad_dir.direction = Some("diagonal".to_owned());
    assert!(matches!(
        execute(&graph, &bad_dir, &allow_all, &Bounds::default()),
        WireResponse::Error {
            code: WireErrorCode::BadRequest,
            ..
        }
    ));

    // Missing target -> NotFound.
    let missing = WireRequest::new(WireOp::Neighbors, "ghost");
    assert!(matches!(
        execute(&graph, &missing, &allow_all, &Bounds::default()),
        WireResponse::Error {
            code: WireErrorCode::NotFound,
            ..
        }
    ));
}
