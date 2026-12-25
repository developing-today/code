//! Oracle: the `atlas-chats` leg CLI (#18762) follows the Atlas CLI
//! family contract (#15766), prints a runner request without writing
//! state, refuses a first run that would be a backfill, and stages a
//! Claude export drop end to end, then stages nothing on a replay.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use atlas_core::version::version_string;

/// Resolves the `atlas-chats` binary under test: a runtime `CARGO_BIN_EXE_atlas-chats`
/// (set when the test package has been relocated) wins over the
/// compile-time path Cargo baked in at build time.
fn atlas_chats_bin() -> PathBuf {
    std::env::var_os("CARGO_BIN_EXE_atlas-chats")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_atlas-chats")))
}

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "atlas-chats-cli-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn chats(args: &[&str]) -> Output {
    Command::new(atlas_chats_bin()).args(args).output().unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

/// One Claude export with two conversations, its mtime a day back so it
/// has settled.
fn claude_drop(dir: &Path) -> PathBuf {
    let drop = dir.join("claude");
    let export = drop.join("export-1");
    std::fs::create_dir_all(&export).unwrap();
    let body = serde_json::json!([
        {"uuid": "c1", "name": "One", "created_at": "2026-12-01T00:00:00Z",
         "chat_messages": [{"sender": "human", "text": "hello", "created_at": "2026-12-01T00:00:01Z"},
                           {"sender": "assistant", "text": "hi", "created_at": "2026-12-01T00:00:02Z"}]},
        {"uuid": "c2", "name": "Two", "created_at": "2026-12-01T00:00:00Z",
         "chat_messages": [{"sender": "human", "text": "plan?", "created_at": "2026-12-01T00:00:01Z"}]}
    ]);
    let path = export.join("conversations.json");
    std::fs::write(&path, body.to_string()).unwrap();
    let day_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(86_400);
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(day_ago)
        .unwrap();
    drop
}

#[test]
fn version_and_usage_follow_the_family_contract() {
    let version = chats(&["--version"]);
    assert!(version.status.success());
    assert_eq!(
        stdout(&version),
        format!(
            "atlas-chats {}\n",
            version_string(env!("CARGO_PKG_VERSION"))
        )
    );
    assert!(chats(&["--help"]).status.success());
    assert_eq!(chats(&[]).status.code(), Some(2));
    assert_eq!(
        chats(&["--state-dir", "/nonexistent", "run"]).status.code(),
        Some(2)
    );
}

#[test]
fn request_prints_a_runner_request_and_writes_nothing() {
    let dir = temp_dir("request");
    let drop = claude_drop(&dir);
    let state = dir.join("state");
    let output = chats(&[
        "--state-dir",
        state.to_str().unwrap(),
        "request",
        "--host",
        "laptop",
        "--claude-export",
        drop.to_str().unwrap(),
    ]);
    assert!(output.status.success(), "{output:?}");
    let request: atlas_core::sweep::RunRequest = serde_json::from_str(&stdout(&output)).unwrap();
    assert_eq!(request.candidates.len(), 2);
    assert!(!state.exists());
}

#[test]
fn a_first_run_without_a_start_point_is_refused() {
    let dir = temp_dir("backfill");
    let drop = claude_drop(&dir);
    let state = dir.join("state");
    let stage = dir.join("stage.db");
    atlas_core::stage::provision_staging_db(&stage).unwrap();
    let output = chats(&[
        "--state-dir",
        state.to_str().unwrap(),
        "run",
        "--host",
        "laptop",
        "--stage-db",
        stage.to_str().unwrap(),
        "--unit",
        "unit-1",
        "--claude-export",
        drop.to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("backfill"));
    assert!(!state.exists());
}

#[test]
fn run_stages_the_drop_then_a_replay_stages_nothing() {
    let dir = temp_dir("run");
    let drop = claude_drop(&dir);
    let state = dir.join("state");
    let stage = dir.join("stage.db");
    atlas_core::stage::provision_staging_db(&stage).unwrap();
    let base = [
        "--state-dir",
        state.to_str().unwrap(),
        "run",
        "--host",
        "laptop",
        "--stage-db",
        stage.to_str().unwrap(),
        "--unit",
        "unit-1",
        "--claude-export",
        drop.to_str().unwrap(),
    ];
    let mut first_args = base.to_vec();
    first_args.extend(["--since-unix", "0"]);
    let first = chats(&first_args);
    assert!(first.status.success(), "{first:?}");
    let doc: serde_json::Value = serde_json::from_str(&stdout(&first)).unwrap();
    assert_eq!(doc["status"], "Completed", "{doc}");
    assert_eq!(doc["files_after"], 1);
    let staged = atlas_core::stage::list_staged_items_in_db(&stage, Some("unit-1")).unwrap();
    assert_eq!(staged.len(), 3);

    let replay = chats(&base);
    assert!(replay.status.success(), "{replay:?}");
    let doc: serde_json::Value = serde_json::from_str(&stdout(&replay)).unwrap();
    assert_eq!(doc["records"].as_array().unwrap().len(), 0);
    let staged = atlas_core::stage::list_staged_items_in_db(&stage, Some("unit-1")).unwrap();
    assert_eq!(staged.len(), 3);
}
