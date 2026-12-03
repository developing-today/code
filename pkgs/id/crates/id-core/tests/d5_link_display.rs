//! Conformance of the Rust D5 frame builder with the design's reference
//! fixtures (`view_reference.py`): golden frames, floor lines, determinism,
//! the interaction contract and query refusals.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use id_core::graph::link_display::{
    Answer, Frame, Graph, Intent, QueryIn, UriShape, build_frame, floor_lines, invariants,
    no_tty_output, respond, tree_lines,
};
use serde_json::{Value, json};

const FIXTURES: &str =
    "../../../../doc/2026-11-25T02-40-00Z_design_id-apps_d5_link-display/fixtures";

fn fixture(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(FIXTURES)
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("read {}: {err}", path.display()))
}

fn json_fixture(name: &str) -> Value {
    serde_json::from_str(&fixture(name)).expect("fixture is JSON")
}

fn query(value: Value) -> QueryIn {
    serde_json::from_value(value).expect("query parses")
}

fn cases() -> Vec<(&'static str, &'static str, QueryIn)> {
    let notes = || json!({"focus": "n-spaced", "verbs": ["reply", "quote", "mention", "attach"]});
    let mut budget = notes();
    budget["budget"] = json!(4);
    vec![
        ("notes-replies-first", "ana", query(notes())),
        ("notes-owner-sees-private", "bo", query(notes())),
        ("notes-budget-cut", "ana", query(budget)),
        (
            "notes-edited-and-linked-link",
            "anon",
            query(json!({"focus": "n-sleep", "radius": 2})),
        ),
        (
            "notes-time-window",
            "ana",
            query(json!({"focus": "n-spaced", "since": "2026-11-04T00:00:00Z"})),
        ),
        (
            "programme-epic",
            "anon",
            query(json!({"focus": "e-13880", "radius": 1})),
        ),
        (
            "programme-within-epic",
            "anon",
            query(
                json!({"focus": "d-5", "verbs": ["mention", "embed", "reply"], "within": "e-13880"}),
            ),
        ),
        (
            "programme-author-filter",
            "anon",
            query(json!({
                "focus": "d-5",
                "verbs": ["mention", "embed", "reply"],
                "radius": 1,
                "authors": ["lane-4", "drew"],
            })),
        ),
    ]
}

fn graph() -> Graph {
    Graph::from_json(&fixture("graph.json")).expect("graph parses")
}

fn summary(frame: &Frame) -> Value {
    let nodes: Vec<Value> = frame
        .nodes
        .iter()
        .map(|n| {
            json!([
                n.id,
                n.shows,
                n.ring,
                n.angle,
                n.role.name(),
                n.badges,
                n.more
            ])
        })
        .collect();
    let edges: Vec<&str> = frame.edges.iter().map(|e| e.id.as_str()).collect();
    json!({
        "nodes": nodes,
        "edges": edges,
        "cuts": {"budget": frame.cuts.budget, "radius": frame.cuts.radius},
        "claims_untrusted": frame.claims_untrusted,
        "skipped_unknown_verbs": frame.skipped_unknown_verbs,
        "ignored_supersedes": frame.ignored_supersedes,
        "tree": tree_lines(frame),
    })
}

#[test]
fn frames_match_expected_json() {
    let graph = graph();
    let expected = json_fixture("expected.json");
    let cases = cases();
    assert_eq!(
        expected.as_object().unwrap().len(),
        cases.len(),
        "case count"
    );
    for (name, viewer, query) in &cases {
        let frame =
            build_frame(&graph, viewer, query).unwrap_or_else(|err| panic!("{name}: {err}"));
        assert_eq!(
            summary(&frame),
            expected[*name],
            "{name} differs from expected.json"
        );
        assert_eq!(
            invariants(&graph, &frame),
            Vec::<String>::new(),
            "{name} invariants"
        );
    }
}

#[test]
fn floor_lines_match_golden() {
    let graph = graph();
    let floor = json_fixture("floor_expected.json");
    for (name, viewer, query) in &cases() {
        let frame = build_frame(&graph, viewer, query).unwrap();
        if let Some(lines) = floor.get(*name) {
            let want: Vec<String> = serde_json::from_value(lines.clone()).unwrap();
            assert_eq!(floor_lines(&frame), want, "{name} floor");
        }
        let out = no_tty_output(&frame);
        assert!(
            !out.contains('\u{1b}'),
            "{name}: escape byte in no-TTY output"
        );
    }
}

