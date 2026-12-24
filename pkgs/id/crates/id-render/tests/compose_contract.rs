#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_render::compose::{
    ComposeData, OverrideInput, Specificity, TargetSpec, ThemeTables, compose, element_path,
};
use id_render::{parse, validate};

#[test]
fn target_spec_and_element_path_behave_as_documented() {
    let web = TargetSpec {
        name: "web".to_owned(),
        form_factor: "desktop".to_owned(),
        capabilities: BTreeSet::new(),
    };
    let mac = TargetSpec {
        name: "mac".to_owned(),
        form_factor: "desktop".to_owned(),
        capabilities: BTreeSet::new(),
    };
    assert!(web.is_web());
    assert!(!mac.is_web());
    assert_eq!(
        element_path("document", "section", 0),
        "document/section[0]"
    );
}

#[test]
fn compose_emits_warning_for_override_targeting_missing_path() {
    let src = r#"<document version="1"><page title="T"><section><heading level="1">Hi</heading></section></page></document>"#;
    let doc = parse(src).unwrap();
    validate(&doc).unwrap();

    let target = TargetSpec {
        name: "web".to_owned(),
        form_factor: "desktop".to_owned(),
        capabilities: BTreeSet::new(),
    };
    let data = ComposeData {
        assertions: Vec::new(),
        overrides: vec![OverrideInput::Presentation {
            element_path: "document/does-not-exist[0]".to_owned(),
            presentation: "custom".to_owned(),
            specificity: Specificity::Instance,
        }],
        theme: ThemeTables::default(),
    };

    let composed = compose(&doc, &target, &data).unwrap();
    assert_eq!(composed.target, "web");
    assert!(!composed.report.warnings.is_empty());
}
