#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! The unified 39-element vocabulary (#21535 slice 4).
//!
//! `id-core` validates the `semantic/1` wire format and `id-render`
//! parses `.id` source; neither crate depends on the other, so this
//! crate, which depends on both, holds the test that keeps their
//! element lists equal, and the golden that every element lowers on
//! every target.

use std::collections::BTreeSet;

use id_core::world_presentation::{ALLOWED_SEMANTIC_KINDS, WorldSurface, parse_surface};
use id_platform_html::to_render_doc;
use id_render::lower_semantic::{
    GopherLowerOptions, HtmlLowerOptions, TerminalLowerOptions, lower_semantic_gemini,
    lower_semantic_gopher, lower_semantic_html, lower_semantic_terminal,
};
use id_render::vocabulary::{CONDITIONAL, REGISTRY};
use serde_json::{Value, json};

/// Source-only registry kinds: resolved or kept verbatim before
/// anything reaches the wire.
const SOURCE_ONLY: &[&str] = &[CONDITIONAL, "raw"];

#[test]
fn wire_and_source_name_the_same_39_elements() {
    let wire: BTreeSet<&str> = ALLOWED_SEMANTIC_KINDS.iter().copied().collect();
    let source: BTreeSet<&str> = REGISTRY
        .iter()
        .map(|spec| spec.name)
        .filter(|name| !SOURCE_ONLY.contains(name))
        .collect();
    assert_eq!(
        wire.len(),
        ALLOWED_SEMANTIC_KINDS.len(),
        "wire list has a duplicate"
    );
    let wire_only: Vec<_> = wire.difference(&source).collect();
    let source_only: Vec<_> = source.difference(&wire).collect();
    assert!(
        wire_only.is_empty() && source_only.is_empty(),
        "vocabulary drift: wire-only {wire_only:?}, source-only {source_only:?}"
    );
    assert_eq!(wire.len(), 39);
}

/// One valid wire instance of `kind`, with the attributes its
/// lowerings read.
fn instance(kind: &str) -> Value {
    let label = format!("{kind} sample");
    match kind {
        "document" | "page" | "section" | "nav" | "card" | "table" | "master-detail" | "form"
        | "dialog" | "menu" | "toolbar" | "sidebar" | "tabs" | "settings" | "panel"
        | "status-bar" => json!({
            "kind": kind,
            "attrs": {"title": label, "show": true, "action": "save"},
            "text": label,
        }),
        "heading" => json!({"kind": kind, "attrs": {"level": 2}, "text": label}),
        "list" => json!({"kind": kind, "attrs": {"kind": "unordered"}, "children": [
            {"kind": "item", "text": label}
        ]}),
        "cell" => json!({"kind": kind, "attrs": {"kind": "header"}, "text": label}),
        "image" => json!({"kind": kind, "attrs": {"src": "/sample.png", "alt": label}}),
        "link" => json!({"kind": kind, "attrs": {"to": "/sample"}, "text": label}),
        "field" => {
            json!({"kind": kind, "attrs": {"kind": "text", "label": label, "bind": "sample"}})
        }
        "alert" => json!({"kind": kind, "attrs": {"kind": "info"}, "text": label}),
        "button" | "menu-item" => json!({"kind": kind, "attrs": {"action": "save"}, "text": label}),
        "tab" => json!({"kind": kind, "attrs": {"title": label, "label": label}, "text": label}),
        "preference" => json!({"kind": kind, "attrs": {
            "kind": "toggle", "label": label, "bind": "sample", "value": true
        }}),
        "split" => json!({"kind": kind, "attrs": {"dir": "v", "weights": [1, 2]}, "children": [
            {"kind": "panel", "attrs": {"title": "Left"}, "text": "left"},
            {"kind": "panel", "attrs": {"title": "Right"}, "text": "right"}
        ]}),
        "embed-slot" => json!({"kind": kind, "attrs": {
            "kind": "app", "app": "chess", "slot": "main", "mode": "embed", "fallback": label
        }}),
        _ => json!({"kind": kind, "text": label}),
    }
}

fn every_element_surface() -> Value {
    let children: Vec<Value> = ALLOWED_SEMANTIC_KINDS
        .iter()
        .filter(|kind| **kind != "document")
        .map(|kind| instance(kind))
        .collect();
    json!({
        "kind": "semantic",
        "version": 1,
        "title": "Every element",
        "root": {"kind": "document", "attrs": {"version": "1"}, "children": [
            {"kind": "page", "attrs": {"title": "Every element"}, "children": children}
        ]},
        "actions": [{"id": "save", "action": "save", "label": "Save"}]
    })
}

#[test]
fn every_element_is_accepted_and_lowers_on_all_four_targets() {
    let raw = every_element_surface().to_string();
    let Some(WorldSurface::Semantic(surface)) = parse_surface(&raw).unwrap() else {
        panic!("expected a semantic surface");
    };
    let doc = to_render_doc(&surface);

    let html = lower_semantic_html(&doc, &HtmlLowerOptions::default());
    assert!(html.contains("<hr>"), "divider lowers to <hr>");
    assert!(html.contains("<pre>"), "pre lowers to <pre>");
    assert!(
        html.contains("data-direction=\"v\""),
        "split reads the wire `dir` attribute"
    );
    assert!(
        html.contains("id-status-bar"),
        "status-bar lowers to its footer"
    );

    let plain = lower_semantic_terminal(
        &doc,
        TerminalLowerOptions {
            width: 80,
            ansi: false,
            unicode: true,
        },
    );
    assert!(
        !plain.text.contains('\u{1b}'),
        "plain terminal output carries no escape bytes"
    );
    assert!(plain.text.contains("settings sample"));

    let gopher = lower_semantic_gopher(
        &doc,
        &GopherLowerOptions {
            host: "localhost".to_string(),
            port: 70,
            base_selector: "/app".to_string(),
        },
    );
    for line in gopher.split_inclusive("\r\n") {
        if line == ".\r\n" {
            continue;
        }
        assert!(line.ends_with("\r\n"), "unterminated gopher line {line:?}");
        assert_eq!(
            line.trim_end_matches("\r\n").matches('\t').count(),
            3,
            "gopher line needs four fields: {line:?}"
        );
    }

    let gemini = lower_semantic_gemini(&doc, "/app");
    assert!(!gemini.body.is_empty());
    assert!(
        !gemini.body.contains('\u{1b}'),
        "gemini output carries no escape bytes"
    );
}
