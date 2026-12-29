//! CI rustdoc gate lint for intra-doc links (issue #25456).
//!
//! Oracle: `rustdoc::broken_intra_doc_links` only fails a build
//! when warnings are denied for the doc build itself. A workspace
//! CI workflow therefore needs a step that runs
//! `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace`:
//! without the flag the broken links are warnings, without
//! `--workspace` most crates are never documented, and without
//! `--no-deps` the gate drowns in dependency docs. Checking /
//! clippy steps do not substitute — neither runs rustdoc.

/// One CI workflow, reduced to its step commands.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CiWorkflow {
    pub name: String,
    /// The `run:` command of each step, in order.
    pub steps: Vec<String>,
}

/// The policy rules, one per acceptance criterion.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RustdocGateRule {
    /// No step runs `cargo doc` at all.
    MissingRustdocGate,
    /// The doc step does not set `RUSTDOCFLAGS` with
    /// `-D warnings`, so broken intra-doc links cannot fail it.
    RustdocWarningsNotDenied,
    /// The doc step omits `--no-deps` or `--workspace`.
    RustdocScopeIncomplete,
}

/// One policy violation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RustdocGateFinding {
    pub rule: RustdocGateRule,
    pub detail: String,
}

/// Lint one CI workflow.
#[must_use]
pub fn lint_ci_workflow(w: &CiWorkflow) -> Vec<RustdocGateFinding> {
    let mut out = Vec::new();
    let doc_step = w.steps.iter().find(|s| s.contains("cargo doc"));
    let Some(step) = doc_step else {
        out.push(RustdocGateFinding {
            rule: RustdocGateRule::MissingRustdocGate,
            detail: format!(
                "{}: no step runs cargo doc; rustdoc::broken_intra_doc_links is unenforced",
                w.name
            ),
        });
        return out;
    };
    let denies_warnings = step.contains("RUSTDOCFLAGS")
        && (step.contains("-D warnings") || step.contains("-Dwarnings"));
    if !denies_warnings {
        out.push(RustdocGateFinding {
            rule: RustdocGateRule::RustdocWarningsNotDenied,
            detail: format!(
                "{}: cargo doc step does not set RUSTDOCFLAGS=\"-D warnings\"; broken intra-doc links stay warnings",
                w.name
            ),
        });
    }
    if !step.contains("--no-deps") || !step.contains("--workspace") {
        out.push(RustdocGateFinding {
            rule: RustdocGateRule::RustdocScopeIncomplete,
            detail: format!(
                "{}: cargo doc step must pass --no-deps --workspace to gate the whole workspace's own docs",
                w.name
            ),
        });
    }
    out
}

/// Lint a workflow set.
#[must_use]
pub fn lint_ci_workflows(ws: &[CiWorkflow]) -> Vec<RustdocGateFinding> {
    ws.iter().flat_map(lint_ci_workflow).collect()
}
