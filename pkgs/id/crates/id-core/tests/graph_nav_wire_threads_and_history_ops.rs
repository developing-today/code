#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::navigation::Bounds;
use id_core::graph::navigation_wire::{
    WireDisputedThread, WireEdge, WireGraph, WireItem, WireNode, WireOp, WireRequest,
    WireResponse, execute,
};

#[test]
fn threads_for_object_and_history_for_object_return_expected_wire_items() {
    let wg = WireGraph {
        nodes: vec![
            WireNode {
                id: "doc".to_owned(),
                kind: "note".to_owned(),
                created_at: 1,
            },
            WireNode {
                id: "t1".to_owned(),
                kind: "chat-thread".to_owned(),
                created_at: 2,
            },
            WireNode {
                id: "t2".to_owned(),
                kind: "chat-thread".to_owned(),
                created_at: 3,
            },
            WireNode {
                id: "v1".to_owned(),
                kind: "version".to_owned(),
                created_at: 4,
            },
        ],
        edges: vec![
            WireEdge {
                kind: "discusses".to_owned(),
                from: "t1".to_owned(),
                to: "doc".to_owned(),
                created_at: 10,
                part_anchor: None,
                disputed: false,
            },
            WireEdge {
                kind: "edited-as".to_owned(),
                from: "doc".to_owned(),
                to: "v1".to_owned(),
                created_at: 11,
                part_anchor: None,
                disputed: false,
            },
        ],
        disputed_threads: vec![WireDisputedThread {
            thread: "t2".to_owned(),
            object: "doc".to_owned(),
        }],
        hidden: Default::default(),
    };
    let graph = wg.build().unwrap();
    let allow_all = |_: &id_core::graph::navigation::NodeId| true;

    let t_req = WireRequest::new(WireOp::ThreadsForObject, "doc");
    let WireResponse::Page { items, .. } = execute(&graph, &t_req, &allow_all, &Bounds::default())
    else {
        panic!("expected page");
    };
    assert_eq!(items.len(), 2);
    let ids: Vec<(&str, bool)> = items
        .iter()
        .map(|it| match it {
            WireItem::Node(n) => (n.id.as_str(), n.disputed),
            WireItem::Step(_) => panic!("expected bare node"),
        })
        .collect();
    assert_eq!(ids, vec![("t1", false), ("t2", true)]);

    let h_req = WireRequest::new(WireOp::HistoryForObject, "doc");
    let WireResponse::Page { items, .. } = execute(&graph, &h_req, &allow_all, &Bounds::default())
    else {
        panic!("expected page");
    };
    assert_eq!(items.len(), 1);
    let WireItem::Step(step) = &items[0] else {
        panic!("expected step");
    };
    assert_eq!(step.edge, "edited-as");
    assert_eq!(step.node.id, "v1");
}
