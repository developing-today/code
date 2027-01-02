//! Contract tests for `id_render::lower_gui` and `id_render::gui_table` (Refs #5853).

use std::collections::BTreeSet;

use id_render::compose::{ComposeData, OverrideInput, Specificity, TargetSpec};
use id_render::gui_table::{
    DEFAULT_STATES, STATE_SETS, is_interactive_kind, missing_states, state_set,
};
use id_render::lower_gui::{
    GuiData, GuiElement, GuiNode, GuiOverrideDef, GuiPresentation, PresentationKind, emit_gui_json,
};
use id_render::{compose_document, lower_document_gui, parse_and_validate};

const SAMPLE_DOC: &str = r#"<document version="1">
  <page title="Profile">
    <heading level="1">Profile</heading>
    <form action="save-profile">
      <button action="save-profile">Save</button>
    </form>
  </page>
</document>"#;

const BUTTON_PATH: &str = "document/page[0]/form[0]/button[0]";

fn gui_target() -> TargetSpec {
    TargetSpec {
        name: "gui".to_owned(),
        form_factor: "desktop".to_owned(),
        capabilities: BTreeSet::new(),
    }
}

fn find_by_path<'a>(el: &'a GuiElement, path: &str) -> Option<&'a GuiElement> {
    if el.path == path {
        return Some(el);
    }
    for child in &el.children {
        if let GuiNode::Element(child_el) = child
            && let Some(found) = find_by_path(child_el, path)
        {
            return Some(found);
        }
    }
    None
}

fn full_button_states() -> Vec<String> {
    state_set("button")
        .iter()
        .map(|s| (*s).to_owned())
        .collect()
}

#[test]
fn gui_table_state_sets_and_missing_states_contract() {
    assert_eq!(DEFAULT_STATES, &["default"]);
    assert!(!STATE_SETS.is_empty());
    assert!(is_interactive_kind("button"));
    assert!(is_interactive_kind("field"));
    assert!(!is_interactive_kind("heading"));
    assert_eq!(state_set("heading"), DEFAULT_STATES);
    assert_eq!(
        missing_states("button", &["default", "hover", "focus"]),
        vec!["active", "disabled"]
    );
    assert!(missing_states("button", state_set("button")).is_empty());
}

#[test]
fn asset_override_applied_and_fallback_preserve_identical_a11y_tree() {
    let Ok(doc) = parse_and_validate(SAMPLE_DOC) else {
        assert!(false, "sample document must parse and validate");
        return;
    };

    let Ok(standard_composed) = compose_document(&doc, &gui_target(), &ComposeData::default())
    else {
        assert!(false, "standard compose must succeed");
        return;
    };
    let Ok((standard_artefact, standard_report)) =
        lower_document_gui(&doc, &standard_composed, &GuiData::default())
    else {
        assert!(false, "standard gui lowering must succeed");
        return;
    };
    assert!(standard_report.applied.is_empty());
    assert!(standard_report.fallbacks.is_empty());

    let compose_with_override = ComposeData {
        overrides: vec![OverrideInput::Presentation {
            element_path: BUTTON_PATH.to_owned(),
            presentation: "pill-button".to_owned(),
            specificity: Specificity::Instance,
        }],
        ..ComposeData::default()
    };
    let Ok(overridden_composed) = compose_document(&doc, &gui_target(), &compose_with_override)
    else {
        assert!(false, "overridden compose must succeed");
        return;
    };

    let override_def = GuiOverrideDef {
        name: "pill-button".to_owned(),
        kind: PresentationKind::Asset,
        asset: Some("sha256:pill-btn-v1".to_owned()),
        renderer: None,
        covered_states: vec![
            "default".to_owned(),
            "hover".to_owned(),
            "focus".to_owned(),
            "active".to_owned(),
        ],
        derivations: vec![(
            "disabled".to_owned(),
            "default asset at disabled opacity".to_owned(),
        )],
    };

    let applied_data = GuiData {
        overrides: vec![override_def.clone()],
        available_assets: vec!["sha256:pill-btn-v1".to_owned()],
        ..GuiData::default()
    };
    let Ok((applied_artefact, applied_report)) =
        lower_document_gui(&doc, &overridden_composed, &applied_data)
    else {
        assert!(false, "applied asset override lowering must succeed");
        return;
    };
    assert_eq!(applied_report.applied.len(), 1);
    assert!(applied_report.fallbacks.is_empty());
    let applied_btn = find_by_path(&applied_artefact.root, BUTTON_PATH);
    assert!(matches!(
        applied_btn.map(|b| &b.presentation),
        Some(GuiPresentation::Asset { name, asset, .. })
            if name == "pill-button" && asset == "sha256:pill-btn-v1"
    ));

    let fallback_data = GuiData {
        overrides: vec![override_def],
        available_assets: Vec::new(),
        ..GuiData::default()
    };
    let Ok((fallback_artefact, fallback_report)) =
        lower_document_gui(&doc, &overridden_composed, &fallback_data)
    else {
        assert!(false, "missing asset must degrade to fallback");
        return;
    };
    assert!(fallback_report.applied.is_empty());
    assert_eq!(fallback_report.fallbacks.len(), 1);
    let fallback_btn = find_by_path(&fallback_artefact.root, BUTTON_PATH);
    assert!(matches!(
        fallback_btn.map(|b| &b.presentation),
        Some(GuiPresentation::Fallback { name, .. }) if name == "pill-button"
    ));

    assert_eq!(standard_artefact.a11y, applied_artefact.a11y);
    assert_eq!(standard_artefact.a11y, fallback_artefact.a11y);
    assert!(!emit_gui_json(&applied_artefact, &applied_report).is_empty());
}

