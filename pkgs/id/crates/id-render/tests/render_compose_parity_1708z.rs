//! Cross-platform compose target parity and override warning tests for `id_render`.

#![allow(missing_docs)]

use std::collections::BTreeSet;

use id_render::compose::{
    ComposeData, OverrideInput, Specificity, TargetSpec, ThemeTables, compose, element_path,
};
use id_render::{parse, validate};

const SAMPLE_DOC: &str = r#"<document version="1"><page title="Parity"><section><heading level="1">Unified Core</heading><paragraph>Shared across targets.</paragraph></section></page></document>"#;

fn target_spec(name: &str, form_factor: &str) -> TargetSpec {
    TargetSpec {
        name: name.to_owned(),
        form_factor: form_factor.to_owned(),
        capabilities: BTreeSet::new(),
    }
}

#[test]
fn compose_cross_platform_targets_produce_deterministic_target_tags() -> Result<(), String> {
    let doc = parse(SAMPLE_DOC).map_err(|err| format!("parse failed: {err:?}"))?;
    validate(&doc).map_err(|err| format!("validate failed: {err:?}"))?;

    let data = ComposeData {
        assertions: Vec::new(),
        overrides: Vec::new(),
        theme: ThemeTables::default(),
    };

    for (name, form_factor, expect_web) in [
        ("web", "desktop", true),
        ("mac", "desktop", false),
        ("android", "mobile", false),
        ("tui", "terminal", false),
    ] {
        let spec = target_spec(name, form_factor);
        assert_eq!(spec.is_web(), expect_web);
        let composed = compose(&doc, &spec, &data)
            .map_err(|err| format!("compose failed for {name}: {err:?}"))?;
        assert_eq!(composed.target, name);
        assert!(composed.report.warnings.is_empty());
    }
    Ok(())
}

#[test]
fn compose_missing_override_warns_consistently_across_web_and_native() -> Result<(), String> {
    let doc = parse(SAMPLE_DOC).map_err(|err| format!("parse failed: {err:?}"))?;
    validate(&doc).map_err(|err| format!("validate failed: {err:?}"))?;

    let data = ComposeData {
        assertions: Vec::new(),
        overrides: vec![OverrideInput::Presentation {
            element_path: "document/page[0]/ghost[9]".to_owned(),
            presentation: "compact".to_owned(),
            specificity: Specificity::Instance,
        }],
        theme: ThemeTables::default(),
    };

    for (name, form_factor) in [("web", "desktop"), ("mac", "desktop")] {
        let spec = target_spec(name, form_factor);
        let composed = compose(&doc, &spec, &data)
            .map_err(|err| format!("compose failed for {name}: {err:?}"))?;
        assert_eq!(composed.target, name);
        assert!(!composed.report.warnings.is_empty());
    }
    Ok(())
}

#[test]
fn element_path_formats_nested_indexed_paths_consistently() {
    let page = element_path("document", "page", 0);
    assert_eq!(page, "document/page[0]");
    let section = element_path(&page, "section", 2);
    assert_eq!(section, "document/page[0]/section[2]");
    let heading = element_path(&section, "heading", 0);
    assert_eq!(heading, "document/page[0]/section[2]/heading[0]");
}
