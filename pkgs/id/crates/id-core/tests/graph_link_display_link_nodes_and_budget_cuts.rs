#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_core::graph::link_display::{
    ENDPOINT, Graph, GraphData, LinkData, ObjectData, QueryIn, Readers, Role, build_frame,
    invariants,
};

#[test]
fn link_nodes_and_budget_radius_cuts() {
    let g = Graph::new(GraphData {
        areas: BTreeMap::from([("pub".to_owned(), Readers::Everyone("public".to_owned()))]),
        objects: vec![
            ObjectData {
                object_id: "a".to_owned(),
                kind: "note".to_owned(),
                author: "alice".to_owned(),
                area: "pub".to_owned(),
                created_claim: "2026-01-01T00:00:00Z".to_owned(),
                title: Some("A".to_owned()),
                body: None,
            },
            ObjectData {
                object_id: "b".to_owned(),
                kind: "note".to_owned(),
                author: "alice".to_owned(),
                area: "pub".to_owned(),
                created_claim: "2026-01-02T00:00:00Z".to_owned(),
                title: Some("B".to_owned()),
                body: None,
            },
            ObjectData {
                object_id: "c".to_owned(),
                kind: "note".to_owned(),
                author: "alice".to_owned(),
                area: "pub".to_owned(),
                created_claim: "2026-01-03T00:00:00Z".to_owned(),
                title: Some("C".to_owned()),
                body: None,
            },
        ],
        links: vec![
            LinkData {
                object_id: "l1".to_owned(),
                verb: "reply".to_owned(),
                source: "b".to_owned(),
                target: "a".to_owned(),
                author: "alice".to_owned(),
                area: "pub".to_owned(),
                created_claim: "2026-01-02T00:00:00Z".to_owned(),
            },
            // Link targeting l1 promotes l1 into a link node with structural endpoint edges.
            LinkData {
                object_id: "l2".to_owned(),
                verb: "quote".to_owned(),
                source: "c".to_owned(),
                target: "l1".to_owned(),
                author: "alice".to_owned(),
                area: "pub".to_owned(),
                created_claim: "2026-01-03T00:00:00Z".to_owned(),
            },
        ],
    });

    let full = build_frame(
        &g,
        "v",
        &QueryIn {
            focus: "c".to_owned(),
            radius: Some(2),
            ..QueryIn::default()
        },
    )
    .unwrap();
    assert_eq!(invariants(&g, &full), [] as [std::string::String; 0]);
    let link_node = full.node("l1").unwrap();
    assert_eq!(link_node.kind, "link");
    assert_eq!(link_node.role, Role::Neighbour);
    assert!(!link_node.dim);
    assert_eq!(full.node("a").unwrap().role, Role::Context);
    assert!(full.node("a").unwrap().dim);
    assert!(full.edges.iter().any(|e| e.verb == ENDPOINT));

    // Radius 0 cuts at radius and reports more > 0 on focus.
    let r0 = build_frame(
        &g,
        "v",
        &QueryIn {
            focus: "c".to_owned(),
            radius: Some(0),
            ..QueryIn::default()
        },
    )
    .unwrap();
    assert!(r0.cuts.radius);
    assert!(!r0.cuts.budget);
    assert_eq!(r0.node("c").unwrap().more, 1);

    // Budget 2 cuts at budget.
    let b2 = build_frame(
        &g,
        "v",
        &QueryIn {
            focus: "c".to_owned(),
            radius: Some(2),
            budget: Some(2),
            ..QueryIn::default()
        },
    )
    .unwrap();
    assert!(b2.cuts.budget);
    assert_eq!(b2.nodes.len(), 2);
}