#[test]
fn build_time_errors_catch_unregistered_renderer_and_incomplete_states() {
    let Ok(doc) = parse_and_validate(SAMPLE_DOC) else {
        assert!(false, "sample document must parse and validate");
        return;
    };
    let compose_data = ComposeData {
        overrides: vec![OverrideInput::Presentation {
            element_path: BUTTON_PATH.to_owned(),
            presentation: "custom-drawn".to_owned(),
            specificity: Specificity::Instance,
        }],
        ..ComposeData::default()
    };
    let Ok(composed) = compose_document(&doc, &gui_target(), &compose_data) else {
        assert!(false, "compose must succeed");
        return;
    };

    let unregistered = GuiData {
        overrides: vec![GuiOverrideDef {
            name: "custom-drawn".to_owned(),
            kind: PresentationKind::Drawn,
            asset: None,
            renderer: Some("glow-renderer".to_owned()),
            covered_states: full_button_states(),
            derivations: Vec::new(),
        }],
        registered_renderers: Vec::new(),
        ..GuiData::default()
    };
    assert!(lower_document_gui(&doc, &composed, &unregistered).is_err());

    let incomplete_states = GuiData {
        overrides: vec![GuiOverrideDef {
            name: "custom-drawn".to_owned(),
            kind: PresentationKind::Drawn,
            asset: None,
            renderer: Some("glow-renderer".to_owned()),
            covered_states: vec!["default".to_owned()],
            derivations: Vec::new(),
        }],
        registered_renderers: vec!["glow-renderer".to_owned()],
        ..GuiData::default()
    };
    assert!(lower_document_gui(&doc, &composed, &incomplete_states).is_err());

    let failed_load = GuiData {
        overrides: vec![GuiOverrideDef {
            name: "custom-drawn".to_owned(),
            kind: PresentationKind::Drawn,
            asset: None,
            renderer: Some("glow-renderer".to_owned()),
            covered_states: full_button_states(),
            derivations: Vec::new(),
        }],
        registered_renderers: vec!["glow-renderer".to_owned()],
        failed_renderers: vec!["glow-renderer".to_owned()],
        ..GuiData::default()
    };
    let Ok((failed_artefact, failed_report)) = lower_document_gui(&doc, &composed, &failed_load)
    else {
        assert!(
            false,
            "registered renderer load failure must exercise fallback"
        );
        return;
    };
    assert_eq!(failed_report.fallbacks.len(), 1);
    assert!(matches!(
        find_by_path(&failed_artefact.root, BUTTON_PATH).map(|b| &b.presentation),
        Some(GuiPresentation::Fallback { name, .. }) if name == "custom-drawn"
    ));
}
