#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::navigation::{
    Bounds, Edge, EdgeKind, GraphError, NavGraph, Node, NodeId, NodeKind, Request,
    threads_for_object,
};

#[test]
fn threads_for_object_collects_direct_shared_and_disputed_threads() {
    let mut g = NavGraph::new();
    for (id, kind, ts) in [
        ("note", NodeKind::Note, 1),
        ("post", NodeKind::Post, 2),
        ("actor", NodeKind::Actor, 3),
        ("t_talk", NodeKind::ChatThread, 10),
        ("t_disp", NodeKind::ChatThread, 20),
    ] {
        g.insert_node(Node {
            id: NodeId::new(id),
            kind,
            created_at: ts,
            disputed: false,
        })
        .unwrap();
    }

    g.insert_edge(Edge {
        kind: EdgeKind::SharedAs,
        from: NodeId::new("note"),
        to: NodeId::new("post"),
        created_at: 5,
        part_anchor: None,
        disputed: false,
    })
    .unwrap();
    g.insert_edge(Edge {
        kind: EdgeKind::TalkFor,
        from: NodeId::new("t_talk"),
        to: NodeId::new("note"),
        created_at: 11,
        part_anchor: None,
        disputed: false,
    })
    .unwrap();

    // Disputed candidate validation errors
    assert_eq!(
        g.insert_disputed_thread_candidate(&NodeId::new("note"), &NodeId::new("post")),
        Err(GraphError::UntypedRelationship {
            kind: EdgeKind::TalkFor,
            from: NodeKind::Note,
            to: NodeKind::Post,
        })
    );
    assert_eq!(
        g.insert_disputed_thread_candidate(&NodeId::new("t_disp"), &NodeId::new("actor")),
        Err(GraphError::UntypedRelationship {
            kind: EdgeKind::TalkFor,
            from: NodeKind::ChatThread,
            to: NodeKind::Actor,
        })
    );

    g.insert_disputed_thread_candidate(&NodeId::new("t_disp"), &NodeId::new("note"))
        .unwrap();

    let page = threads_for_object(
        &g,
        &Request::new(NodeId::new("note"), 10),
        &|_| true,
        &Bounds::default(),
    )
    .unwrap();

    let by_id: Vec<(&str, bool)> = page
        .items
        .iter()
        .map(|n| (n.id.as_str(), n.disputed))
        .collect();
    assert!(by_id.contains(&("t_talk", false)));
    assert!(by_id.contains(&("t_disp", true)));
}
