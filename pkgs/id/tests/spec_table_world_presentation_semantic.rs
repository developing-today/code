#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived test tables for `id_core::world_presentation` semantic surface
//! (`semantic/1` and `semantic/2`).
//!
//! Covers URL safety policy, vocabulary constants, forbidden presentation
//! attributes, nesting depth and action caps, v2 shape validation, and
//! deterministic text projection.

use std::collections::BTreeMap;

use id_core::world_presentation::{
    ALLOWED_SEMANTIC_KINDS, ALLOWED_SEMANTIC_V2_KINDS, MAX_SEMANTIC_ACTIONS, MAX_SEMANTIC_DEPTH,
    MAX_SEMANTIC_VERSION, MAX_SPARKLINE_POINTS, SEMANTIC_MUSIC_SCORE_FORMATS, SEMANTIC_TONES,
    SemanticAction, SemanticElement, SemanticNode, SemanticSurface, is_safe_semantic_url,
};
use serde_json::{Value, json};

fn elem(
    kind: &str,
    attrs: Vec<(&str, Value)>,
    text: Option<&str>,
    children: Vec<SemanticNode>,
) -> SemanticNode {
    let mut map = BTreeMap::new();
    for (k, v) in attrs {
        map.insert(k.to_owned(), v);
    }
    SemanticNode::Element(SemanticElement {
        kind: kind.to_owned(),
        attrs: map,
        text: text.map(str::to_owned),
        children,
    })
}

fn surface(version: u8, root: SemanticNode, actions: Vec<SemanticAction>) -> SemanticSurface {
    SemanticSurface {
        version,
        title: "Spec Table".to_owned(),
        root,
        actions,
    }
}

#[test]
fn table_is_safe_semantic_url_policy() {
    let cases = [
        ("https_url", "https://example.org/docs", true),
        ("http_url", "http://example.org/a?b=1", true),
        ("id_scheme", "id://world/home", true),
        ("gopher_scheme", "gopher://gopher.example/1/", true),
        ("gemini_scheme", "gemini://gemini.example/index.gmi", true),
        ("mailto_scheme", "mailto:ops@example.org", true),
        ("ssh_scheme", "ssh://host.example", true),
        ("telnet_scheme", "telnet://bbs.example", true),
        ("uppercase_scheme", "HTTPS://example.org/OK", true),
        ("relative_path", "/section/page", true),
        ("fragment_ref", "#top", true),
        ("query_ref", "?page=2", true),
        ("bare_relative", "next/index.html", true),
        ("empty_url", "", false),
        ("whitespace_only", "   ", false),
        ("javascript_scheme", "javascript:alert(1)", false),
        ("javascript_mixed_case", "JaVaScRiPt:void(0)", false),
        ("vbscript_scheme", "vbscript:msgbox(1)", false),
        ("data_scheme", "data:text/html,<h1>x</h1>", false),
        ("file_scheme", "file:///etc/passwd", false),
        ("protocol_relative_slashes", "//evil.example/x", false),
        ("protocol_relative_backslash", "/\\evil.example/x", false),
        ("leading_backslash", "\\evil.example\\x", false),
        ("control_char_nul", "https://example.org/\x00bad", false),
        ("trailing_newline_trimmed", "https://example.org/\n", true),
    ];

    for (name, raw, expected) in cases {
        assert_eq!(
            is_safe_semantic_url(raw),
            expected,
            "URL safety mismatch for case {name}: {raw:?}"
        );
    }
}

