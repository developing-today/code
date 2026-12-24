#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_render::lower_gui` (Refs #10192).

use std::collections::{BTreeMap, BTreeSet};

use id_render::compose::{ComposeData, TargetSpec, ThemeTables, compose};
use id_render::lower_gui::{GuiData, GuiPresentation, emit_gui_json, lower_gui};
use id_render::parse_and_validate;

fn empty_compose() -> ComposeData {
    ComposeData {
        assertions: Vec::new(),
        overrides: Vec::new(),
        theme: ThemeTables {
            base: BTreeMap::new(),
            target: BTreeMap::new(),
            mode: None,
        },
    }
}

fn empty_gui_data() -> GuiData {
    GuiData {
        overrides: Vec::new(),
        registered_renderers: Vec::new(),
        available_assets: Vec::new(),
        failed_renderers: Vec::new(),
    }
}

#[test]
fn lower_gui_produces_standard_presentation_and_a11y_tree() {
    let src =
        r#"<document version="1"><page title="Workspace"><text>Ready</text></page></document>"#;
    let doc = parse_and_validate(src).expect("valid");
    let target = TargetSpec {
        name: "gui".to_owned(),
        form_factor: "desktop".to_owned(),
        capabilities: BTreeSet::new(),
    };
    let composed = compose(&doc, &target, &empty_compose()).expect("composed");
    let (artefact, report) = lower_gui(&doc, &composed, &empty_gui_data()).expect("lowered");

    assert_eq!(artefact.target, "gui");
    assert_eq!(artefact.root.presentation, GuiPresentation::Standard);
    assert_eq!(artefact.a11y.kind, "document");
    assert!(report.applied.is_empty());
    assert!(report.fallbacks.is_empty());
}

#[test]
fn lower_gui_rejects_non_gui_composed_document() {
    let src =
        r#"<document version="1"><page title="Workspace"><text>Ready</text></page></document>"#;
    let doc = parse_and_validate(src).expect("valid");
    let target = TargetSpec {
        name: "web".to_owned(),
        form_factor: "desktop".to_owned(),
        capabilities: BTreeSet::new(),
    };
    let composed = compose(&doc, &target, &empty_compose()).expect("composed");
    assert!(lower_gui(&doc, &composed, &empty_gui_data()).is_err());
}

#[test]
fn emit_gui_json_is_deterministic() {
    let src =
        r#"<document version="1"><page title="Workspace"><text>Ready</text></page></document>"#;
    let doc = parse_and_validate(src).expect("valid");
    let target = TargetSpec {
        name: "gui".to_owned(),
        form_factor: "desktop".to_owned(),
        capabilities: BTreeSet::new(),
    };
    let composed = compose(&doc, &target, &empty_compose()).expect("composed");
    let (artefact, report) = lower_gui(&doc, &composed, &empty_gui_data()).expect("lowered");
    let j1 = emit_gui_json(&artefact, &report);
    let j2 = emit_gui_json(&artefact, &report);
    assert_eq!(j1, j2);
    assert!(j1.contains("\"target\": \"gui\""));
}
