//! Cross-platform semantic lowering parity tests across HTML5, escape-free
//! Terminal/Plain-Text, RFC 1436 Gopher, and Gemini targets from a single
//! `SemanticDoc` for `id-render` (Refs #5855, Refs #7918).

use std::collections::BTreeMap;

use id_render::lower_semantic::{
    GopherLowerOptions, HtmlLowerOptions, SemanticDoc, SemanticDocAction, SemanticDocNode,
    TerminalLowerOptions, lower_semantic_gemini, lower_semantic_gopher, lower_semantic_html,
    lower_semantic_terminal,
};

fn sample_roc_semantic_doc() -> SemanticDoc {
    let mut link_attrs = BTreeMap::new();
    link_attrs.insert("href".to_owned(), "/items/42".to_owned());

    SemanticDoc {
        title: "Super Roc Dashboard".to_owned(),
        root: SemanticDocNode::Element {
            kind: "section".to_owned(),
            attrs: BTreeMap::new(),
            text: None,
            children: vec![
                SemanticDocNode::Element {
                    kind: "heading".to_owned(),
                    attrs: BTreeMap::new(),
                    text: Some("Overview".to_owned()),
                    children: Vec::new(),
                },
                SemanticDocNode::Element {
                    kind: "paragraph".to_owned(),
                    attrs: BTreeMap::new(),
                    text: Some("Cross-platform <safe> & portable".to_owned()),
                    children: Vec::new(),
                },
                SemanticDocNode::Element {
                    kind: "link".to_owned(),
                    attrs: link_attrs,
                    text: Some("Inspect Item".to_owned()),
                    children: Vec::new(),
                },
            ],
        },
        actions: vec![SemanticDocAction {
            id: "act-refresh".to_owned(),
            action: "refresh".to_owned(),
            label: "Refresh".to_owned(),
        }],
    }
}

#[test]
fn single_semantic_doc_lowers_cleanly_across_html_terminal_gopher_and_gemini() -> Result<(), String>
{
    let doc = sample_roc_semantic_doc();

    // 1. HTML5 target: escapes `<safe> &`, includes action, zero WASM script when no embed-slot.
    let html = lower_semantic_html(
        &doc,
        &HtmlLowerOptions {
            action_route: "/apps/super".to_owned(),
            full_document: true,
            wasm_embed_script: Some("/static/unused.js".to_owned()),
        },
    );
    if !html.contains("Overview")
        || !html.contains("&lt;safe&gt; &amp; portable")
        || !html.contains("Refresh")
        || html.contains("/static/unused.js")
    {
        return Err(format!("HTML5 lowering parity check failed: {html}"));
    }

    // 2. Plain-text terminal target (ansi = false): zero 0x1B escape bytes, captures link.
    let term = lower_semantic_terminal(
        &doc,
        TerminalLowerOptions {
            width: 80,
            ansi: false,
            unicode: true,
        },
    );
    if term.text.as_bytes().contains(&0x1B)
        || !term.text.contains("Super Roc Dashboard")
        || !term.text.contains("Overview")
        || term.links.is_empty()
    {
        return Err(format!("Terminal lowering parity check failed: {term:?}"));
    }

    // 3. RFC 1436 Gopher target: canonical menu lines terminated with .\r\n.
    let gopher = lower_semantic_gopher(
        &doc,
        &GopherLowerOptions {
            host: "example.invalid".to_owned(),
            port: 70,
            base_selector: "/apps/super".to_owned(),
        },
    );
    if !gopher.contains("Super Roc Dashboard") || !gopher.ends_with(".\r\n") {
        return Err(format!("Gopher lowering parity check failed: {gopher:?}"));
    }

    // 4. Gemini target: Gemtext title heading + link line.
    let gemini = lower_semantic_gemini(&doc, "/apps/super");
    if !gemini.body.starts_with("# Super Roc Dashboard")
        || !gemini.body.contains("=> ")
        || !gemini.body.contains("Inspect Item")
    {
        return Err(format!("Gemini lowering parity check failed: {gemini:?}"));
    }
    Ok(())
}
