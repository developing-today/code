//! Fixture tests for the E7 Slack chat-logs leg (#18765).
//!
//! Oracles: the acceptance criteria on #18765 — delta-only per-channel
//! cursor with replay staging nothing new, bot/heartbeat exclusion,
//! off-allowlist channels never read, the shipped allowlist is empty,
//! a dry run that changes nothing, and cursors that advance only
//! after a completed run.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use atlas_core::shards::Tier;
use atlas_core::slack_leg::{
    dry_run_slack, empty_allowlist, load_cursors, plan_slack_run, run_slack_once,
};
use atlas_core::sweep::{Measurements, RunStatus, SourceClass, pause_class};

fn healthy_measurements() -> Measurements {
    Measurements {
        src_free_bytes: 500 * 1024 * 1024 * 1024,
        src_volume_bytes: 1000 * 1024 * 1024 * 1024,
        stg_free_bytes: 500 * 1024 * 1024 * 1024,
        ..Measurements::default()
    }
}

fn fixture_root(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "atlas-slack-leg-{tag}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("fixture root");
    root
}

fn write_export(root: &Path) {
    let announcements = root.join("announcements");
    std::fs::create_dir_all(&announcements).expect("channel dir");
    std::fs::write(
        announcements.join("2026-12-01.json"),
        r#"[
          {"type":"message","user":"U1","text":"deploy approved","ts":"100.000001"},
          {"type":"message","bot_id":"B1","text":"build finished","ts":"100.000002"},
          {"type":"message","subtype":"bot_message","text":"ci passed","ts":"100.000003"},
          {"type":"message","heartbeat":true,"text":"ping","ts":"100.000004"},
          {"type":"message","user":"U2","text":"ship it","ts":"100.000005"}
        ]"#,
    )
    .expect("daily export");
    // Off-allowlist channel whose contents are not valid JSON at all:
    // if the leg ever opened this file, discovery would error.
    let off_list = root.join("secret-plans");
    std::fs::create_dir_all(&off_list).expect("off-list channel dir");
    std::fs::write(off_list.join("2026-12-01.json"), "this is not json").expect("off-list file");
}

fn allowlist() -> HashSet<String> {
    HashSet::from(["announcements".to_owned()])
}

/// Oracle: the shipped allowlist is empty, so a default-configured
/// leg stages nothing even over a populated export.
#[test]
fn empty_allowlist_reads_nothing() {
    let root = fixture_root("empty");
    let state = root.with_extension("state");
    write_export(&root);
    let plan = plan_slack_run(
        &state,
        &root,
        &empty_allowlist(),
        "fixture-host",
        "run-1",
        "batch-1",
        "2026-12-02T00:00:00Z",
        1,
        healthy_measurements(),
        |_| Tier::Internal,
    )
    .expect("plan with empty allowlist");
    assert!(plan.items.is_empty());
    assert!(plan.request.candidates.is_empty());
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&state);
}

/// Oracle: the cursor delta stages each human message once — bots and
/// heartbeats reject as no-question, the off-allowlist channel is
/// never read, the cursor lands on the greatest ts read, and a
/// replay of the same export stages nothing new.
#[test]
fn cursor_delta_filter_and_replay() {
    let root = fixture_root("delta");
    let state = root.with_extension("state");
    write_export(&root);

    let plan = plan_slack_run(
        &state,
        &root,
        &allowlist(),
        "fixture-host",
        "run-1",
        "batch-1",
        "2026-12-02T00:00:00Z",
        1,
        healthy_measurements(),
        |_| Tier::Internal,
    )
    .expect("first plan");
    assert_eq!(plan.request.source_class, SourceClass::ChatLogs);
    assert_eq!(plan.items.len(), 5, "only the allowlisted channel is read");
    let bots = plan
        .items
        .iter()
        .filter(|item| item.facts.bot_or_heartbeat)
        .count();
    assert_eq!(bots, 3, "bot_id, bot_message subtype and heartbeat all flag");

    let outcome = run_slack_once(&state, &plan).expect("first run");
    assert_eq!(outcome.status, RunStatus::Completed);
    let report = outcome.report.expect("report row");
    assert_eq!(report.items_accepted, 2);
    assert_eq!(report.items_rejected, 3);
    assert!(outcome.records.iter().all(|record| {
        record.reason_code.as_deref() != Some("no-question")
            || record.outcome == "rejected"
    }));

    let cursors = load_cursors(&state).expect("cursors after run");
    assert_eq!(
        cursors.channels.get("announcements").map(String::as_str),
        Some("100.000005")
    );

    let replay = plan_slack_run(
        &state,
        &root,
        &allowlist(),
        "fixture-host",
        "run-2",
        "batch-2",
        "2026-12-02T01:00:00Z",
        2,
        healthy_measurements(),
        |_| Tier::Internal,
    )
    .expect("replay plan");
    assert!(replay.items.is_empty(), "consumed range stages nothing new");
    let outcome = run_slack_once(&state, &replay).expect("replay run");
    assert_eq!(outcome.report.expect("replay report").items_accepted, 0);

    // A genuinely new message past the cursor is the only delta.
    std::fs::write(
        root.join("announcements").join("2026-12-02.json"),
        r#"[{"type":"message","user":"U1","text":"follow-up","ts":"100.000009"}]"#,
    )
    .expect("next day export");
    let delta = plan_slack_run(
        &state,
        &root,
        &allowlist(),
        "fixture-host",
        "run-3",
        "batch-3",
        "2026-12-02T02:00:00Z",
        3,
        healthy_measurements(),
        |_| Tier::Internal,
    )
    .expect("delta plan");
    assert_eq!(delta.items.len(), 1);
    assert_eq!(delta.items[0].facts.source_ref, "slack:announcements:100.000009");

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&state);
}

/// Oracle: a dry run reports what would stage and writes nothing —
/// no cursor file, no sweep state.
#[test]
fn dry_run_changes_nothing() {
    let root = fixture_root("dry");
    let state = root.with_extension("state");
    write_export(&root);
    let lines = dry_run_slack(&state, &root, &allowlist(), "fixture-host", |_| {
        Tier::Internal
    })
    .expect("dry run");
    assert_eq!(
        lines
            .iter()
            .filter(|line| line.starts_with("would stage"))
            .count(),
        2
    );
    assert_eq!(
        lines
            .iter()
            .filter(|line| line.contains("would reject (no-question)"))
            .count(),
        3
    );
    assert!(!state.join("slack-cursors.json").exists());
    assert!(!state.join("sweep-state.json").exists());
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&state);
}

/// Oracle: a run that does not complete (class paused) advances no
/// cursor, so the whole delta is re-offered once the class resumes.
#[test]
fn incomplete_run_advances_no_cursor() {
    let root = fixture_root("paused");
    let state = root.with_extension("state");
    write_export(&root);
    pause_class(&state, SourceClass::ChatLogs, "fixture-host").expect("pause class");
    let plan = plan_slack_run(
        &state,
        &root,
        &allowlist(),
        "fixture-host",
        "run-1",
        "batch-1",
        "2026-12-02T00:00:00Z",
        1,
        healthy_measurements(),
        |_| Tier::Internal,
    )
    .expect("plan");
    let outcome = run_slack_once(&state, &plan).expect("paused run");
    assert_eq!(outcome.status, RunStatus::PausedClass);
    assert!(load_cursors(&state)
        .expect("cursors")
        .channels
        .is_empty());
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&state);
}
