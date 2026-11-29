//! C8 error-driven investigation — unpushed-final-commit feed
//! (design slice C8-E, developing-today/code#9576, follow-on
//! #16674).
//!
//! The fingerprint core ([`crate::c8_fingerprint`]) records the
//! step-5 unpushed-final-commit check exactly as an authoritative
//! state source reported it, and performs no check itself. This
//! module is the check's live data feed — design §5 step 5:
//! check worktree/session state for an unpushed final commit
//! only when the authoritative state source reports it, report
//! the check time and source, and never infer an unpushed commit
//! from an absent PR.
//!
//! Like the provenance join ([`crate::c8_provenance`]), this
//! module fetches nothing. A gatherer reads the authoritative
//! worktree/session state source (the fleet queue's session
//! records, the session host's worktree state) into the plain
//! report below; the derivation of the core's
//! [`UnpushedCommitCheck`] from those reports is pure and
//! deterministic, so the design's investigation model test
//! exercises it against fixture reports. The derivation adds the
//! step-5 discipline the core's bare record cannot express:
//!
//! - [`UnpushedCommitStatus::UnpushedFound`] only when a report
//!   itself states the final commit is unpushed. The recorded
//!   commit is the one the source reported, under its canonical
//!   ID when the report names the repo.
//! - [`UnpushedCommitStatus::NoneFound`] only when every
//!   in-scope report states its push state and none states an
//!   unpushed commit. A silent report blocks the negative: a
//!   source that did not state push state is a gap, and a gap is
//!   never converted into a negative fact (design §6).
//! - [`UnpushedCommitStatus::NotChecked`] when no in-scope
//!   report states a push state, or when some in-scope report is
//!   silent and none reports an unpushed commit. The check names
//!   the most recent source consulted and when, so the record
//!   shows who was asked; the gap stays a gap.
//! - A report naming a repo outside the caller's authorized
//!   scope is excluded **silently**: it contributes no status
//!   and no gap that names or counts it (§3/§6 — an excluded
//!   target is not represented by a discoverable placeholder).
//!
//! When several reports state an unpushed commit, the most
//! recently reported one wins; ties break deterministically on
//! source, session, and commit, so re-deriving over the same
//! reports is idempotent.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::c8_fingerprint::{UnpushedCommitCheck, UnpushedCommitStatus};
use crate::c8_provenance::commit_id;

/// Version of the C8-E unpushed-feed record shapes
/// (additive-only changes, as in the design §2 envelope rule).
pub const C8_UNPUSHED_SCHEMA_VERSION: u32 = 1;

/// One worktree/session state report, as a gatherer read it from
/// the authoritative state source. Only the source's identity
/// and report time are always present; every state field is
/// optional in the source, and absence is meaningful — it is
/// preserved as unavailability, never filled in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeStateReport {
    /// The authoritative state source that produced this report
    /// (e.g. the queue's session record, the session host's
    /// worktree state). A check derived from reports names the
    /// source it rests on (design §5 step 5).
    pub source: String,
    /// When the source was checked / produced this report
    /// (RFC 3339; compared lexicographically, the C8 convention).
    pub reported_at: String,
    /// Session the reported worktree belongs to, when the
    /// source names one (#9075).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// Repository of the reported worktree, when the source
    /// names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    /// The worktree's final (HEAD) commit, as the source
    /// reports it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head_commit: Option<String>,
    /// Whether the source reports the final commit as pushed:
    /// `Some(true)` pushed, `Some(false)` unpushed, `None` the
    /// source did not state push state — a gap, not a negative.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head_pushed: Option<bool>,
}

/// The result of deriving the step-5 check from gathered
/// reports: the check itself, in the core's record shape, with
/// the gap lines the silent reports contribute (collected for
/// the bundle's gap list, as in the provenance join).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnpushedFeed {
    pub check: UnpushedCommitCheck,
    pub gaps: Vec<String>,
}