#[test]
fn input_order_never_changes_a_frame() {
    let mut data = json_fixture("graph.json");
    for key in ["objects", "links"] {
        data[key].as_array_mut().unwrap().reverse();
    }
    let reordered = Graph::from_json(&data.to_string()).unwrap();
    let graph = graph();
    for (name, viewer, query) in &cases() {
        let a = build_frame(&graph, viewer, query).unwrap();
        let b = build_frame(&reordered, viewer, query).unwrap();
        assert_eq!(a, b, "{name}: frame depends on input order");
    }
}

#[test]
fn interaction_contract_holds() {
    let graph = graph();
    let cases = cases();
    let (_, viewer, query) = &cases[0];
    let frame = build_frame(&graph, viewer, query).unwrap();
    for node in &frame.nodes {
        match respond(&graph, &frame, Intent::Focus, &node.id).unwrap() {
            Answer::Refocus(refocused) => {
                assert_eq!(refocused.focus, node.id);
                assert_eq!(invariants(&graph, &refocused), Vec::<String>::new());
            }
            other => panic!("focus on {} answered {other:?}", node.id),
        }
        assert!(
            !respond(&graph, &frame, Intent::Open, &node.id)
                .unwrap()
                .frame_changes()
        );
        match respond(&graph, &frame, Intent::Identify, &node.id).unwrap() {
            Answer::Identify { show, .. } => assert!(show.claim_untrusted),
            other => panic!("identify on {} answered {other:?}", node.id),
        }
    }
    for edge in &frame.edges {
        match respond(&graph, &frame, Intent::InspectLink, &edge.id).unwrap() {
            Answer::Navigate { object, .. } => assert_eq!(object, edge.id),
            other => panic!("inspect-link on {} answered {other:?}", edge.id),
        }
    }
    let (_, viewer, query) = &cases[3];
    let edited = build_frame(&graph, viewer, query).unwrap();
    assert_eq!(edited.node("n-forget").unwrap().shows, "n-forget-v2");
    assert_eq!(
        respond(&graph, &edited, Intent::Open, "n-forget").unwrap(),
        Answer::Navigate {
            object: "n-forget".to_owned(),
            uri_shape: UriShape::Head
        }
    );
    assert_eq!(Intent::parse("inspect-link"), Some(Intent::InspectLink));
    assert_eq!(Intent::parse("delete"), None);
}

#[test]
fn bad_queries_are_refused_with_their_codes() {
    let graph = graph();
    for focus in ["n-private", "n-does-not-exist"] {
        let err = build_frame(&graph, "ana", &query(json!({"focus": focus}))).unwrap_err();
        assert_eq!(err.code(), "focus_unavailable", "{focus}");
    }
    for (q, code) in [
        (
            json!({"focus": "n-spaced", "radius": 5}),
            "radius_out_of_range",
        ),
        (
            json!({"focus": "n-spaced", "budget": 0}),
            "budget_out_of_range",
        ),
        (
            json!({"focus": "n-spaced", "verbs": ["supersede"]}),
            "verb_not_drawable",
        ),
        (
            json!({"focus": "x-elsewhere", "within": "e-13880"}),
            "focus_outside_within",
        ),
    ] {
        let err = build_frame(&graph, "anon", &query(q.clone())).unwrap_err();
        assert_eq!(err.code(), code, "{q}");
    }
}

#[test]
fn hostile_labels_are_sanitised_on_the_floor() {
    let hostile = "evil\u{1b}]52;c;aGk=\u{7}\u{2028}line\u{202e}rtl\u{85}";
    let data = json!({
        "areas": {"pub": "public"},
        "objects": [
            {"object_id": "a", "kind": "note", "author": "x", "area": "pub",
             "created_claim": "2026-11-01T00:00:00Z", "title": hostile},
            {"object_id": "b", "kind": "note", "author": "x", "area": "pub",
             "created_claim": "2026-11-02T00:00:00Z", "title": "plain"},
        ],
        "links": [
            {"object_id": "l", "verb": "reply", "source": "b", "target": "a", "author": "x",
             "area": "pub", "created_claim": "2026-11-03T00:00:00Z"},
        ],
    });
    let graph = Graph::from_json(&data.to_string()).unwrap();
    let frame = build_frame(&graph, "anon", &query(json!({"focus": "b"}))).unwrap();
    let out = no_tty_output(&frame);
    for bad in ['\u{1b}', '\u{7}', '\u{2028}', '\u{202e}', '\u{85}'] {
        assert!(!out.contains(bad), "{bad:?} reached the floor");
    }
    assert!(out.contains("evil\u{fffd}]52;c;aGk="), "{out}");
    assert!(
        tree_lines(&frame)
            .iter()
            .any(|line| line.contains('\u{1b}'))
    );
}
