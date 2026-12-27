#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Fail-before probes (NOT committed): these use only the public
//! API that exists on pristine main, and assert the #12836
//! behaviours. On pristine main every test fails; with the
//! assertion half landed, every test passes.

use std::collections::BTreeSet;

use id_render::compose::{ComposeData, TargetSpec};
use id_render::{compose_document, lower_document, parse_and_validate};

fn target(name: &str) -> TargetSpec {
    TargetSpec {
        name: name.to_string(),
        form_factor: "desktop".to_string(),
        capabilities: BTreeSet::new(),
    }
}

#[test]
fn probe_unknown_assertion_token_fails_validation() {
    let src = r#"<document version="1"><page title="T"><form action="a"><button action="a" assert="tone acceent">Go</button></form></page></document>"#;
    assert!(
        parse_and_validate(src).is_err(),
        "an unknown assertion token must fail validation"
    );
}

#[test]
fn probe_raw_value_fails_validation() {
    let src = r#"<document version="1"><page title="T"><form action="a"><button action="a" assert="tone #bada55">Go</button></form></page></document>"#;
    assert!(
        parse_and_validate(src).is_err(),
        "a raw value in the assert slot must fail validation"
    );
}

#[test]
fn probe_source_assertion_reaches_web_artefact() {
    let src = r#"<document version="1"><page title="T"><form action="a"><button action="a" assert="tone accent">Go</button></form></page></document>"#;
    let doc = parse_and_validate(src).expect("validates");
    let composed =
        compose_document(&doc, &target("web"), &ComposeData::default()).expect("composes");
    let (artefact, report) = lower_document(&doc, &composed).expect("lowers");
    assert!(
        artefact.class_set.contains(&"bg-accent".to_string()),
        "the source assertion must lower to its web classes"
    );
    assert!(
        report
            .mapped
            .iter()
            .any(|m| m.property == "tone" && m.token == "accent"),
        "the report must account the source assertion as mapped"
    );
}