/// Deterministic ordering key for competing reports: most
/// recent report wins; ties break on source, session, commit.
fn report_key(
    report: &WorktreeStateReport,
) -> (&str, &str, Option<&str>, Option<&str>) {
    (
        report.reported_at.as_str(),
        report.source.as_str(),
        report.session_id.as_deref(),
        report.head_commit.as_deref(),
    )
}

/// The gap line one silent report contributes: the source was
/// consulted but did not state push state for its worktree.
fn silent_gap(report: &WorktreeStateReport) -> String {
    match &report.session_id {
        Some(session) => format!(
            "unpushed-final-commit state not reported by {} for session {session}",
            report.source
        ),
        None => format!(
            "unpushed-final-commit state not reported by {}",
            report.source
        ),
    }
}

/// Derive the step-5 unpushed-final-commit check (design §5
/// step 5) from the worktree/session state reports a gatherer
/// read from the authoritative state source.
///
/// `authorized_repos` is the caller's authorized scope by
/// owning repository; `None` states no restriction (the
/// gathered reports are the scope). A report naming a repo
/// outside the scope is excluded silently — no status, no gap.
pub fn derive_unpushed_check(
    reports: &[WorktreeStateReport],
    authorized_repos: Option<&BTreeSet<String>>,
) -> UnpushedFeed {
    let in_scope = |report: &WorktreeStateReport| match &report.repo {
        Some(repo) => authorized_repos.is_none_or(|set| set.contains(repo)),
        None => true,
    };
    let scoped: Vec<&WorktreeStateReport> = reports.iter().filter(|r| in_scope(r)).collect();

    let mut gaps: Vec<String> = scoped
        .iter()
        .filter(|r| r.head_pushed.is_none())
        .map(|r| silent_gap(r))
        .collect();
    gaps.sort();
    gaps.dedup();

    // An unpushed commit an authoritative source itself reports
    // is found, however the other reports read.
    let unpushed: Vec<&&WorktreeStateReport> = scoped
        .iter()
        .filter(|r| r.head_pushed == Some(false))
        .collect();
    if let Some(report) = unpushed.iter().max_by_key(|r| report_key(r)) {
        let commit_id = match (&report.repo, &report.head_commit) {
            (Some(repo), Some(sha)) => Some(commit_id(repo, sha)),
            (_, Some(sha)) => Some(sha.clone()),
            _ => None,
        };
        return UnpushedFeed {
            check: UnpushedCommitCheck::reported(
                UnpushedCommitStatus::UnpushedFound,
                report.reported_at.clone(),
                report.source.clone(),
                commit_id,
            ),
            gaps,
        };
    }

    let stated: Vec<&&WorktreeStateReport> = scoped
        .iter()
        .filter(|r| r.head_pushed == Some(true))
        .collect();
    let silent = scoped.len() - stated.len();
    if !stated.is_empty() && silent == 0 {
        // Every in-scope report stated its push state and none
        // reported an unpushed commit: the negative is the
        // sources' own statement, not an inference.
        let report = stated.iter().max_by_key(|r| report_key(r)).unwrap();
        return UnpushedFeed {
            check: UnpushedCommitCheck::reported(
                UnpushedCommitStatus::NoneFound,
                report.reported_at.clone(),
                report.source.clone(),
                None,
            ),
            gaps,
        };
    }

    // Not performed: nothing stated a push state, or a silent
    // report leaves the negative unproven. When a source was
    // consulted, name the most recent one and when — the record
    // shows who was asked; the gap stays a gap. The feed's gap
    // list carries only the per-report lines above; the check's
    // own generic gap line is the core assembly's to add.
    let check = match scoped.iter().max_by_key(|r| report_key(r)) {
        Some(report) => UnpushedCommitCheck {
            status: UnpushedCommitStatus::NotChecked,
            checked_at: Some(report.reported_at.clone()),
            source: Some(report.source.clone()),
            commit_id: None,
        },
        None => UnpushedCommitCheck::not_checked(),
    };
    UnpushedFeed { check, gaps }
}
