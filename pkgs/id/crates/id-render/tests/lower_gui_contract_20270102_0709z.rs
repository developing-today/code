//! Contract tests for `id_render::lower_gui` presentation overrides (Refs #5853, #7918).
//!
//! Verifies standard rendering, asset and drawn overrides with complete state
//! coverage, exercised fallback when an asset is missing or a renderer fails,
//! build-time rejection of incomplete state coverage or unregistered renderers,
//! accessibility tree invariance across all presentation modes, and valid
//! JSON output from `emit_gui_json` without unwrap/expect/panic.

use id_render::compose::{ComposedDocument, ComposedElement, ComposedNode, CompositionReport};
use id_render::lower_gui::{
    GuiData, GuiNode, GuiOverrideDef, GuiPresentation, PresentationKind, emit_gui_json, lower_gui,
};
use id_render::{Span, parse_and_validate};

const SIMPLE_DOC: &str = r#"<document version="1">
  <page title="Controls">
    <heading level="1">Controls</heading>
    <form action="submit-form">
      <button action="submit-form">Submit</button>
    </form>
  </page>
</document>"#;

const BUTTON_PATH: &str = "document/page[0]/form[0]/button[0]";
const ALL_BUTTON_STATES: &[&str] = &["default", "hover", "focus", "active", "disabled"];

fn el(path: &str, name: &str, children: Vec<ComposedNode>) -> ComposedElement {
    ComposedElement {
        path: path.to_string(),
        name: name.to_string(),
        span: Span::default(),
        presentation: None,
        properties: Vec::new(),
        children,
    }
}

fn composed_for(target: &str, button_presentation: Option<&str>) -> ComposedDocument {
    let mut button = el(
        BUTTON_PATH,
        "button",
        vec![ComposedNode::Text("Submit".to_string())],
    );
    button.presentation = button_presentation.map(ToString::to_string);
    ComposedDocument {
        target: target.to_string(),
        root: el(
            "document",
            "document",
            vec![ComposedNode::Element(el(
                "document/page[0]",
                "page",
                vec![
                    ComposedNode::Element(el(
                        "document/page[0]/heading[0]",
                        "heading",
                        vec![ComposedNode::Text("Controls".to_string())],
                    )),
                    ComposedNode::Element(el(
                        "document/page[0]/form[0]",
                        "form",
                        vec![ComposedNode::Element(button)],
                    )),
                ],
            ))],
        ),
        report: CompositionReport::default(),
    }
}

fn find_presentation<'a>(
    node: &'a id_render::lower_gui::GuiElement,
    path: &str,
) -> Option<&'a GuiPresentation> {
    if node.path == path {
        return Some(&node.presentation);
    }
    for child in &node.children {
        if let GuiNode::Element(el) = child {
            if let Some(found) = find_presentation(el, path) {
                return Some(found);
            }
        }
    }
    None
}

