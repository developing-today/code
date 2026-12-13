//! CronJob manifest lint contract (issue #24830). Oracles:
//! the Kubernetes CronJob contract — `spec.startingDeadlineSeconds`
//! bounds how late a missed schedule may still start a job;
//! unset (or huge) means a controller restart can replay an
//! unbounded backlog of missed runs, and too small makes the
//! deadline unusable under ordinary scheduling jitter.
//! `spec.concurrencyPolicy` decides whether overlapping runs
//! of the same job may execute; left unset it silently defaults
//! to `Allow`, so a render that never made the choice carries
//! an accidental concurrency semantics.
//!
//! The lint (the issue title's floor with the issue body's
//! ceiling — the two disagree, and the claim note on #24830
//! records the reconciliation): every CronJob in a rendered
//! manifest set must set `startingDeadlineSeconds` explicitly,
//! as an integer within [15, 300], and must set
//! `concurrencyPolicy` explicitly to one of `Allow`, `Forbid`,
//! `Replace`. Whether a particular job is non-reentrant — and
//! so must choose `Forbid` or `Replace` — is a property of the
//! job's workload, not decidable from the manifest; the
//! enforceable lint is explicitness. The module is deliberately
//! transport-free: it evaluates already-rendered manifests as
//! JSON values, so the contract can be tested in the crate's
//! normal test path.

use serde_json::Value;

/// Smallest permitted `startingDeadlineSeconds` (issue title).
pub const MIN_STARTING_DEADLINE_SECONDS: i64 = 15;

/// Largest permitted `startingDeadlineSeconds` (issue body:
/// bounded missed-schedule window).
pub const MAX_STARTING_DEADLINE_SECONDS: i64 = 300;

/// The three `concurrencyPolicy` values the Kubernetes API
/// defines; a compliant CronJob names one explicitly.
pub const CONCURRENCY_POLICIES: [&str; 3] = ["Allow", "Forbid", "Replace"];

/// One way a CronJob fails the lint.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Problem {
    /// `spec.startingDeadlineSeconds` is absent.
    MissingStartingDeadline,
    /// `spec.startingDeadlineSeconds` is present but not an
    /// integer.
    StartingDeadlineNotInteger,
    /// `spec.startingDeadlineSeconds` is an integer outside
    /// [MIN, MAX]; carries the offending value.
    StartingDeadlineOutOfRange(i64),
    /// `spec.concurrencyPolicy` is absent (so it silently
    /// defaults to `Allow`).
    MissingConcurrencyPolicy,
    /// `spec.concurrencyPolicy` names no defined policy;
    /// carries the offending value's JSON rendering.
    UnknownConcurrencyPolicy(String),
}

/// One CronJob's lint findings.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Finding {
    /// The CronJob's namespace (`"default"` when unset).
    pub namespace: String,
    /// The CronJob's name.
    pub name: String,
    /// Every problem found, deadline problems first.
    pub problems: Vec<Problem>,
}

/// Iterate the manifest documents in a rendered output: a
/// top-level array, a `{"items": [...]}` list object, or a
/// single document.
fn documents(doc: &Value) -> Vec<&Value> {
    match doc {
        Value::Array(items) => items.iter().collect(),
        Value::Object(map) => match map.get("items") {
            Some(Value::Array(items)) => items.iter().collect(),
            _ => vec![doc],
        },
        _ => Vec::new(),
    }
}

/// Lint one CronJob document; `None` when it is compliant.
fn lint_cronjob(doc: &Value) -> Option<Finding> {
    let metadata = doc.get("metadata");
    let namespace = metadata
        .and_then(|m| m.get("namespace"))
        .and_then(Value::as_str)
        .unwrap_or("default")
        .to_string();
    let name = metadata
        .and_then(|m| m.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let spec = doc.get("spec");
    let mut problems = Vec::new();
    match spec.and_then(|s| s.get("startingDeadlineSeconds")) {
        None => problems.push(Problem::MissingStartingDeadline),
        Some(v) => match v.as_i64() {
            None => problems.push(Problem::StartingDeadlineNotInteger),
            Some(secs) => {
                if !(MIN_STARTING_DEADLINE_SECONDS..=MAX_STARTING_DEADLINE_SECONDS).contains(&secs)
                {
                    problems.push(Problem::StartingDeadlineOutOfRange(secs));
                }
            }
        },
    }
    match spec.and_then(|s| s.get("concurrencyPolicy")) {
        None => problems.push(Problem::MissingConcurrencyPolicy),
        Some(Value::String(s)) if CONCURRENCY_POLICIES.contains(&s.as_str()) => {}
        Some(other) => problems.push(Problem::UnknownConcurrencyPolicy(other.to_string())),
    }
    if problems.is_empty() {
        None
    } else {
        Some(Finding {
            namespace,
            name,
            problems,
        })
    }
}

/// Evaluate the lint over a rendered manifest set. Returns one
/// [`Finding`] per non-compliant CronJob, in namespace then
/// name order; non-CronJob documents are ignored, and an empty
/// result means the render satisfies the lint.
pub fn evaluate(doc: &Value) -> Vec<Finding> {
    let mut findings: Vec<Finding> = documents(doc)
        .into_iter()
        .filter(|d| d.get("kind").and_then(Value::as_str) == Some("CronJob"))
        .filter_map(lint_cronjob)
        .collect();
    findings.sort_by(|a, b| (&a.namespace, &a.name).cmp(&(&b.namespace, &b.name)));
    findings
}
