#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_render::tooling` (Refs #10192).

use id_render::tooling::{
    RULE_UNKNOWN_ELEMENT, Severity, TargetOutcome, lint, preview, standard_plans,
};

#[test]
fn standard_plans_covers_web_native_and_gui_targets() {
    let plans = standard_plans();
    let names: Vec<&str> = plans.iter().map(|p| p.spec.name.as_str()).collect();
    assert!(names.contains(&"web"));
    assert!(names.contains(&"mac"));
    assert!(names.contains(&"windows"));
    assert!(names.contains(&"gnome"));
    assert!(names.contains(&"gui"));
}

#[test]
fn preview_renders_valid_document_for_every_standard_plan() {
    let src = r#"<document version="1"><page title="Hello"><text>World</text></page></document>"#;
    let plans = standard_plans();
    let prev = preview(src, &plans).expect("preview succeeds");
    assert_eq!(prev.targets.len(), plans.len());
    for plan in &plans {
        let outcome = prev.outcome(&plan.spec.name).expect("target present");
        assert!(matches!(outcome, TargetOutcome::Rendered { .. }));
    }
}

#[test]
fn lint_passes_clean_doc_and_flags_unknown_element_as_error() {
    let plans = standard_plans();
    let clean = r#"<document version="1"><page title="Hello"><text>World</text></page></document>"#;
    let report = lint(clean, &plans);
    assert!(!report.has_errors());

    let bad = r#"<document version="1"><page title="Hello"><bogus>Nope</bogus></page></document>"#;
    let bad_report = lint(bad, &plans);
    assert!(bad_report.has_errors());
    assert!(
        bad_report
            .errors()
            .any(|d| d.severity == Severity::Error && d.rule == RULE_UNKNOWN_ELEMENT)
    );
}