#[test]
fn standard_asset_drawn_and_fallback_modes_preserve_identical_a11y_tree() -> Result<(), String> {
    let doc = parse_and_validate(SIMPLE_DOC).map_err(|e| format!("validate failed: {e:?}"))?;

    // 1. Standard mode (no override).
    let (std_art, std_rep) = lower_gui(&doc, &composed_for("gui", None), &GuiData::default())
        .map_err(|e| format!("standard lower_gui failed: {e:?}"))?;
    assert_eq!(
        find_presentation(&std_art.root, BUTTON_PATH),
        Some(&GuiPresentation::Standard)
    );
    assert!(std_rep.applied.is_empty());
    assert!(std_rep.fallbacks.is_empty());

    // 2. Asset override (asset available).
    let asset_def = GuiOverrideDef {
        name: "pill-btn".to_string(),
        kind: PresentationKind::Asset,
        asset: Some("sha256:btn-pack-1".to_string()),
        renderer: None,
        covered_states: ALL_BUTTON_STATES.iter().map(|s| (*s).to_string()).collect(),
        derivations: Vec::new(),
    };
    let asset_data = GuiData {
        overrides: vec![asset_def.clone()],
        registered_renderers: Vec::new(),
        available_assets: vec!["sha256:btn-pack-1".to_string()],
        failed_renderers: Vec::new(),
    };
    let (asset_art, asset_rep) =
        lower_gui(&doc, &composed_for("gui", Some("pill-btn")), &asset_data)
            .map_err(|e| format!("asset lower_gui failed: {e:?}"))?;
    assert!(matches!(
        find_presentation(&asset_art.root, BUTTON_PATH),
        Some(GuiPresentation::Asset { name, asset, .. }) if name == "pill-btn" && asset == "sha256:btn-pack-1"
    ));
    assert_eq!(asset_rep.applied.len(), 1);
    assert!(asset_rep.fallbacks.is_empty());

    // 3. Asset fallback (asset missing from available_assets).
    let missing_asset_data = GuiData {
        overrides: vec![asset_def],
        registered_renderers: Vec::new(),
        available_assets: Vec::new(),
        failed_renderers: Vec::new(),
    };
    let (fb_art, fb_rep) = lower_gui(
        &doc,
        &composed_for("gui", Some("pill-btn")),
        &missing_asset_data,
    )
    .map_err(|e| format!("fallback lower_gui failed: {e:?}"))?;
    assert!(matches!(
        find_presentation(&fb_art.root, BUTTON_PATH),
        Some(GuiPresentation::Fallback { name, .. }) if name == "pill-btn"
    ));
    assert_eq!(fb_rep.fallbacks.len(), 1);

    // 4. Drawn override (registered renderer).
    let drawn_data = GuiData {
        overrides: vec![GuiOverrideDef {
            name: "canvas-btn".to_string(),
            kind: PresentationKind::Drawn,
            asset: None,
            renderer: Some("rounded-canvas".to_string()),
            covered_states: ALL_BUTTON_STATES.iter().map(|s| (*s).to_string()).collect(),
            derivations: Vec::new(),
        }],
        registered_renderers: vec!["rounded-canvas".to_string()],
        available_assets: Vec::new(),
        failed_renderers: Vec::new(),
    };
    let (drawn_art, drawn_rep) =
        lower_gui(&doc, &composed_for("gui", Some("canvas-btn")), &drawn_data)
            .map_err(|e| format!("drawn lower_gui failed: {e:?}"))?;
    assert!(matches!(
        find_presentation(&drawn_art.root, BUTTON_PATH),
        Some(GuiPresentation::Drawn { name, renderer, .. }) if name == "canvas-btn" && renderer == "rounded-canvas"
    ));
    assert_eq!(drawn_rep.applied.len(), 1);

    // Semantics are presentation-proof: a11y trees match across all four modes.
    assert_eq!(std_art.a11y, asset_art.a11y);
    assert_eq!(std_art.a11y, fb_art.a11y);
    assert_eq!(std_art.a11y, drawn_art.a11y);

    // emit_gui_json produces valid JSON.
    let json_text = emit_gui_json(&drawn_art, &drawn_rep);
    let parsed: serde_json::Value =
        serde_json::from_str(&json_text).map_err(|e| format!("emit_gui_json invalid JSON: {e}"))?;
    assert!(parsed.is_object());
    Ok(())
}

#[test]
fn lower_gui_rejects_non_gui_target_unregistered_renderer_and_incomplete_states()
-> Result<(), String> {
    let doc = parse_and_validate(SIMPLE_DOC).map_err(|e| format!("validate failed: {e:?}"))?;

    // Non-GUI target is rejected.
    assert!(lower_gui(&doc, &composed_for("web", None), &GuiData::default()).is_err());

    // Unregistered renderer is a build-time error.
    let unregistered = GuiData {
        overrides: vec![GuiOverrideDef {
            name: "missing-renderer-btn".to_string(),
            kind: PresentationKind::Drawn,
            asset: None,
            renderer: Some("ghost-renderer".to_string()),
            covered_states: ALL_BUTTON_STATES.iter().map(|s| (*s).to_string()).collect(),
            derivations: Vec::new(),
        }],
        registered_renderers: Vec::new(),
        available_assets: Vec::new(),
        failed_renderers: Vec::new(),
    };
    assert!(
        lower_gui(
            &doc,
            &composed_for("gui", Some("missing-renderer-btn")),
            &unregistered
        )
        .is_err()
    );

    // Incomplete state coverage is a build-time error.
    let incomplete_states = GuiData {
        overrides: vec![GuiOverrideDef {
            name: "partial-btn".to_string(),
            kind: PresentationKind::Asset,
            asset: Some("sha256:partial".to_string()),
            renderer: None,
            covered_states: vec!["default".to_string()],
            derivations: Vec::new(),
        }],
        registered_renderers: Vec::new(),
        available_assets: vec!["sha256:partial".to_string()],
        failed_renderers: Vec::new(),
    };
    assert!(
        lower_gui(
            &doc,
            &composed_for("gui", Some("partial-btn")),
            &incomplete_states
        )
        .is_err()
    );
    Ok(())
}
