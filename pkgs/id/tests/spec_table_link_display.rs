#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived table tests for `id_core::graph::link_display`.
//!
//! Covers edge style mapping, query bound validation (`FrameError` codes),
//! viewer area visibility, supersede folding vs cross-author ignore,
//! unknown verb counting, and `invariants` / `floor_lines` determinism.

use std::collections::BTreeMap;

use id_core::graph::link_display::{
    BRIGHT_HOPS, DEFAULT_BUDGET, DEFAULT_RADIUS, DRAWN_VERBS, ENDPOINT, FrameError, Graph,
    GraphData, LABEL_CHARS, LinkData, MAX_BUDGET, MAX_RADIUS, ObjectData, QueryIn, Readers, Role,
    TURN, build_frame, edge_style, floor_lines, invariants, sanitise,
};

fn make_obj(id: &str, author: &str, area: &str, claim: &str, title: &str) -> ObjectData {
    ObjectData {
        object_id: id.to_owned(),
        kind: "note".to_owned(),
        author: author.to_owned(),
        area: area.to_owned(),
        created_claim: claim.to_owned(),
        title: Some(title.to_owned()),
        body: None,
    }
}

fn make_link(
    id: &str,
    verb: &str,
    source: &str,
    target: &str,
    author: &str,
    area: &str,
    claim: &str,
) -> LinkData {
    LinkData {
        object_id: id.to_owned(),
        verb: verb.to_owned(),
        source: source.to_owned(),
        target: target.to_owned(),
        author: author.to_owned(),
        area: area.to_owned(),
        created_claim: claim.to_owned(),
    }
}

fn base_query(focus: &str) -> QueryIn {
    QueryIn {
        focus: focus.to_owned(),
        radius: None,
        budget: None,
        verbs: None,
        authors: None,
        since: None,
        until: None,
        within: None,
    }
}

#[test]
fn spec_table_constants_edge_styles_and_error_codes() {
    assert_eq!(TURN, 65_536);
    assert_eq!(DEFAULT_RADIUS, 2);
    assert_eq!(MAX_RADIUS, 4);
    assert_eq!(DEFAULT_BUDGET, 200);
    assert_eq!(MAX_BUDGET, 2000);
    assert_eq!(BRIGHT_HOPS, 1);
    assert_eq!(LABEL_CHARS, 60);
    assert_eq!(ENDPOINT, "endpoint");
    assert_eq!(DRAWN_VERBS.len(), 6);

    let styles = [
        ("reply", "conversation"),
        ("quote", "pinned-reference"),
        ("embed", "transclusion"),
        ("mention", "reference"),
        ("attach", "carry"),
        ("nest", "containment"),
        ("endpoint", "link-endpoint"),
    ];
    for (verb, expected) in styles {
        assert_eq!(edge_style(verb), expected, "verb {verb}");
    }

    let errors = [
        (FrameError::RadiusOutOfRange, "radius_out_of_range"),
        (FrameError::BudgetOutOfRange, "budget_out_of_range"),
        (FrameError::VerbNotDrawable, "verb_not_drawable"),
        (FrameError::FocusUnavailable, "focus_unavailable"),
        (FrameError::WithinUnavailable, "within_unavailable"),
        (FrameError::FocusOutsideWithin, "focus_outside_within"),
        (FrameError::TargetNotInFrame, "target_not_in_frame"),
    ];
    for (err, code) in errors {
        assert_eq!(err.code(), code);
        assert_eq!(err.to_string(), code);
    }

    assert_eq!(sanitise("hello\nworld"), "hello\u{FFFD}world");
}

