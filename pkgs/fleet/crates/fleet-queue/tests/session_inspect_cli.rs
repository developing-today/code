use serde_json::{Value, json};
use std::process::Command;

/// Resolves the `repo-queue` binary under test (#24851): a runtime
/// `CARGO_BIN_EXE_repo-queue` (set when the test package has been
/// relocated) wins over the compile-time path Cargo baked in.
fn repo_queue_bin() -> std::path::PathBuf {
    std::env::var_os("CARGO_BIN_EXE_repo-queue")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_BIN_EXE_repo-queue")))
}

fn run(state: &std::path::Path, tail: &[&str]) -> std::process::Output {
    Command::new(repo_queue_bin())
        .args(["session", "inspect"])
        .args(tail)
        .env("FLEET_PLACE_STATE", state)
        .env("FLEET_PLACE_REMOTE", "off")
        .env("FLEET_PLACE_COORD", "off")
        // Any accidental runner/GitHub command is unavailable.
        .env("PATH", "")
        .output()
        .expect("run session inspect")
}

#[test]
fn inspect_cli_is_read_only_and_reports_named_errors() {
    // Oracle: byte-identical store + unchanged directory entries, JSON raw snapshot,
    // and successful inspection with no executable dispatch transport available.
    let dir = std::env::temp_dir().join(format!("fleet-inspect-{}", std::process::id()));
    let state = dir.join("absent");
    let help = run(&state, &["--help"]);
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("read-only"));
    for args in [
        vec![],
        vec!["fp_test", "extra"],
        vec!["fp_test", "--mine"],
        vec!["fp_test", "--registry", "anything"],
    ] {
        assert_eq!(run(&state, &args).status.code(), Some(2));
    }
    let missing = run(&state, &["missing", "--json"]);
    assert!(missing.status.success());
    assert!(
        !state.exists(),
        "reads/help/usage must not create state or lock directories"
    );
    std::fs::create_dir_all(&state).unwrap();
    let session = json!({"handle":"fp_test","state":"queued","claim_handle":"claim_test",
        "job":{"command":"never execute", "ref":"original"},"updated_at":"old"});
    let bytes = serde_json::to_vec(&json!({"sessions":{"fp_test":session}})).unwrap();
    let file = state.join("sessions.json");
    std::fs::write(&file, &bytes).unwrap();
    let result = run(&state, &["fp_test", "--json"]);
    assert!(result.status.success(), "{:?}", result);
    let out: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(out["session"], session);
    assert_eq!(
        out["coordinator_read_error"],
        "placement coordinator disabled"
    );
    assert_eq!(out["session_read_error"], "placement remote disabled");
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
    assert_eq!(std::fs::read_dir(&state).unwrap().count(), 1);
    std::fs::write(&file, b"invalid json").unwrap();
    let result = run(&state, &["fp_test", "--json"]);
    let out: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert!(out["local_read_error"].is_string());
    assert_eq!(std::fs::read(&file).unwrap(), b"invalid json");
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(state).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
