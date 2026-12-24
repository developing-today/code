#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_core::graph::link_display::{
    Graph, GraphData, LABEL_CHARS, ObjectData, QueryIn, Readers, build_frame, floor_lines,
    is_unsafe_label_char, no_tty_output, sanitise, tree_lines,
};

#[test]
fn sanitise_replaces_controls_and_bidi_and_floor_truncates_long_labels() {
    for ch in [
        '\u{0000}', '\u{001B}', '\u{007F}', '\u{2028}', '\u{202E}', '\u{2066}',
    ] {
        assert!(is_unsafe_label_char(ch));
    }
    assert!(!is_unsafe_label_char('A'));
    assert!(!is_unsafe_label_char(' '));
    assert_eq!(
        sanitise("ok\u{001B}[31mred\u{202E}"),
        "ok\u{FFFD}[31mred\u{FFFD}"
    );

    let long_title = format!("{}X\u{001B}", "a".repeat(LABEL_CHARS));
    let g = Graph::new(GraphData {
        areas: BTreeMap::from([("pub".to_owned(), Readers::Everyone("public".to_owned()))]),
        objects: vec![ObjectData {
            object_id: "n1".to_owned(),
            kind: "note".to_owned(),
            author: "alice".to_owned(),
            area: "pub".to_owned(),
            created_claim: "2026-01-01T00:00:00Z".to_owned(),
            title: Some(long_title),
            body: None,
        }],
        links: Vec::new(),
    });
    let frame = build_frame(
        &g,
        "v",
        &QueryIn {
            focus: "n1".to_owned(),
            ..QueryIn::default()
        },
    )
    .unwrap();
    let label = &frame.node("n1").unwrap().label;
    assert_eq!(label.chars().count(), LABEL_CHARS);
    assert!(label.ends_with('…'));

    let t_lines = tree_lines(&frame);
    let f_lines = floor_lines(&frame);
    assert_eq!(t_lines.len(), 1);
    assert_eq!(f_lines.len(), 1);
    let out = no_tty_output(&frame);
    assert_eq!(out, format!("{}\n", f_lines[0]));
    assert!(!out.contains('\u{001B}'));
}
