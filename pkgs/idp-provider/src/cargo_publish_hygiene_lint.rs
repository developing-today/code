//! Cargo publish hygiene lint (#25590).
//!
//! Oracle: the issue's acceptance criteria — internal workspace
//! crates explicitly set `publish = false`, release workflows
//! forbid `cargo publish --no-verify` and `--allow-dirty`, and a
//! release PR runs `cargo publish --dry-run` before any real
//! publish. A missing `publish` key is not `publish = false`:
//! workspace crates inherit publishability by default, so an
//! internal crate that merely omits the key is exactly the leak
//! this lint exists to catch.
//!
//! The lint is pure: it consumes snapshots of crate manifests
//! and workflow files and emits findings. It performs no I/O.

/// One workspace crate manifest snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrateSnapshot {
    pub name: String,
    /// True when the crate is internal to the workspace (not
    /// intended for a public registry).
    pub internal: bool,
    /// The manifest's `publish` value: `None` when the key is
    /// absent, `Some("false")` for `publish = false`, or
    /// `Some(registry)` for `publish = ["registry", ...]` /
    /// a named registry.
    pub publish: Option<String>,
}

/// One CI workflow file snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowSnapshot {
    pub name: String,
    /// Raw workflow YAML text.
    pub contents: String,
    /// True when this workflow performs (or gates) a release.
    pub release: bool,
}

/// The lint rules that can fire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublishRule {
    /// Internal crate without an explicit `publish = false`.
    InternalCrateNotPublishFalse,
    /// Release workflow passes `--no-verify` to cargo publish.
    ForbiddenNoVerify,
    /// Release workflow passes `--allow-dirty` to cargo publish.
    ForbiddenAllowDirty,
    /// Release workflow publishes without a `--dry-run` pass.
    MissingDryRun,
}

/// One lint finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishFinding {
    pub rule: PublishRule,
    pub subject: String,
    pub detail: String,
}

fn publish_lines(contents: &str) -> Vec<&str> {
    contents
        .lines()
        .filter(|l| l.contains("cargo publish"))
        .collect()
}

/// Run the lint over crate and workflow snapshots. Findings
/// follow input order (crates first, then workflows), so output
/// is stable for scheduled diffs.
pub fn lint(crates: &[CrateSnapshot], workflows: &[WorkflowSnapshot]) -> Vec<PublishFinding> {
    let mut findings = Vec::new();
    for c in crates {
        if !c.internal {
            continue;
        }
        let explicit_false = matches!(&c.publish, Some(v) if v.trim() == "false");
        if !explicit_false {
            let state = match &c.publish {
                None => "no publish key at all".to_string(),
                Some(v) => format!("publish = {v}"),
            };
            findings.push(PublishFinding {
                rule: PublishRule::InternalCrateNotPublishFalse,
                subject: c.name.clone(),
                detail: format!(
                    "internal crate {} has {state}; internal workspace crates \
                     must set publish = false explicitly",
                    c.name
                ),
            });
        }
    }
    for w in workflows {
        if !w.release {
            continue;
        }
        let lines = publish_lines(&w.contents);
        if lines.iter().any(|l| l.contains("--no-verify")) {
            findings.push(PublishFinding {
                rule: PublishRule::ForbiddenNoVerify,
                subject: w.name.clone(),
                detail: format!(
                    "release workflow {} runs cargo publish with --no-verify; \
                     verification must not be skipped on release publishes",
                    w.name
                ),
            });
        }
        if lines.iter().any(|l| l.contains("--allow-dirty")) {
            findings.push(PublishFinding {
                rule: PublishRule::ForbiddenAllowDirty,
                subject: w.name.clone(),
                detail: format!(
                    "release workflow {} runs cargo publish with --allow-dirty; \
                     releases must publish from a clean tree",
                    w.name
                ),
            });
        }
        let publishes = lines.iter().any(|l| !l.contains("--dry-run"));
        let has_dry_run = w.contents.contains("--dry-run");
        if publishes && !has_dry_run {
            findings.push(PublishFinding {
                rule: PublishRule::MissingDryRun,
                subject: w.name.clone(),
                detail: format!(
                    "release workflow {} publishes without a cargo publish \
                     --dry-run pass on the release PR",
                    w.name
                ),
            });
        }
    }
    findings
}
