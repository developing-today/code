use serde_json::Value;
use std::process::Command;

fn fleet() -> Command {
    Command::new(env!("CARGO_BIN_EXE_fleet"))
}

fn fixture() -> String {
    format!(
        "{}/tests/fixtures/ci-status.json",
        env!("CARGO_MANIFEST_DIR")
    )
}

#[test]
// Oracle: actual CLI exit status and JSON must match the checked-in GitHub fixture.
fn fixture_cli_reports_failures_first_and_allow_fail_only_changes_exit_status() {
    let output = fleet()
        .args(["ci", "status", "--fixture", &fixture(), "--json"])
        .output()
        .expect("run fleet ci status with fixture");
    assert_eq!(output.status.code(), Some(1));
    let body: Value = serde_json::from_slice(&output.stdout).expect("JSON status output");
    assert_eq!(body["workflows"][0]["name"], "Broken");
    assert_eq!(body["failures"][0]["last_run"]["id"], 51);
    assert!(
        body["workflows"]
            .as_array()
            .is_some_and(|rows| !rows.is_empty())
    );

    let allowed = fleet()
        .args([
            "ci",
            "status",
            "--fixture",
            &fixture(),
            "--json",
            "--allow-fail",
        ])
        .output()
        .expect("run fleet ci status with --allow-fail");
    assert_eq!(allowed.status.code(), Some(0));
    assert_eq!(allowed.stdout, output.stdout);
}

#[test]
// Oracle: #3352 requires malformed arguments to fail before fixture file access.
fn strict_arguments_are_rejected_before_fixture_access() {
    let output = fleet()
        .args([
            "ci",
            "status",
            "--fixture",
            "/missing/fixture.json",
            "--stray",
        ])
        .output()
        .expect("run fleet ci status with invalid arguments");
    assert_eq!(output.status.code(), Some(2));
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("unexpected argument '--stray'"));
    assert!(!error.contains("read fixture"));

    let missing_fixture_value = fleet()
        .args(["ci", "status", "--fixture", "--json"])
        .output()
        .expect("run fleet ci status with a valueless fixture argument");
    assert_eq!(missing_fixture_value.status.code(), Some(2));

    let help = fleet()
        .args(["ci", "status", "--help"])
        .output()
        .expect("run fleet ci status help");
    assert_eq!(help.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&help.stdout).contains("Usage: fleet ci status"));
}
