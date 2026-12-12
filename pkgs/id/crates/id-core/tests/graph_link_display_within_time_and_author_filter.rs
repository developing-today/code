#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_core::graph::link_display::{
    FrameError, Graph, GraphData, LinkData, ObjectData, QueryIn, Readers, build_frame,
};

#[test]
fn within_containment_and_author_time_filters() {
    let g = Graph::new(GraphData {
        areas: BTreeMap::from([("pub".to_owned(), Readers::Everyone("public".to_owned()))]),
        objects: vec![
            ObjectData {
                object_id: "board".to_owned(),
                kind: "board".to_owned(),
                author: "alice".to_owned(),
                area: "pub".to_owned(),
                created_claim: "2026-01-01T00:00:00Z".to_owned(),
                title: Some("Board".to_owned()),
                body: None,
            },
            ObjectData {
                object_id: "in1".to_owned(),
                kind: "note".to_owned(),
                author: "alice".to_owned(),
                area: "pub".to_owned(),
                created_claim: "2026-01-02T00:00:00Z".to_owned(),
                title: Some("Inside".to_owned()),
                body: None,
            },
            ObjectData {
                object_id: "out1".to_owned(),
                kind: "note".to_owned(),
                author: "bob".to_owned(),
                area: "pub".to_owned(),
                created_claim: "2026-01-05T00:00:00Z".to_owned(),
                title: Some("Outside".to_owned()),
                body: None,
            },
        ],
        links: vec![
            LinkData {
                object_id: "n1".to_owned(),
                verb: "nest".to_owned(),
                source: "in1".to_owned(),
                target: "board".to_owned(),
                author: "alice".to_owned(),
                area: "pub".to_owned(),
                created_claim: "2026-01-02T00:00:00Z".to_owned(),
            },
            LinkData {
                object_id: "r1".to_owned(),
                verb: "reply".to_owned(),
                source: "out1".to_owned(),
                target: "in1".to_owned(),
                author: "bob".to_owned(),
                area: "pub".to_owned(),
                created_claim: "2026-01-05T00:00:00Z".to_owned(),
            },
        ],
    });

    assert_eq!(
        build_frame(
            &g,
            "v",
            &QueryIn {
                focus: "in1".to_owned(),
                within: Some("missing".to_owned()),
                ..QueryIn::default()
            }
        ),
        Err(FrameError::WithinUnavailable)
    );
    assert_eq!(
        build_frame(
            &g,
            "v",
            &QueryIn {
                focus: "out1".to_owned(),
                within: Some("board".to_owned()),
                ..QueryIn::default()
            }
        ),
        Err(FrameError::FocusOutsideWithin)
    );

    // Within board keeps board and in1, excludes out1.
    let scoped = build_frame(
        &g,
        "v",
        &QueryIn {
            focus: "in1".to_owned(),
            within: Some("board".to_owned()),
            ..QueryIn::default()
        },
    )
    .unwrap();
    assert!(!scoped.claims_untrusted);
    assert!(scoped.node("out1").is_none());
    assert!(scoped.node("board").is_some());

    // Time filter sets claims_untrusted=true and excludes out1 (>= until).
    let timed = build_frame(
        &g,
        "v",
        &QueryIn {
            focus: "in1".to_owned(),
            since: Some("2026-01-01T00:00:00Z".to_owned()),
            until: Some("2026-01-04T00:00:00Z".to_owned()),
            authors: Some(vec!["alice".to_owned()]),
            ..QueryIn::default()
        },
    )
    .unwrap();
    assert!(timed.claims_untrusted);
    assert!(timed.node("out1").is_none());
}
