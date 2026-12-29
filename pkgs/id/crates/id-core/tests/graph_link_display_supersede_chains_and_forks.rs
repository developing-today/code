#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_core::graph::link_display::{
    Graph, GraphData, LinkData, ObjectData, QueryIn, Readers, build_frame,
};

#[test]
fn supersede_folds_same_author_flags_forks_and_ignores_cross_author() {
    let g = Graph::new(GraphData {
        areas: BTreeMap::from([("pub".to_owned(), Readers::Everyone("public".to_owned()))]),
        objects: vec![
            ObjectData {
                object_id: "v1".to_owned(),
                kind: "note".to_owned(),
                author: "alice".to_owned(),
                area: "pub".to_owned(),
                created_claim: "2026-01-01T00:00:00Z".to_owned(),
                title: Some("V1".to_owned()),
                body: None,
            },
            ObjectData {
                object_id: "v2a".to_owned(),
                kind: "note".to_owned(),
                author: "alice".to_owned(),
                area: "pub".to_owned(),
                created_claim: "2026-01-02T00:00:00Z".to_owned(),
                title: Some("V2A".to_owned()),
                body: None,
            },
            ObjectData {
                object_id: "v2b".to_owned(),
                kind: "note".to_owned(),
                author: "alice".to_owned(),
                area: "pub".to_owned(),
                created_claim: "2026-01-03T00:00:00Z".to_owned(),
                title: Some("V2B".to_owned()),
                body: None,
            },
            ObjectData {
                object_id: "hijack".to_owned(),
                kind: "note".to_owned(),
                author: "mallory".to_owned(),
                area: "pub".to_owned(),
                created_claim: "2026-01-04T00:00:00Z".to_owned(),
                title: Some("Hijack".to_owned()),
                body: None,
            },
        ],
        links: vec![
            LinkData {
                object_id: "s1".to_owned(),
                verb: "supersede".to_owned(),
                source: "v2a".to_owned(),
                target: "v1".to_owned(),
                author: "alice".to_owned(),
                area: "pub".to_owned(),
                created_claim: "2026-01-02T00:00:00Z".to_owned(),
            },
            LinkData {
                object_id: "s2".to_owned(),
                verb: "supersede".to_owned(),
                source: "v2b".to_owned(),
                target: "v1".to_owned(),
                author: "alice".to_owned(),
                area: "pub".to_owned(),
                created_claim: "2026-01-03T00:00:00Z".to_owned(),
            },
            LinkData {
                object_id: "s_bad".to_owned(),
                verb: "supersede".to_owned(),
                source: "hijack".to_owned(),
                target: "v1".to_owned(),
                author: "mallory".to_owned(),
                area: "pub".to_owned(),
                created_claim: "2026-01-04T00:00:00Z".to_owned(),
            },
        ],
    });

    // Focusing any member (v2b) resolves to chain root v1, shows first head v2a, badged edited+fork.
    let frame = build_frame(
        &g,
        "viewer",
        &QueryIn {
            focus: "v2b".to_owned(),
            ..QueryIn::default()
        },
    )
    .unwrap();
    assert_eq!(frame.focus, "v1");
    let root = frame.node("v1").unwrap();
    assert_eq!(root.shows, "v2a");
    assert_eq!(root.badges, vec!["edited".to_owned(), "fork".to_owned()]);
    assert_eq!(
        frame.edges,
        [] as [id_core::graph::link_display::FrameEdge; 0]
    );
    assert_eq!(frame.ignored_supersedes, vec!["s_bad".to_owned()]);
}
