#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::graph::navigation::Bounds;
use id_core::graph::navigation_wire::{
    WireEdge, WireGraph, WireItem, WireNode, WireOp, WireRequest, WireResponse, execute,
};

#[test]
fn neighbors_and_backlinks_filter_by_direction_kind_and_visibility() {
    let wg = WireGraph {
        nodes: vec![
            WireNode {
                id: "n1".to_owned(),
                kind: "note".to_owned(),
                created_at: 1,
            },
            WireNode {
                id: "n2".to_owned(),
                kind: "note".to_owned(),
                created_at: 2,
            },
            WireNode {
                id: "n3".to_owned(),
                kind: "note".to_owned(),
                created_at: 3,
            },
            WireNode {
                id: "secret".to_owned(),
                kind: "note".to_owned(),
                created_at: 4,
            },
        ],
        edges: vec![
            WireEdge {
                kind: "references".to_owned(),
                from: "n1".to_owned(),
                to: "n2".to_owned(),
                created_at: 10,
                part_anchor: None,
                disputed: false,
            },
            WireEdge {
                kind: "mentions".to_owned(),
                from: "n3".to_owned(),
                to: "n1".to_owned(),
                created_at: 11,
                part_anchor: None,
                disputed: false,
            },
            WireEdge {
                kind: "references".to_owned(),
                from: "n1".to_owned(),
                to: "secret".to_owned(),
                created_at: 12,
                part_anchor: None,
                disputed: false,
            },
        ],
        disputed_threads: Vec::new(),
        hidden: BTreeSet::from(["secret".to_owned()]),
    };
    let graph = wg.build().unwrap();
    let can_see = |id: &id_core::graph::navigation::NodeId| wg.can_see(id);

    // Outgoing references from n1: only n2 (secret is hidden).
    let mut req = WireRequest::new(WireOp::Neighbors, "n1");
    req.direction = Some("out".to_owned());
    req.edge_kinds = Some(vec!["references".to_owned()]);
    let WireResponse::Page { items, next, .. } =
        execute(&graph, &req, &can_see, &Bounds::default())
    else {
        panic!("expected page");
    };
    assert!(next.is_none());
    assert_eq!(items.len(), 1);
    let WireItem::Step(step) = &items[0] else {
        panic!("expected step");
    };
    assert_eq!(step.node.id, "n2");

    // Backlinks to n1: n3 via mentions.
    let bl_req = WireRequest::new(WireOp::Backlinks, "n1");
    let WireResponse::Page { items, .. } = execute(&graph, &bl_req, &can_see, &Bounds::default())
    else {
        panic!("expected page");
    };
    assert_eq!(items.len(), 1);
    let WireItem::Step(step) = &items[0] else {
        panic!("expected step");
    };
    assert_eq!(step.node.id, "n3");
    assert_eq!(step.edge, "mentions");
}
