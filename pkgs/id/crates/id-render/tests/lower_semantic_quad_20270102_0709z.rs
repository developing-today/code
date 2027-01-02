//! Four-target parity contract tests for `id_render::lower_semantic` (Refs #7918).
//!
//! Exercises lowering one target-neutral `SemanticDoc` across all four native
//! targets — HTML5 (`lower_semantic_html`), Terminal plain/ANSI
//! (`lower_semantic_terminal`), RFC 1436 Gopher (`lower_semantic_gopher`),
//! and Gemini Gemtext (`lower_semantic_gemini`) — verifying escape safety,
//! zero-WASM script suppression, Gopher CRLF termination, and link/action
//! preservation without unwrap/expect/panic.

use std::collections::BTreeMap;

use id_render::lower_semantic::{
    GopherLowerOptions, HtmlLowerOptions, SemanticDoc, SemanticDocAction, SemanticDocNode,
    TerminalLowerOptions, lower_semantic_gemini, lower_semantic_gopher, lower_semantic_html,
    lower_semantic_terminal,
};

fn attrs(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for (k, v) in pairs {
        map.insert((*k).to_string(), (*v).to_string());
    }
    map
}

fn elem(
    kind: &str,
    a: BTreeMap<String, String>,
    text: Option<&str>,
    children: Vec<SemanticDocNode>,
) -> SemanticDocNode {
    SemanticDocNode::Element {
        kind: kind.to_string(),
        attrs: a,
        text: text.map(str::to_string),
        children,
    }
}

fn sample_doc() -> SemanticDoc {
    SemanticDoc {
        title: "Status Board".to_string(),
        root: elem(
            "page",
            attrs(&[("title", "Status Board")]),
            None,
            vec![
                elem(
                    "heading",
                    attrs(&[("level", "1")]),
                    Some("System Status"),
                    vec![],
                ),
                elem(
                    "text",
                    BTreeMap::new(),
                    Some("All nodes operational <ok> & ready."),
                    vec![],
                ),
                elem(
                    "link",
                    attrs(&[("href", "/nodes/alpha")]),
                    Some("Inspect Alpha"),
                    vec![],
                ),
            ],
        ),
        actions: vec![SemanticDocAction {
            id: "refresh".to_string(),
            action: "refresh".to_string(),
            label: "Refresh".to_string(),
        }],
    }
}

#[test]
fn html_lowering_escapes_text_and_suppresses_wasm_script_when_no_embed_slot() {
    let doc = sample_doc();
    let html = lower_semantic_html(
        &doc,
        &HtmlLowerOptions {
            action_route: "/native/status".to_string(),
            full_document: true,
            wasm_embed_script: Some("/static/roc-wasm-app.js".to_string()),
        },
    );

    assert!(html.contains("<!doctype html>") || html.contains("<!DOCTYPE html>"));
    assert!(html.contains("System Status"));
    assert!(html.contains("&lt;ok&gt; &amp; ready."));
    assert!(!html.contains("<ok>"));
    assert!(
        !html.contains("roc-wasm-app.js"),
        "pure zero-WASM semantic doc must not emit wasm_embed_script"
    );
}

#[test]
fn terminal_plain_mode_has_zero_escape_bytes_and_preserves_links() {
    let doc = sample_doc();
    let out = lower_semantic_terminal(
        &doc,
        TerminalLowerOptions {
            width: 80,
            ansi: false,
            unicode: true,
        },
    );

    assert!(out.text.contains("System Status"));
    assert!(out.text.contains("Inspect Alpha"));
    assert!(
        !out.text.bytes().any(|b| b == 0x1b),
        "plain terminal output must contain zero ESC (0x1B) bytes"
    );
    assert!(
        !out.text.contains('\u{009b}'),
        "plain terminal output must contain zero CSI (U+009B) chars"
    );
    assert!(
        out.links
            .iter()
            .any(|(_, href)| href.contains("/nodes/alpha")),
        "terminal lowering should index the page link"
    );
}

#[test]
fn gopher_and_gemini_lowerings_preserve_content_and_protocol_framing() {
    let doc = sample_doc();

    let gopher = lower_semantic_gopher(
        &doc,
        &GopherLowerOptions {
            host: "gopher.example.org".to_string(),
            port: 70,
            base_selector: "/status".to_string(),
        },
    );
    assert!(gopher.contains("System Status"));
    assert!(
        gopher.ends_with(".\r\n"),
        "RFC 1436 Gopher menu must terminate with dot-CRLF"
    );
    assert!(gopher.contains("gopher.example.org\t70"));

    let gemini = lower_semantic_gemini(&doc, "/status");
    assert!(gemini.body.contains("# System Status"));
    assert!(gemini.body.contains("=> "));
    assert!(gemini.body.contains("Inspect Alpha"));
}