#[test]
fn table_vocabulary_and_version_boundaries() {
    assert_eq!(MAX_SEMANTIC_VERSION, 2);
    assert_eq!(ALLOWED_SEMANTIC_KINDS.len(), 39);
    assert_eq!(ALLOWED_SEMANTIC_V2_KINDS.len(), 11);
    assert_eq!(SEMANTIC_TONES, &["info", "success", "warning", "error"]);
    assert_eq!(
        SEMANTIC_MUSIC_SCORE_FORMATS,
        &["midi", "xm", "mml", "procedural", "blob"]
    );

    // Version 0 and version 3 are rejected even for a valid text node.
    for bad_version in [0u8, 3u8, 255u8] {
        let s = surface(
            bad_version,
            elem("text", vec![], Some("hi"), vec![]),
            vec![],
        );
        assert!(
            s.validate().is_err(),
            "version {bad_version} should be rejected"
        );
    }

    // Unknown element kind rejected in both v1 and v2.
    for version in [1u8, 2u8] {
        let s = surface(
            version,
            elem("script", vec![], Some("nope"), vec![]),
            vec![],
        );
        assert!(
            s.validate().is_err(),
            "unknown kind must fail in v{version}"
        );
    }

    // Forbidden presentation attributes rejected case-insensitively.
    for attr in [
        "class", "style", "width", "color", "align", "STYLE", "Class",
    ] {
        let s = surface(
            1,
            elem("text", vec![(attr, json!("x"))], Some("hi"), vec![]),
            vec![],
        );
        assert!(
            s.validate().is_err(),
            "forbidden presentation attr {attr:?} must be rejected"
        );
    }
}

#[test]
fn table_depth_action_and_control_character_limits() {
    // Exactly MAX_SEMANTIC_DEPTH nested elements passes; one deeper fails.
    let mut at_limit = SemanticNode::TextFragment("leaf".to_owned());
    for _ in 0..MAX_SEMANTIC_DEPTH {
        at_limit = elem("section", vec![], None, vec![at_limit]);
    }
    assert!(surface(1, at_limit.clone(), vec![]).validate().is_ok());

    let over_limit = elem("section", vec![], None, vec![at_limit]);
    assert!(surface(1, over_limit, vec![]).validate().is_err());

    // Action count boundary: MAX_SEMANTIC_ACTIONS passes; +1 fails.
    let ok_actions: Vec<SemanticAction> = (0..MAX_SEMANTIC_ACTIONS)
        .map(|i| SemanticAction {
            id: format!("a_{i}"),
            action: "run".to_owned(),
            label: format!("Action {i}"),
        })
        .collect();
    assert!(
        surface(
            1,
            elem("text", vec![], Some("ok"), vec![]),
            ok_actions.clone()
        )
        .validate()
        .is_ok()
    );

    let mut too_many_actions = ok_actions;
    too_many_actions.push(SemanticAction {
        id: "overflow".to_owned(),
        action: "run".to_owned(),
        label: "Overflow".to_owned(),
    });
    assert!(
        surface(
            1,
            elem("text", vec![], Some("ok"), vec![]),
            too_many_actions
        )
        .validate()
        .is_err()
    );

    // Tabs and newlines are permitted in text; ESC (0x1b) is rejected.
    assert!(
        surface(
            1,
            elem("text", vec![], Some("line1\n\tline2"), vec![]),
            vec![]
        )
        .validate()
        .is_ok()
    );
    assert!(
        surface(1, elem("text", vec![], Some("bad\x1bseq"), vec![]), vec![])
            .validate()
            .is_err()
    );
}

