//! C8-E unpushed-final-commit feed tests
//! (developing-today/code#9576, follow-on #16674).
//!
//! Oracle: the merged C8 design,
//! `doc/2026-11-22T01-48-21Z_design_c8_atlas_ingestion_investigation`,
//! §5 step 5 (check worktree/session state for an unpushed final
//! commit only when the authoritative state source reports it;
//! report the check time and source; never infer an unpushed
//! commit from an absent PR) and §6 (fetch failure, unavailable
//! joins, or missing telemetry are visible as per-source
//! statuses; none are converted into negative facts), plus the
//! verification contract's investigation model test (a fixture
//! graph including an unpushed-final-commit state; the result
//! must preserve evidence provenance and report all gaps).
//!
//! The feed is pure over gathered reports, so fixture reports
//! stand in for the authoritative source's reads exactly as a
//! gatherer would deliver them.

use std::collections::BTreeSet;

use atlas_core::c8_fingerprint::UnpushedCommitStatus;
use atlas_core::c8_unpushed::{WorktreeStateReport, derive_unpushed_check};

const SHA: &str = "bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222";
const SHA2: &str = "cccc3333cccc3333cccc3333cccc3333cccc3333";

fn report(
    source: &str,
    reported_at: &str,
    session: Option<&str>,
    repo: Option<&str>,
    head: Option<&str>,
    pushed: Option<bool>,
) -> WorktreeStateReport {
    WorktreeStateReport {
        source: source.to_string(),
        reported_at: reported_at.to_string(),
        session_id: session.map(|s| s.to_string()),
        repo: repo.map(|s| s.to_string()),
        head_commit: head.map(|s| s.to_string()),
        head_pushed: pushed,
    }
}

fn stated(source: &str, at: &str, pushed: bool) -> WorktreeStateReport {
    report(
        source,
        at,
        Some("ses_1"),
        Some("developing-today/code"),
        Some(SHA),
        Some(pushed),
    )
}

#[test]
fn no_reports_is_not_checked_with_no_source_named() {
    // Oracle §5 step 5 / §6: with no authoritative report the
    // check was not performed — a gap, never a negative result.
    let feed = derive_unpushed_check(&[], None);
    assert_eq!(feed.check.status, UnpushedCommitStatus::NotChecked);
    assert_eq!(feed.check.checked_at, None);
    assert_eq!(feed.check.source, None);
    assert_eq!(feed.check.commit_id, None);
    assert!(feed.check.gap_description().is_some());
    assert!(feed.gaps.is_empty());
}

#[test]
fn source_reporting_unpushed_yields_found_with_its_commit() {
    // Oracle §5 step 5: the source itself reports an unpushed
    // final commit; the check records that commit, the check
    // time, and the source.
    let feed = derive_unpushed_check(
        &[stated(
            "fleet-queue: session record",
            "2026-11-29T10:00:00Z",
            false,
        )],
        None,
    );
    assert_eq!(feed.check.status, UnpushedCommitStatus::UnpushedFound);
    assert_eq!(
        feed.check.commit_id.as_deref(),
        Some(format!("commit:developing-today/code@{SHA}").as_str())
    );
    assert_eq!(
        feed.check.checked_at.as_deref(),
        Some("2026-11-29T10:00:00Z")
    );
    assert_eq!(
        feed.check.source.as_deref(),
        Some("fleet-queue: session record")
    );
    assert!(feed.gaps.is_empty());
}

#[test]
fn all_reports_stating_pushed_yields_none_found() {
    // Oracle §5 step 5 / §6: the negative is the sources' own
    // statement — every in-scope report stated its push state
    // and none reported an unpushed commit.
    let feed = derive_unpushed_check(
        &[
            stated("fleet-queue: session record", "2026-11-29T09:00:00Z", true),
            stated("session host: worktree state", "2026-11-29T10:00:00Z", true),
        ],
        None,
    );
    assert_eq!(feed.check.status, UnpushedCommitStatus::NoneFound);
    assert_eq!(
        feed.check.checked_at.as_deref(),
        Some("2026-11-29T10:00:00Z")
    );
    assert_eq!(
        feed.check.source.as_deref(),
        Some("session host: worktree state")
    );
    assert_eq!(feed.check.commit_id, None);
    assert!(feed.gaps.is_empty());
}

