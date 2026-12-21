#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::graph::navigation::{Direction, EdgeKind, NodeId, NodeKind};
use id_core::graph::navigation_wire::{
    WireEdge, WireGraph, WireGraphError, WireNode, direction, edge_kind, node_kind,
};

#[test]
fn wire_lookups_resolve_all_known_names_and_reject_unknowns() {
    for k in NodeKind::ALL {
        assert_eq!(node_kind(k.name()), Some(k));
    }
    assert_eq!(node_kind("unknown-node"), None);

    for k in EdgeKind::ALL {
        assert_eq!(edge_kind(k.name()), Some(k));
    }
    assert_eq!(edge_kind("unknown-edge"), None);

    assert_eq!(direction("out"), Some(Direction::Out));
    assert_eq!(direction("in"), Some(Direction::In));
    assert_eq!(direction("both"), Some(Direction::Both));
    assert_eq!(direction("sideways"), None);
}

#[test]
fn wire_graph_build_validates_kinds_and_can_see_respects_hidden() {
    let wg = WireGraph {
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
        ],
        edges: vec![WireEdge {
            kind: "references".to_owned(),
            from: "n1".to_owned(),
            to: "n2".to_owned(),
            created_at: 30,
            part_anchor: None,
            disputed: false,
        }],
        disputed_threads: Vec::new(),
        hidden: BTreeSet::from(["n2".to_owned()]),
    };
    assert!(wg.build().is_ok());
    assert!(wg.can_see(&NodeId::new("n1")));
    assert!(!wg.can_see(&NodeId::new("n2")));

    let bad_node = WireGraph {
        nodes: vec![WireNode {
            id: "x".to_owned(),
            kind: "bogus".to_owned(),
            created_at: 1,
        }],
        ..WireGraph::default()
    };
    assert_eq!(
        bad_node.build().unwrap_err(),
        WireGraphError::UnknownNodeKind("bogus".to_owned())
    );

    let bad_edge = WireGraph {
        nodes: wg.nodes,
        edges: vec![WireEdge {
            kind: "bogus-edge".to_owned(),
            from: "n1".to_owned(),
            to: "n2".to_owned(),
            created_at: 1,
            part_anchor: None,
            disputed: false,
        }],
        ..WireGraph::default()
    };
    assert_eq!(
        bad_edge.build().unwrap_err(),
        WireGraphError::UnknownEdgeKind("bogus-edge".to_owned())
    );
}
