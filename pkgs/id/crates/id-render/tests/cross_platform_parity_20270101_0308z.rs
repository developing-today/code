//! Cross-platform semantic lowering and 39x7 translatability matrix parity tests
//! for `id-render` (Refs #5855, #7918, #5851, #5852, #5853).
//!
//! Verifies that a single Roc-emitted `SemanticDoc` with nested structure, escaped
//! entities, links, and multiple actions lowers cleanly across HTML5 (document and
//! fragment modes), Terminal (escape-free plain text), RFC 1436 Gopher, and Gemini,
//! and that the 39x7 translatability catalogue maintains symmetric pairwise platform
//! diffs and exhaustive accounting across all seven `PlatformFamily` targets.

use std::collections::BTreeMap;

use id_render::lower_semantic::{
    GopherLowerOptions, HtmlLowerOptions, SemanticDoc, SemanticDocAction, SemanticDocNode,
    TerminalLowerOptions, lower_semantic_gemini, lower_semantic_gopher, lower_semantic_html,
    lower_semantic_terminal,
};
use id_render::translatability::{
    CATALOGUE, FidelityGrade, PORTABLE_KIND_COUNT, PlatformFamily, TOTAL_CELL_COUNT, cell,
    compare_platforms, degradation_contract, degraded_cells, grade, kinds_with_grade, lookup,
    platforms_with_grade, summary_for_platform, universally_native_kinds, validate_catalogue,
};

fn multi_action_roc_doc() -> SemanticDoc {
    let mut primary_link = BTreeMap::new();
    primary_link.insert("href".to_owned(), "/workspaces/core".to_owned());

    let mut docs_link = BTreeMap::new();
    docs_link.insert("href".to_owned(), "/docs/roc-parity".to_owned());

    SemanticDoc {
        title: "Roc Core Parity Console".to_owned(),
        root: SemanticDocNode::Element {
            kind: "section".to_owned(),
            attrs: BTreeMap::new(),
            text: None,
            children: vec![
                SemanticDocNode::Element {
                    kind: "heading".to_owned(),
                    attrs: BTreeMap::new(),
                    text: Some("Platform Targets".to_owned()),
                    children: Vec::new(),
                },
                SemanticDocNode::Element {
                    kind: "paragraph".to_owned(),
                    attrs: BTreeMap::new(),
                    text: Some("Unified <semantic> & zero-JS baseline".to_owned()),
                    children: Vec::new(),
                },
                SemanticDocNode::Element {
                    kind: "link".to_owned(),
                    attrs: primary_link,
                    text: Some("Open Core Workspace".to_owned()),
                    children: Vec::new(),
                },
                SemanticDocNode::Element {
                    kind: "link".to_owned(),
                    attrs: docs_link,
                    text: Some("Read Parity Spec".to_owned()),
                    children: Vec::new(),
                },
            ],
        },
        actions: vec![
            SemanticDocAction {
                id: "act-sync".to_owned(),
                action: "sync".to_owned(),
                label: "Sync Now".to_owned(),
            },
            SemanticDocAction {
                id: "act-verify".to_owned(),
                action: "verify".to_owned(),
                label: "Verify Parity".to_owned(),
            },
        ],
    }
}