#[test]
fn table_semantic_v2_validation_rules() {
    // v2-only elements are rejected in semantic/1.
    let valid_meter = elem(
        "meter",
        vec![("value", json!(4)), ("max", json!(10))],
        None,
        vec![],
    );
    assert!(surface(1, valid_meter.clone(), vec![]).validate().is_err());
    assert!(surface(2, valid_meter, vec![]).validate().is_ok());

    let valid_cases = [
        (
            "badge_with_tone",
            elem(
                "badge",
                vec![("tone", json!("success"))],
                Some("Ready"),
                vec![],
            ),
        ),
        (
            "toast_child_text",
            elem(
                "toast",
                vec![("tone", json!("info"))],
                None,
                vec![SemanticNode::TextFragment("Saved".to_owned())],
            ),
        ),
        (
            "sparkline_at_max_points",
            elem(
                "sparkline",
                vec![("points", json!(vec!["1"; MAX_SPARKLINE_POINTS].join(",")))],
                None,
                vec![],
            ),
        ),
        (
            "music_score_bounds",
            elem(
                "music-score",
                vec![("format", json!("MIDI")), ("tempo", json!(320))],
                None,
                vec![],
            ),
        ),
        (
            "spatial_source_bounds",
            elem(
                "spatial-source",
                vec![("x", json!(-10000)), ("y", json!(0)), ("z", json!(10000))],
                None,
                vec![],
            ),
        ),
        (
            "tree_with_nested_items",
            elem(
                "tree",
                vec![],
                None,
                vec![elem(
                    "tree-item",
                    vec![("label", json!("root")), ("expanded", json!(true))],
                    None,
                    vec![elem("tree-item", vec![], Some("leaf"), vec![])],
                )],
            ),
        ),
    ];

    for (name, root) in valid_cases {
        assert!(
            surface(2, root, vec![]).validate().is_ok(),
            "expected valid v2 case {name}"
        );
    }

    let invalid_cases = [
        (
            "meter_min_eq_max",
            elem(
                "meter",
                vec![("min", json!(5)), ("value", json!(5)), ("max", json!(5))],
                None,
                vec![],
            ),
        ),
        (
            "badge_unknown_tone",
            elem("badge", vec![("tone", json!("loud"))], Some("x"), vec![]),
        ),
        (
            "toast_empty_text",
            elem("toast", vec![("tone", json!("info"))], Some("   "), vec![]),
        ),
        (
            "sparkline_over_max_points",
            elem(
                "sparkline",
                vec![(
                    "points",
                    json!(vec!["1"; MAX_SPARKLINE_POINTS + 1].join(",")),
                )],
                None,
                vec![],
            ),
        ),
        (
            "audio_cue_gain_above_1",
            elem("audio-cue", vec![("gain", json!(1.01))], None, vec![]),
        ),
        (
            "ambient_loop_gain_negative",
            elem("ambient-loop", vec![("gain", json!(-0.01))], None, vec![]),
        ),
        (
            "music_score_bad_tempo",
            elem("music-score", vec![("tempo", json!(19.5))], None, vec![]),
        ),
        (
            "spatial_source_out_of_range",
            elem("spatial-source", vec![("y", json!(10000.5))], None, vec![]),
        ),
        (
            "orphan_tree_item",
            elem("tree-item", vec![("label", json!("orphan"))], None, vec![]),
        ),
    ];

    for (name, root) in invalid_cases {
        assert!(
            surface(2, root, vec![]).validate().is_err(),
            "expected invalid v2 case {name}"
        );
    }
}

#[test]
fn table_semantic_text_projection_formats_elements_and_actions() {
    let root = elem(
        "page",
        vec![("title", json!("Overview"))],
        None,
        vec![
            elem("heading", vec![], Some("Status"), vec![]),
            elem("link", vec![("href", json!("/docs"))], Some("Docs"), vec![]),
            elem("divider", vec![], None, vec![]),
            elem(
                "meter",
                vec![
                    ("label", json!("Quota")),
                    ("value", json!(2.5)),
                    ("max", json!(10)),
                    ("unit", json!("MB")),
                ],
                None,
                vec![],
            ),
        ],
    );
    let actions = vec![SemanticAction {
        id: "sync".to_owned(),
        action: "sync_now".to_owned(),
        label: "Sync Now".to_owned(),
    }];
    let doc = surface(2, root, actions);
    doc.validate().unwrap();
    let projected = doc.text_projection();
    assert!(projected.contains("Spec Table"));
    assert!(projected.contains("== Overview =="));
    assert!(projected.contains("# Status"));
    assert!(projected.contains("[1] Docs (/docs)"));
    assert!(projected.contains("---"));
    assert!(projected.contains("Quota: 2.5/10 MB"));
    assert!(projected.contains("[Action sync] Sync Now"));
}
