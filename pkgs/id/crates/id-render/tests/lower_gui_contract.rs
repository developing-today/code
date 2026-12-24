#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_render::compose::{ComposeData, TargetSpec, compose};
use id_render::lower_gui::{GuiData, emit_gui_json, lower_gui};
use id_render::{parse, validate};

#[test]
fn lower_gui_lowers_gui_target_and_rejects_non_gui() {
    let src = r#"<document version="1"><page title="T"><section><heading level="1">GUI</heading></section></page></document>"#;
    let doc = parse(src).unwrap();
    validate(&doc).unwrap();

    let gui_target = TargetSpec {
        name: "gui".to_owned(),
        form_factor: "desktop".to_owned(),
        capabilities: BTreeSet::new(),
    };
    let composed = compose(&doc, &gui_target, &ComposeData::default()).unwrap();
    let (artefact, report) = lower_gui(&doc, &composed, &GuiData::default()).unwrap();
    let json = emit_gui_json(&artefact, &report);
    assert!(!json.is_empty());

    let web_target = TargetSpec {
        name: "web".to_owned(),
        form_factor: "desktop".to_owned(),
        capabilities: BTreeSet::new(),
    };
    let web_composed = compose(&doc, &web_target, &ComposeData::default()).unwrap();
    assert!(lower_gui(&doc, &web_composed, &GuiData::default()).is_err());
}
