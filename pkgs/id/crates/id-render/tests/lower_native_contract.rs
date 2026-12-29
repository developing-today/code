#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_render::compose::{ComposeData, TargetSpec, compose};
use id_render::lower_native::{emit_native_json, lower_native};
use id_render::{parse, validate};

#[test]
fn lower_native_lowers_mac_and_rejects_web_target() {
    let src = r#"<document version="1"><page title="T"><section><heading level="1">Native</heading></section></page></document>"#;
    let doc = parse(src).unwrap();
    validate(&doc).unwrap();

    let mac_target = TargetSpec {
        name: "mac".to_owned(),
        form_factor: "desktop".to_owned(),
        capabilities: BTreeSet::new(),
    };
    let composed = compose(&doc, &mac_target, &ComposeData::default()).unwrap();
    let (artefact, report) = lower_native(&doc, &composed).unwrap();
    assert_eq!(artefact.platform, "mac");
    assert!(!artefact.control_sequence.is_empty());
    let json = emit_native_json(&artefact, &report);
    assert!(json.contains("mac"));

    let web_target = TargetSpec {
        name: "web".to_owned(),
        form_factor: "desktop".to_owned(),
        capabilities: BTreeSet::new(),
    };
    let web_composed = compose(&doc, &web_target, &ComposeData::default()).unwrap();
    assert!(lower_native(&doc, &web_composed).is_err());
}
