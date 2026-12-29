#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::navigation::Bounds;
use id_core::graph::navigation_wire::{
    WireBound, WireEdge, WireErrorCode, WireGraph, WireNode, WireOp, WireRequest, WireResponse,
    execute,
};

#[test]
fn path_op_handles_found_same_node_missing_to_and_depth_truncation() {
    let wg = WireGraph {
        nodes: vec![
            WireNode {
                id: "a".to_owned(),
                kind: "note".to_owned(),
                created_at: 1,
            },
            WireNode {
                id: "b".to_owned(),
                kind: "note".to_owned(),
                created_at: 2,
            },
            WireNode {
                id: "c".to_owned(),
                kind: "note".to_owned(),
                created_at: 3,
            },
        ],
        edges: vec![
            WireEdge {
                kind: "references".to_owned(),
                from: "a".to_owned(),
                to: "b".to_owned(),
                created_at: 10,
                part_anchor: None,
                disputed: false,
            },
            WireEdge {
                kind: "references".to_owned(),
                from: "b".to_owned(),
                to: "c".to_owned(),
                created_at: 11,
                part_anchor: None,
                disputed: false,
            },
        ],
        ..WireGraph::default()
    };
    let graph = wg.build().unwrap();
    let allow_all = |_: &id_core::graph::navigation::NodeId| true;

    // Missing `to` -> BadRequest.
    let no_to = WireRequest::new(WireOp::Path, "a");
    assert!(matches!(
        execute(&graph, &no_to, &allow_all, &Bounds::default()),
        WireResponse::Error {
            code: WireErrorCode::BadRequest,
            ..
        }
    ));

    // Same node -> Some(empty).
    let mut same = WireRequest::new(WireOp::Path, "a");
    same.to = Some("a".to_owned());
    assert_eq!(
        execute(&graph, &same, &allow_all, &Bounds::default()),
        WireResponse::Path {
            steps: Some(Vec::new()),
            truncated: None,
        }
    );

    // Full path a -> b -> c.
    let mut full = WireRequest::new(WireOp::Path, "a");
    full.to = Some("c".to_owned());
    let WireResponse::Path { steps, truncated } =
        execute(&graph, &full, &allow_all, &Bounds::default())
    else {
        panic!("expected path");
    };
    assert!(truncated.is_none());
    assert_eq!(steps.unwrap().len(), 2);

    // Truncated at max_depth = 1.
    let mut shallow = full;
    shallow.max_depth = Some(1);
    let WireResponse::Path { steps, truncated } =
        execute(&graph, &shallow, &allow_all, &Bounds::default())
    else {
        panic!("expected path");
    };
    assert!(steps.is_none());
    assert_eq!(truncated.unwrap().bound, WireBound::Depth);
}