#[test]
fn spec_table_frame_validation_and_area_visibility() {
    let data = GraphData {
        areas: BTreeMap::from([
            ("pub".to_owned(), Readers::Everyone("public".to_owned())),
            ("priv".to_owned(), Readers::Only(vec!["alice".to_owned()])),
        ]),
        objects: vec![
            make_obj("n1", "alice", "pub", "2026-01-01T00:00:00Z", "Public Note"),
            make_obj("n2", "alice", "priv", "2026-01-01T00:01:00Z", "Secret Note"),
        ],
        links: vec![make_link(
            "l1",
            "reply",
            "n2",
            "n1",
            "alice",
            "pub",
            "2026-01-01T00:02:00Z",
        )],
    };
    let graph = Graph::new(data);

    assert!(graph.readable("bob", "n1"));
    assert!(!graph.readable("bob", "n2"));
    assert!(graph.readable("alice", "n2"));

    let mut bad_radius = base_query("n1");
    bad_radius.radius = Some(i64::from(MAX_RADIUS) + 1);
    assert_eq!(
        build_frame(&graph, "alice", &bad_radius),
        Err(FrameError::RadiusOutOfRange)
    );

    let mut bad_budget = base_query("n1");
    bad_budget.budget = Some(0);
    assert_eq!(
        build_frame(&graph, "alice", &bad_budget),
        Err(FrameError::BudgetOutOfRange)
    );

    let mut bad_verb = base_query("n1");
    bad_verb.verbs = Some(vec!["supersede".to_owned()]);
    assert_eq!(
        build_frame(&graph, "alice", &bad_verb),
        Err(FrameError::VerbNotDrawable)
    );

    assert_eq!(
        build_frame(&graph, "bob", &base_query("n2")),
        Err(FrameError::FocusUnavailable)
    );
    assert_eq!(
        build_frame(&graph, "bob", &base_query("missing")),
        Err(FrameError::FocusUnavailable)
    );

    let bob_frame = build_frame(&graph, "bob", &base_query("n1")).unwrap();
    assert_eq!(bob_frame.nodes.len(), 1);
    assert!(bob_frame.edges.is_empty());
    assert_eq!(bob_frame.nodes[0].role, Role::Focus);
    assert!(invariants(&graph, &bob_frame).is_empty());

    let alice_frame = build_frame(&graph, "alice", &base_query("n1")).unwrap();
    assert_eq!(alice_frame.nodes.len(), 2);
    assert_eq!(alice_frame.edges.len(), 1);
    assert!(invariants(&graph, &alice_frame).is_empty());
    assert!(!floor_lines(&alice_frame).is_empty());
}

#[test]
fn spec_table_supersede_folding_and_unknown_verbs() {
    let data = GraphData {
        areas: BTreeMap::from([("pub".to_owned(), Readers::Everyone("public".to_owned()))]),
        objects: vec![
            make_obj("v1", "alice", "pub", "2026-01-01T00:00:00Z", "Draft 1"),
            make_obj("v2", "alice", "pub", "2026-01-01T00:05:00Z", "Draft 2"),
            make_obj("hijack", "mallory", "pub", "2026-01-01T00:06:00Z", "Fake"),
        ],
        links: vec![
            make_link(
                "sup-ok",
                "supersede",
                "v2",
                "v1",
                "alice",
                "pub",
                "2026-01-01T00:05:00Z",
            ),
            make_link(
                "sup-bad",
                "supersede",
                "hijack",
                "v1",
                "mallory",
                "pub",
                "2026-01-01T00:06:00Z",
            ),
            make_link(
                "unk-1",
                "future-verb",
                "hijack",
                "v1",
                "mallory",
                "pub",
                "2026-01-01T00:07:00Z",
            ),
        ],
    };
    let graph = Graph::new(data);
    let frame = build_frame(&graph, "viewer", &base_query("v1")).unwrap();

    assert_eq!(frame.skipped_unknown_verbs, 1);
    assert_eq!(frame.ignored_supersedes, vec!["sup-bad".to_owned()]);
    let focus = frame.node("v1").unwrap();
    assert_eq!(focus.shows, "v2");
    assert_eq!(focus.label, "Draft 2");
    assert!(focus.badges.iter().any(|b| b == "edited"));
    assert!(invariants(&graph, &frame).is_empty());
}
