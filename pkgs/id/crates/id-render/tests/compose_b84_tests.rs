#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_render::compose` (Refs #10192).

use std::collections::{BTreeMap, BTreeSet};

use id_render::compose::{
    AssertionInput, ComposeData, Specificity, TargetSpec, ThemeTables, WinningLayer, compose,
    element_path,
};
use id_render::parse_and_validate;

fn web_target() -> TargetSpec {
    TargetSpec {
        name: "web".to_owned(),
        form_factor: "desktop".to_owned(),
        capabilities: BTreeSet::new(),
    }
}

#[test]
fn target_spec_and_element_path_format_deterministically() {
    let web = web_target();
    assert!(web.is_web());
    let path = element_path("document", "page", 0);
    assert_eq!(path, "document/page[0]");
}

#[test]
fn compose_resolves_assertions_against_theme_tables() {
    let src = r#"<document version="1"><page title="Home"><text>Hello</text></page></document>"#;
    let doc = parse_and_validate(src).expect("valid document");
    let mut base = BTreeMap::new();
    base.insert("surface-base".to_owned(), "#ffffff".to_owned());
    let data = ComposeData {
        assertions: vec![AssertionInput {
            element_path: "document/page[0]".to_owned(),
            property: "tone".to_owned(),
            token: "surface-base".to_owned(),
            specificity: Specificity::Instance,
        }],
        overrides: Vec::new(),
        theme: ThemeTables {
            base,
            target: BTreeMap::new(),
            mode: None,
        },
    };

    let composed = compose(&doc, &web_target(), &data).expect("compose succeeds");
    assert_eq!(composed.target, "web");
    if let id_render::compose::ComposedNode::Element(page) = &composed.root.children[0] {
        assert_eq!(page.properties.len(), 1);
        assert_eq!(page.properties[0].layer, WinningLayer::Assertion);
        assert_eq!(page.properties[0].theme_value.as_deref(), Some("#ffffff"));
    } else {
        assert!(false, "expected composed page element");
    }
}

#[test]
fn compose_records_conditional_exclusion_for_non_matching_target() {
    let src = r#"<document version="1"><page title="Home"><conditional target="mac"><text>Mac only</text></conditional></page></document>"#;
    let doc = parse_and_validate(src).expect("valid conditional doc");
    let data = ComposeData {
        assertions: Vec::new(),
        overrides: Vec::new(),
        theme: ThemeTables {
            base: BTreeMap::new(),
            target: BTreeMap::new(),
            mode: None,
        },
    };
    let composed = compose(&doc, &web_target(), &data).expect("compose succeeds");
    assert_eq!(composed.report.conditional_exclusions.len(), 1);
    assert!(
        composed.report.conditional_exclusions[0]
            .predicate
            .contains("web")
            || composed.report.conditional_exclusions[0]
                .predicate
                .contains("mac")
    );
}
