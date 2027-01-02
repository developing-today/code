//! Integration tests for `id_render::lower_semantic` across HTML5, Terminal, Gopher, and Gemini.
//!
//! Refs #5849, #5855, #7918.

use std::collections::BTreeMap;

use id_render::lower_semantic::{
    GopherLowerOptions, HtmlLowerOptions, SemanticDoc, SemanticDocAction, SemanticDocNode,
    TerminalLowerOptions, lower_semantic_gemini, lower_semantic_gopher, lower_semantic_html,
    lower_semantic_terminal,
};

fn elem(
    kind: &str,
    attrs: &[(&str, &str)],
    text: Option<&str>,
    children: Vec<SemanticDocNode>,
) -> SemanticDocNode {
    let mut map = BTreeMap::new();
    for (k, v) in attrs {
        map.insert((*k).to_owned(), (*v).to_owned());
    }
    SemanticDocNode::Element {
        kind: kind.to_owned(),
        attrs: map,
        text: text.map(str::to_owned),
        children,
    }
}

fn sample_doc() -> SemanticDoc {
    SemanticDoc {
        title: "Status Dashboard".to_owned(),
        root: elem(
            "page",
            &[("title", "Status Dashboard")],
            None,
            vec![
                elem("heading", &[("level", "1")], Some("Cluster Health"), vec![]),
                elem(
                    "text",
                    &[],
                    Some("All regional nodes are synchronized."),
                    vec![],
                ),
                elem(
                    "link",
                    &[("href", "/nodes/42")],
                    Some("Inspect node 42"),
                    vec![],
                ),
            ],
        ),
        actions: vec![SemanticDocAction {
            id: "refresh".to_owned(),
            action: "refresh".to_owned(),
            label: "Refresh Status".to_owned(),
        }],
    }
}

#[test]
fn all_four_targets_lower_shared_semantic_doc_deterministically() {
    let doc = sample_doc();

    let html_opts = HtmlLowerOptions {
        action_route: "/apps/status".to_owned(),
        full_document: true,
        wasm_embed_script: Some("/static/roc-web-wasm/embed.mjs".to_owned()),
    };
    let html_a = lower_semantic_html(&doc, &html_opts);
    let html_b = lower_semantic_html(&doc, &html_opts);
    assert_eq!(html_a, html_b);
    assert!(html_a.starts_with("<!doctype html>"));
    assert!(html_a.contains("Cluster Health"));
    assert!(html_a.contains("/nodes/42"));

    let term_opts = TerminalLowerOptions {
        width: 80,
        ansi: false,
        unicode: true,
    };
    let term_a = lower_semantic_terminal(&doc, term_opts);
    let term_b = lower_semantic_terminal(&doc, term_opts);
    assert_eq!(term_a, term_b);
    assert!(!term_a.text.contains('\x1b'));
    assert!(!term_a.text.contains('\u{009B}'));
    assert!(term_a.text.contains("Cluster Health"));
    assert!(term_a.text.contains("Inspect node 42"));

    let gopher_opts = GopherLowerOptions {
        host: "gopher.example.org".to_owned(),
        port: 7070,
        base_selector: "/status".to_owned(),
    };
    let gopher_a = lower_semantic_gopher(&doc, &gopher_opts);
    let gopher_b = lower_semantic_gopher(&doc, &gopher_opts);
    assert_eq!(gopher_a, gopher_b);
    assert!(gopher_a.ends_with(".\r\n"));
    assert!(gopher_a.contains("\tgopher.example.org\t7070\r\n"));
    assert!(gopher_a.contains("Cluster Health"));

    let gemini_a = lower_semantic_gemini(&doc, "/status");
    let gemini_b = lower_semantic_gemini(&doc, "/status");
    assert_eq!(gemini_a, gemini_b);
    assert!(gemini_a.body.contains("Cluster Health"));
    assert!(gemini_a.body.contains("=> "));
}

#[test]
fn html_escapes_script_payloads_and_blocks_unsafe_url_schemes() {
    let doc = SemanticDoc {
        title: "<script>alert(1)</script>".to_owned(),
        root: elem(
            "page",
            &[],
            None,
            vec![
                elem(
                    "text",
                    &[],
                    Some("Payload <img src=x onerror=alert(1)> & quote \"test\""),
                    vec![],
                ),
                elem(
                    "link",
                    &[("href", "javascript:alert(1)")],
                    Some("Unsafe link"),
                    vec![],
                ),
                elem(
                    "link",
                    &[("href", "https://example.org/safe")],
                    Some("Safe link"),
                    vec![],
                ),
            ],
        ),
        actions: vec![],
    };

    let html = lower_semantic_html(&doc, &HtmlLowerOptions::default());
    assert!(!html.contains("<script>alert(1)</script>"));
    assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(!html.contains("<img src=x"));
    assert!(!html.contains("javascript:alert(1)"));
    assert!(html.contains("https://example.org/safe"));
}

#[test]
fn html_omits_wasm_script_on_pure_pages_and_strips_directional_controls() {
    let doc = SemanticDoc {
        title: "Pure Page".to_owned(),
        root: elem(
            "page",
            &[],
            None,
            vec![elem(
                "text",
                &[],
                Some("Safe\u{202E}Label\u{2066}End"),
                vec![],
            )],
        ),
        actions: vec![],
    };

    let full_html = lower_semantic_html(&doc, &HtmlLowerOptions::default());
    assert!(!full_html.contains("/static/roc-web-wasm/embed.mjs"));
    assert!(!full_html.contains('\u{202E}'));
    assert!(!full_html.contains('\u{2066}'));
    assert!(full_html.contains("SafeLabelEnd"));

    let frag_html = lower_semantic_html(
        &doc,
        &HtmlLowerOptions {
            action_route: "/".to_owned(),
            full_document: false,
            wasm_embed_script: Some("/static/roc-web-wasm/embed.mjs".to_owned()),
        },
    );
    assert!(!frag_html.starts_with("<!doctype html>"));
    assert!(!frag_html.contains("/static/roc-web-wasm/embed.mjs"));
}
