#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_render::compose::{ComposeData, TargetSpec, compose};
use id_render::lower::{emit_json, lower_web};
use id_render::{parse, validate};

#[test]
fn lower_web_succeeds_for_web_target_and_rejects_non_web() {
    let src = r#"<document version="1"><page title="T"><section><heading level="1">Title</heading></section></page></document>"#;
    let doc = parse(src).unwrap();
    validate(&doc).unwrap();

    let web_target = TargetSpec {
        name: "web".to_owned(),
        form_factor: "desktop".to_owned(),
        capabilities: BTreeSet::new(),
    };
    let web_composed = compose(&doc, &web_target, &ComposeData::default()).unwrap();
    let (artefact, report) = lower_web(&doc, &web_composed).unwrap();
    assert_eq!(artefact.target, "web");
    let json = emit_json(&artefact, &report);
    assert!(json.contains("\"target\": \"web\"") || json.contains("\"target\":\"web\""));

    let mac_target = TargetSpec {
        name: "mac".to_owned(),
        form_factor: "desktop".to_owned(),
        capabilities: BTreeSet::new(),
    };
    let mac_composed = compose(&doc, &mac_target, &ComposeData::default()).unwrap();
    assert!(lower_web(&doc, &mac_composed).is_err());
}