#[test]
fn multi_action_semantic_doc_lowers_with_parity_across_html_terminal_gopher_and_gemini()
-> Result<(), String> {
    let doc = multi_action_roc_doc();

    // HTML5 full document mode: escapes `<semantic> &`, renders both actions, omits unused WASM script.
    let html_full = lower_semantic_html(
        &doc,
        &HtmlLowerOptions {
            action_route: "/apps/roc-core".to_owned(),
            full_document: true,
            wasm_embed_script: Some("/static/unused-embed.js".to_owned()),
        },
    );
    if !html_full.contains("Platform Targets")
        || !html_full.contains("&lt;semantic&gt; &amp; zero-JS baseline")
        || !html_full.contains("Sync Now")
        || !html_full.contains("Verify Parity")
        || html_full.contains("/static/unused-embed.js")
    {
        return Err(format!(
            "HTML5 full document parity check failed: {html_full}"
        ));
    }

    // HTML5 fragment mode: preserves body content and actions without wrapping full document shell.
    let html_frag = lower_semantic_html(
        &doc,
        &HtmlLowerOptions {
            action_route: "/apps/roc-core".to_owned(),
            full_document: false,
            wasm_embed_script: None,
        },
    );
    if !html_frag.contains("Platform Targets")
        || !html_frag.contains("Sync Now")
        || html_frag.contains("<!DOCTYPE html>")
    {
        return Err(format!("HTML5 fragment parity check failed: {html_frag}"));
    }

    // Terminal plain-text mode: zero ANSI ESC bytes, captures both links.
    let term = lower_semantic_terminal(
        &doc,
        TerminalLowerOptions {
            width: 72,
            ansi: false,
            unicode: true,
        },
    );
    if term.text.as_bytes().contains(&0x1B)
        || !term.text.contains("Roc Core Parity Console")
        || !term.text.contains("Platform Targets")
        || term.links.len() < 2
    {
        return Err(format!("Terminal plain-text parity check failed: {term:?}"));
    }

    // RFC 1436 Gopher menu mode: includes title and links, terminates with canonical .\r\n.
    let gopher = lower_semantic_gopher(
        &doc,
        &GopherLowerOptions {
            host: "roc.example.invalid".to_owned(),
            port: 7070,
            base_selector: "/apps/roc-core".to_owned(),
        },
    );
    if !gopher.contains("Roc Core Parity Console")
        || !gopher.contains("roc.example.invalid")
        || !gopher.ends_with(".\r\n")
    {
        return Err(format!("Gopher lowering parity check failed: {gopher:?}"));
    }

    // Gemini Gemtext mode: title heading and => link lines.
    let gemini = lower_semantic_gemini(&doc, "/apps/roc-core");
    if !gemini.body.starts_with("# Roc Core Parity Console")
        || !gemini.body.contains("=> ")
        || !gemini.body.contains("Open Core Workspace")
        || !gemini.body.contains("Read Parity Spec")
    {
        return Err(format!("Gemini lowering parity check failed: {gemini:?}"));
    }

    Ok(())
}

#[test]
fn translatability_matrix_pairwise_comparisons_are_symmetric_and_exhaustive() {
    assert_eq!(validate_catalogue(), Ok(()));
    assert_eq!(CATALOGUE.len(), PORTABLE_KIND_COUNT);
    assert_eq!(
        PORTABLE_KIND_COUNT * PlatformFamily::COUNT,
        TOTAL_CELL_COUNT
    );

    for &left in &PlatformFamily::ALL {
        assert!(compare_platforms(left, left).is_empty());

        let summary = summary_for_platform(left);
        assert_eq!(summary.total(), PORTABLE_KIND_COUNT);
        assert_eq!(summary.native + summary.degraded(), PORTABLE_KIND_COUNT);
        assert_eq!(degraded_cells(left).len(), summary.degraded());

        for &right in &PlatformFamily::ALL {
            let lr = compare_platforms(left, right);
            let rl = compare_platforms(right, left);
            assert_eq!(lr.len(), rl.len());
            for ((k1, g1_l, g1_r), (k2, g2_r, g2_l)) in lr.iter().zip(rl.iter()) {
                assert_eq!(k1, k2);
                assert_eq!(g1_l, g2_l);
                assert_eq!(g1_r, g2_r);
                assert_ne!(g1_l, g1_r);
            }
        }
    }
}

#[test]
fn platform_family_queries_and_grade_lookups_agree_with_catalogue_rows() {
    assert_eq!(universally_native_kinds(), vec!["text"]);
    assert_eq!(PlatformFamily::parse(""), None);
    assert_eq!(PlatformFamily::parse("invalid-shell"), None);

    for (expected_idx, &platform) in PlatformFamily::ALL.iter().enumerate() {
        assert_eq!(platform.index(), expected_idx);
        assert_eq!(PlatformFamily::parse(platform.as_str()), Some(platform));

        let link_bridge_kinds = kinds_with_grade(platform, FidelityGrade::LinkBridge);
        for &kind in &link_bridge_kinds {
            assert_eq!(grade(kind, platform), Some(FidelityGrade::LinkBridge));
            assert!(platforms_with_grade(kind, FidelityGrade::LinkBridge).contains(&platform));
            assert!(degradation_contract(kind, platform).is_some_and(|c| !c.trim().is_empty()));
        }
    }

    for row in CATALOGUE {
        assert_eq!(lookup(row.kind), Some(row));
        for &platform in &PlatformFamily::ALL {
            if let Some(entry) = cell(row.kind, platform) {
                assert_eq!(entry.platform, platform);
                assert_eq!(grade(row.kind, platform), Some(entry.grade));
            } else {
                assert!(cell(row.kind, platform).is_some());
            }
        }
    }
}
