#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_render::lower_semantic::{
    GopherLowerOptions, HtmlLowerOptions, SemanticDoc, SemanticDocAction, SemanticDocNode,
    TerminalLowerOptions, lower_semantic_gemini, lower_semantic_gopher, lower_semantic_html,
    lower_semantic_terminal,
};

#[test]
fn lower_semantic_emits_html_terminal_gopher_and_gemini() {
    let doc = SemanticDoc {
        title: "Status Page".to_owned(),
        root: SemanticDocNode::Element {
            kind: "section".to_owned(),
            attrs: BTreeMap::new(),
            text: None,
            children: vec![SemanticDocNode::Element {
                kind: "heading".to_owned(),
                attrs: BTreeMap::from([("level".to_owned(), "1".to_owned())]),
                text: Some("All Systems Nominal".to_owned()),
                children: Vec::new(),
            }],
        },
        actions: vec![SemanticDocAction {
            id: "refresh".to_owned(),
            action: "reload".to_owned(),
            label: "Refresh".to_owned(),
        }],
    };

    let html = lower_semantic_html(&doc, &HtmlLowerOptions::default());
    assert!(html.contains("All Systems Nominal"));

    let term = lower_semantic_terminal(&doc, &TerminalLowerOptions::default());
    assert!(term.text.contains("All Systems Nominal"));

    let gopher = lower_semantic_gopher(&doc, &GopherLowerOptions::default());
    assert!(gopher.contains("All Systems Nominal"));

    let gemini = lower_semantic_gemini(&doc, "/status");
    assert!(gemini.body.contains("All Systems Nominal"));
}
