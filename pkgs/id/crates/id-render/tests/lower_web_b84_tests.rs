#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_render::lower` (Refs #10192).

use std::collections::{BTreeMap, BTreeSet};

use id_render::compose::{ComposeData, TargetSpec, ThemeTables, compose};
use id_render::lower::{emit_json, lower_web};
use id_render::parse_and_validate;

fn empty_data() -> ComposeData {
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

#[test]
fn lower_web_emits_html_root_and_sorted_class_set() {
    let src = r#"<document version="1"><page title="Dash" assert="tone surface-base, pad space-4"><text>Hi</text></page></document>"#;
    let doc = parse_and_validate(src).expect("valid");
    let target = TargetSpec {
        name: "web".to_owned(),
        form_factor: "desktop".to_owned(),
        capabilities: BTreeSet::new(),
    };
    let composed = compose(&doc, &target, &empty_data()).expect("composed");
    let (artefact, report) = lower_web(&doc, &composed).expect("lowered");

    assert_eq!(artefact.target, "web");
    assert_eq!(artefact.root.tag, "html");
    assert!(!artefact.class_set.is_empty());
    assert!(artefact.class_set.windows(2).all(|w| w[0] < w[1]));
    assert!(report.mapped.len() >= 2);
}

#[test]
fn lower_web_rejects_non_web_composed_document() {
    let src = r#"<document version="1"><page title="Dash"><text>Hi</text></page></document>"#;
    let doc = parse_and_validate(src).expect("valid");
    let target = TargetSpec {
        name: "mac".to_owned(),
        form_factor: "desktop".to_owned(),
        capabilities: BTreeSet::new(),
    };
    let composed = compose(&doc, &target, &empty_data()).expect("composed");
    assert!(lower_web(&doc, &composed).is_err());
}

#[test]
fn emit_json_is_deterministic_across_repeated_calls() {
    let src = r#"<document version="1"><page title="Dash"><text>Hi</text></page></document>"#;
    let doc = parse_and_validate(src).expect("valid");
    let target = TargetSpec {
        name: "web".to_owned(),
        form_factor: "desktop".to_owned(),
        capabilities: BTreeSet::new(),
    };
    let composed = compose(&doc, &target, &empty_data()).expect("composed");
    let (artefact, report) = lower_web(&doc, &composed).expect("lowered");
    let a = emit_json(&artefact, &report);
    let b = emit_json(&artefact, &report);
    assert_eq!(a, b);
    assert!(a.contains("\"target\": \"web\""));
}