#[test]
fn silent_report_blocks_the_negative() {
    // Oracle §6: a source that did not state push state is a
    // gap; the gap is never converted into a negative fact, so
    // one pushed report plus one silent report is NotChecked,
    // with the silent source named in the gaps.
    let silent = report(
        "session host: worktree state",
        "2026-11-29T11:00:00Z",
        Some("ses_2"),
        Some("developing-today/code"),
        Some(SHA2),
        None,
    );
    let feed = derive_unpushed_check(
        &[
            stated("fleet-queue: session record", "2026-11-29T09:00:00Z", true),
            silent,
        ],
        None,
    );
    assert_eq!(feed.check.status, UnpushedCommitStatus::NotChecked);
    // The most recent source consulted is named, with its time.
    assert_eq!(
        feed.check.source.as_deref(),
        Some("session host: worktree state")
    );
    assert_eq!(
        feed.check.checked_at.as_deref(),
        Some("2026-11-29T11:00:00Z")
    );
    assert_eq!(
        feed.gaps,
        vec![
            "unpushed-final-commit state not reported by session host: worktree state for session ses_2"
                .to_string()
        ]
    );
}

#[test]
fn unpushed_wins_over_pushed_and_latest_unpushed_wins() {
    // Oracle §5 step 5: an authoritative report of an unpushed
    // final commit is a finding however the other reports read;
    // among several, the most recently reported one is the
    // recorded check (deterministic re-derivation).
    let older = report(
        "fleet-queue: session record",
        "2026-11-29T09:00:00Z",
        Some("ses_1"),
        Some("developing-today/code"),
        Some(SHA),
        Some(false),
    );
    let newer = report(
        "session host: worktree state",
        "2026-11-29T10:00:00Z",
        Some("ses_2"),
        Some("developing-today/code"),
        Some(SHA2),
        Some(false),
    );
    let pushed = stated("fleet-queue: session record", "2026-11-29T11:00:00Z", true);
    let feed = derive_unpushed_check(&[older, newer, pushed], None);
    assert_eq!(feed.check.status, UnpushedCommitStatus::UnpushedFound);
    assert_eq!(
        feed.check.commit_id.as_deref(),
        Some(format!("commit:developing-today/code@{SHA2}").as_str())
    );
    assert_eq!(
        feed.check.checked_at.as_deref(),
        Some("2026-11-29T10:00:00Z")
    );
    assert_eq!(
        feed.check.source.as_deref(),
        Some("session host: worktree state")
    );
}

#[test]
fn out_of_scope_report_is_excluded_silently() {
    // Oracle §3/§6: a target outside the caller's authorized
    // scope is not represented by a placeholder or count — an
    // unpushed report for another repo contributes no status
    // and no gap.
    let mut scope = BTreeSet::new();
    scope.insert("developing-today/code".to_string());
    let foreign = report(
        "session host: worktree state",
        "2026-11-29T10:00:00Z",
        Some("ses_9"),
        Some("developing-today/other"),
        Some(SHA),
        Some(false),
    );
    let feed = derive_unpushed_check(&[foreign], Some(&scope));
    assert_eq!(feed.check.status, UnpushedCommitStatus::NotChecked);
    assert_eq!(feed.check.source, None);
    assert!(feed.gaps.is_empty());
}

#[test]
fn unpushed_without_repo_keeps_the_reported_sha() {
    // A source that names no repo still reports its commit; the
    // recorded ID is the SHA exactly as reported (no canonical
    // form is invented for it).
    let bare = report(
        "session host: worktree state",
        "2026-11-29T10:00:00Z",
        None,
        None,
        Some(SHA),
        Some(false),
    );
    let feed = derive_unpushed_check(&[bare], None);
    assert_eq!(feed.check.status, UnpushedCommitStatus::UnpushedFound);
    assert_eq!(feed.check.commit_id.as_deref(), Some(SHA));
}

#[test]
fn rederivation_is_idempotent_and_records_round_trip() {
    // Oracle §2 envelope rule / §3 idempotence: deriving twice
    // over the same reports yields the same feed, and the
    // record shapes round-trip through serde unchanged.
    let reports = vec![
        stated("fleet-queue: session record", "2026-11-29T09:00:00Z", true),
        report(
            "session host: worktree state",
            "2026-11-29T10:00:00Z",
            Some("ses_2"),
            Some("developing-today/code"),
            Some(SHA2),
            None,
        ),
    ];
    let first = derive_unpushed_check(&reports, None);
    let second = derive_unpushed_check(&reports, None);
    assert_eq!(first, second);
    let json = serde_json::to_string(&first).unwrap();
    let back: atlas_core::c8_unpushed::UnpushedFeed = serde_json::from_str(&json).unwrap();
    assert_eq!(first, back);
}
