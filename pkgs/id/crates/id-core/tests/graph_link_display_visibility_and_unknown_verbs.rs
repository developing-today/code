#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_core::graph::link_display::{
    Graph, GraphData, LinkData, ObjectData, QueryIn, Readers, build_frame, edge_style, invariants,
};

#[test]
fn visibility_unknown_verbs_edge_style_and_invariants() {
    let g = Graph::new(GraphData {
        areas: BTreeMap::from([
            ("pub".to_owned(), Readers::Everyone("public".to_owned())),
            ("priv".to_owned(), Readers::Only(vec!["alice".to_owned()])),
        ]),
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
                area: "priv".to_owned(),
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
            LinkData {
                object_id: "l_priv".to_owned(),
                verb: "quote".to_owned(),
                source: "c".to_owned(),
                target: "a".to_owned(),
                author: "alice".to_owned(),
                area: "pub".to_owned(),
                created_claim: "2026-01-03T00:00:00Z".to_owned(),
            },
            LinkData {
                object_id: "l_unk".to_owned(),
                verb: "future-verb".to_owned(),
                source: "b".to_owned(),
                target: "a".to_owned(),
                author: "alice".to_owned(),
                area: "pub".to_owned(),
                created_claim: "2026-01-04T00:00:00Z".to_owned(),
            },
        ],
    });

    let frame = build_frame(
        &g,
        "bob",
        &QueryIn {
            focus: "a".to_owned(),
            ..QueryIn::default()
        },
    )
    .unwrap();
    assert_eq!(invariants(&g, &frame), [] as [std::string::String; 0]);
    assert_eq!(frame.nodes.len(), 2);
    assert!(frame.node("c").is_none());
    assert_eq!(frame.skipped_unknown_verbs, 1);
    assert_eq!(frame.edges[0].style, edge_style("reply"));
    assert_eq!(edge_style("reply"), "conversation");
    assert_eq!(edge_style("quote"), "pinned-reference");
    assert_eq!(edge_style("embed"), "transclusion");
    assert_eq!(edge_style("mention"), "reference");
    assert_eq!(edge_style("attach"), "carry");
    assert_eq!(edge_style("nest"), "containment");
    assert_eq!(edge_style("endpoint"), "link-endpoint");
}
