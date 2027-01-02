//! Contract tests for `id_render::tooling` lint and multi-target preview (Refs #7920).
//!
//! Verifies clean linting and multi-target preview across `standard_plans()`,
//! error reporting for unknown elements and unknown assertions, duplicate-source
//! detection in `lint_folders`, and `compare_web_native_roles` parity checks
//! without any unwrap/expect/panic calls.

use id_render::tooling::{
    Artefact, RULE_DUPLICATE_SOURCE, RULE_UNKNOWN_ASSERTION, RULE_UNKNOWN_ELEMENT, Severity,
    TargetOutcome, TargetPlan, compare_web_native_roles, lint, lint_folders, preview,
    standard_plans,
};

const CLEAN_DOC: &str = r#"<document version="1">
  <page title="Profile">
    <heading level="1">Profile</heading>
    <form action="save-profile">
      <field kind="text" label="Display name" bind="profile.name" required></field>
      <button action="save-profile">Save</button>
    </form>
  </page>
</document>"#;

const CLEAN_DOC_REORDERED_ATTRS: &str = r#"<document version="1">
  <page title="Profile">
    <heading level="1">Profile</heading>
    <form action="save-profile">
      <field required bind="profile.name" label="Display name" kind="text"></field>
      <button action="save-profile">Save</button>
    </form>
  </page>
</document>"#;

const DISTINCT_DOC: &str = r#"<document version="1">
  <page title="Billing">
    <heading level="1">Billing</heading>
    <text>Invoices and receipts.</text>
  </page>
</document>"#;

const UNKNOWN_ELEMENT_DOC: &str = r#"<document version="1">
  <page title="Broken">
    <marquee>Not in #5849 vocabulary</marquee>
  </page>
</document>"#;

const UNKNOWN_ASSERTION_DOC: &str = r#"<document version="1">
  <page title="Bad assertion" assert="nonexistent-dim bogus-role">
    <text>Body</text>
  </page>
</document>"#;

#[test]
fn clean_document_lints_without_errors_and_previews_all_standard_targets() -> Result<(), String> {
    let plans = standard_plans();
    assert!(!plans.is_empty());

    let report = lint(CLEAN_DOC, &plans);
    assert!(
        !report.has_errors(),
        "clean document should have zero lint errors: {:?}",
        report.diagnostics
    );

    let prev = preview(CLEAN_DOC, &plans).map_err(|errs| format!("preview failed: {errs:?}"))?;
    assert_eq!(prev.targets.len(), plans.len());

    let mut web_artefact = None;
    let mut native_artefact = None;

    for plan in &plans {
        let outcome = prev
            .outcome(&plan.spec.name)
            .ok_or_else(|| format!("missing outcome for target {}", plan.spec.name))?;
        assert_eq!(outcome.target(), plan.spec.name);
        match outcome {
            TargetOutcome::Rendered { artefact, .. } => match artefact {
                Artefact::Web(w) => web_artefact = Some(w),
                Artefact::Native(n) => {
                    if native_artefact.is_none() {
                        native_artefact = Some(n);
                    }
                }
                Artefact::Gui(_) => {}
            },
            TargetOutcome::Conflict { target, errors } => {
                return Err(format!("unexpected conflict on {target}: {errors:?}"));
            }
        }
    }

    let web = web_artefact.ok_or_else(|| "expected web artefact in standard_plans".to_string())?;
    let native =
        native_artefact.ok_or_else(|| "expected native artefact in standard_plans".to_string())?;
    let diffs = compare_web_native_roles(web, native);
    assert!(
        diffs.is_empty(),
        "clean form document should have web/native role parity: {diffs:?}"
    );
    Ok(())
}

#[test]
fn lint_reports_unknown_element_and_unknown_assertion_errors() {
    let plans = vec![TargetPlan::new("web")];

    let unknown_elem_report = lint(UNKNOWN_ELEMENT_DOC, &plans);
    assert!(unknown_elem_report.has_errors());
    assert!(
        unknown_elem_report
            .errors()
            .any(|d| d.severity == Severity::Error && d.rule == RULE_UNKNOWN_ELEMENT)
    );

    let unknown_assert_report = lint(UNKNOWN_ASSERTION_DOC, &plans);
    assert!(unknown_assert_report.has_errors());
    assert!(
        unknown_assert_report
            .errors()
            .any(|d| d.severity == Severity::Error && d.rule == RULE_UNKNOWN_ASSERTION)
    );
}

#[test]
fn lint_folders_detects_duplicate_semantic_documents_ignoring_attr_order() {
    let plans = vec![TargetPlan::new("web")];

    let dup_report = lint_folders(
        &[
            ("web/profile.sem", CLEAN_DOC),
            ("mac/profile.sem", CLEAN_DOC_REORDERED_ATTRS),
        ],
        &plans,
    );
    assert!(dup_report.has_errors());
    assert!(
        dup_report
            .errors()
            .any(|d| d.severity == Severity::Error && d.rule == RULE_DUPLICATE_SOURCE)
    );

    let distinct_report = lint_folders(
        &[
            ("web/profile.sem", CLEAN_DOC),
            ("web/billing.sem", DISTINCT_DOC),
        ],
        &plans,
    );
    assert!(
        !distinct_report
            .errors()
            .any(|d| d.rule == RULE_DUPLICATE_SOURCE),
        "distinct documents should not trigger duplicate-source"
    );
}
