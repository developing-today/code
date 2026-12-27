#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_core::graph::link_display::{
    FrameError, Graph, GraphData, MAX_BUDGET, MAX_RADIUS, ObjectData, QueryIn, Readers, build_frame,
};

fn small_graph() -> Graph {
    Graph::new(GraphData {
        areas: BTreeMap::from([
            ("pub".to_owned(), Readers::Everyone("public".to_owned())),
            ("priv".to_owned(), Readers::Only(vec!["alice".to_owned()])),
        ]),
        objects: vec![
            ObjectData {
                object_id: "o1".to_owned(),
                kind: "note".to_owned(),
                author: "alice".to_owned(),
                area: "pub".to_owned(),
                created_claim: "2026-01-01T00:00:00Z".to_owned(),
                title: Some("Public".to_owned()),
                body: None,
            },
            ObjectData {
                object_id: "secret".to_owned(),
                kind: "note".to_owned(),
                author: "alice".to_owned(),
                area: "priv".to_owned(),
                created_claim: "2026-01-01T00:00:00Z".to_owned(),
                title: Some("Secret".to_owned()),
                body: None,
            },
        ],
        links: Vec::new(),
    })
}

#[test]
fn query_validation_and_unavailable_focus_errors() {
    let g = small_graph();

    for bad_r in [-1_i64, i64::from(MAX_RADIUS) + 1] {
        let q = QueryIn {
            focus: "o1".to_owned(),
            radius: Some(bad_r),
            ..QueryIn::default()
        };
        assert_eq!(
            build_frame(&g, "bob", &q),
            Err(FrameError::RadiusOutOfRange)
        );
    }

    for bad_b in [0_i64, i64::try_from(MAX_BUDGET).unwrap() + 1] {
        let q = QueryIn {
            focus: "o1".to_owned(),
            budget: Some(bad_b),
            ..QueryIn::default()
        };
        assert_eq!(
            build_frame(&g, "bob", &q),
            Err(FrameError::BudgetOutOfRange)
        );
    }

    for bad_v in ["supersede", "bogus"] {
        let q = QueryIn {
            focus: "o1".to_owned(),
            verbs: Some(vec![bad_v.to_owned()]),
            ..QueryIn::default()
        };
        assert_eq!(build_frame(&g, "bob", &q), Err(FrameError::VerbNotDrawable));
    }

    // Missing and unreadable focus both return FocusUnavailable.
    assert_eq!(
        build_frame(
            &g,
            "bob",
            &QueryIn {
                focus: "missing".to_owned(),
                ..QueryIn::default()
            }
        ),
        Err(FrameError::FocusUnavailable)
    );
    assert_eq!(
        build_frame(
            &g,
            "bob",
            &QueryIn {
                focus: "secret".to_owned(),
                ..QueryIn::default()
            }
        ),
        Err(FrameError::FocusUnavailable)
    );

    assert_eq!(FrameError::RadiusOutOfRange.code(), "radius_out_of_range");
    assert_eq!(FrameError::BudgetOutOfRange.code(), "budget_out_of_range");
    assert_eq!(FrameError::VerbNotDrawable.code(), "verb_not_drawable");
    assert_eq!(FrameError::FocusUnavailable.code(), "focus_unavailable");
    assert_eq!(FrameError::WithinUnavailable.code(), "within_unavailable");
    assert_eq!(
        FrameError::FocusOutsideWithin.code(),
        "focus_outside_within"
    );
    assert_eq!(FrameError::TargetNotInFrame.code(), "target_not_in_frame");
}
