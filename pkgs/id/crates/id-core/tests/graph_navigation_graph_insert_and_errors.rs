#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::navigation::{
    Edge, EdgeKind, GraphError, NavGraph, Node, NodeId, NodeKind, PartAnchorRef,
};

fn node(id: &str, kind: NodeKind, created_at: u64) -> Node {
    Node {
        id: NodeId::new(id),
        kind,
        created_at,
        disputed: true, // insert_node always clears stored disputed flag
    }
}

#[test]
fn insert_node_clears_disputed_and_rejects_duplicates() {
    let mut g = NavGraph::new();
    g.insert_node(node("n1", NodeKind::Note, 1)).unwrap();
    assert_eq!(g.node_count(), 1);
    assert!(!g.node(&NodeId::new("n1")).unwrap().disputed);

    let err = g.insert_node(node("n1", NodeKind::Note, 2)).unwrap_err();
    assert_eq!(err, GraphError::DuplicateNode(NodeId::new("n1")));
}

#[test]
fn insert_edge_enforces_endpoints_typing_metadata_and_uniqueness() {
    let mut g = NavGraph::new();
    g.insert_node(node("n1", NodeKind::Note, 1)).unwrap();
    g.insert_node(node("n2", NodeKind::Note, 2)).unwrap();
    g.insert_node(node("a1", NodeKind::Actor, 3)).unwrap();
    g.insert_node(node("t1", NodeKind::ChatThread, 4)).unwrap();

    assert_eq!(
        g.insert_edge(Edge {
            kind: EdgeKind::References,
            from: NodeId::new("missing"),
            to: NodeId::new("n2"),
            created_at: 5,
            part_anchor: None,
            disputed: false,
        }),
        Err(GraphError::MissingEndpoint(NodeId::new("missing")))
    );

    assert_eq!(
        g.insert_edge(Edge {
            kind: EdgeKind::References,
            from: NodeId::new("n1"),
            to: NodeId::new("a1"),
            created_at: 5,
            part_anchor: None,
            disputed: false,
        }),
        Err(GraphError::UntypedRelationship {
            kind: EdgeKind::References,
            from: NodeKind::Note,
            to: NodeKind::Actor,
        })
    );

    // ChatThread AnchoredTo without part_anchor is refused.
    assert!(matches!(
        g.insert_edge(Edge {
            kind: EdgeKind::AnchoredTo,
            from: NodeId::new("t1"),
            to: NodeId::new("n1"),
            created_at: 6,
            part_anchor: None,
            disputed: false,
        }),
        Err(GraphError::InvalidEdgeMetadata {
            kind: EdgeKind::AnchoredTo,
            ..
        })
    ));

    // Non-ChatThread edge with part_anchor is refused.
    assert!(matches!(
        g.insert_edge(Edge {
            kind: EdgeKind::References,
            from: NodeId::new("n1"),
            to: NodeId::new("n2"),
            created_at: 6,
            part_anchor: Some(PartAnchorRef {
                revision: "aa".repeat(32),
                selector: "pa1:line:1".to_owned(),
            }),
            disputed: false,
        }),
        Err(GraphError::InvalidEdgeMetadata {
            kind: EdgeKind::References,
            ..
        })
    ));

    // Disputed flag on non-anchor relation is refused.
    assert!(matches!(
        g.insert_edge(Edge {
            kind: EdgeKind::References,
            from: NodeId::new("n1"),
            to: NodeId::new("n2"),
            created_at: 6,
            part_anchor: None,
            disputed: true,
        }),
        Err(GraphError::InvalidEdgeMetadata {
            kind: EdgeKind::References,
            ..
        })
    ));

    let valid = Edge {
        kind: EdgeKind::References,
        from: NodeId::new("n1"),
        to: NodeId::new("n2"),
        created_at: 10,
        part_anchor: None,
        disputed: false,
    };
    g.insert_edge(valid.clone()).unwrap();
    assert_eq!(g.edge_count(), 1);
    assert!(matches!(
        g.insert_edge(valid),
        Err(GraphError::DuplicateEdge(_))
    ));
}
