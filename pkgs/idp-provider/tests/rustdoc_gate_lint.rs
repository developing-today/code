use idp_provider::rustdoc_gate_lint::{CiWorkflow, RustdocGateRule, lint_ci_workflow};

fn w(name: &str, steps: &[&str]) -> CiWorkflow {
    CiWorkflow {
        name: name.into(),
        steps: steps.iter().map(ToString::to_string).collect(),
    }
}

const GOOD: &str = "RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --workspace";

#[test]
fn compliant_workflow_passes() {
    assert!(lint_ci_workflow(&w("ci", &["cargo check --workspace", GOOD])).is_empty());
}

#[test]
fn missing_doc_step_is_flagged() {
    let f = lint_ci_workflow(&w(
        "ci",
        &["cargo check --workspace", "cargo clippy --workspace"],
    ));
    assert!(
        f.iter()
            .any(|x| x.rule == RustdocGateRule::MissingRustdocGate)
    );
}

#[test]
fn doc_without_denied_warnings_is_flagged() {
    let f = lint_ci_workflow(&w("ci", &["cargo doc --no-deps --workspace"]));
    assert!(
        f.iter()
            .any(|x| x.rule == RustdocGateRule::RustdocWarningsNotDenied)
    );
    let f = lint_ci_workflow(&w(
        "ci",
        &["RUSTDOCFLAGS=\"-W warnings\" cargo doc --no-deps --workspace"],
    ));
    assert!(
        f.iter()
            .any(|x| x.rule == RustdocGateRule::RustdocWarningsNotDenied)
    );
}

#[test]
fn doc_without_full_scope_is_flagged() {
    let f = lint_ci_workflow(&w("ci", &["RUSTDOCFLAGS=\"-D warnings\" cargo doc"]));
    assert!(
        f.iter()
            .any(|x| x.rule == RustdocGateRule::RustdocScopeIncomplete)
    );
}

#[test]
fn only_the_doc_step_counts() {
    // -D warnings on a check step does not gate rustdoc.
    let f = lint_ci_workflow(&w(
        "ci",
        &["RUSTFLAGS=\"-D warnings\" cargo check --workspace"],
    ));
    assert!(
        f.iter()
            .any(|x| x.rule == RustdocGateRule::MissingRustdocGate)
    );
}
