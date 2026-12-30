use std::fs;
use std::process::Command;

/// Resolves the `fleet` binary under test (#24851): a runtime
/// `CARGO_BIN_EXE_fleet` (set when the test package has been
/// relocated) wins over the compile-time path Cargo baked in.
fn fleet_bin() -> std::path::PathBuf {
    std::env::var_os("CARGO_BIN_EXE_fleet")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_BIN_EXE_fleet")))
}

fn run_case(name: &str, args: &[&str], config: Option<&str>) -> (i32, serde_json::Value) {
    let dir =
        std::env::temp_dir().join(format!("fleet-entry-ledger-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let ledger = dir.join("invocations.jsonl");
    let mut command = Command::new(fleet_bin());
    command.args(args).env("FLEET_INVOCATION_LEDGER", &ledger);
    if let Some(config) = config {
        let config_path = dir.join("config.toml");
        fs::write(&config_path, config).unwrap();
        command.env("FLEET_CONFIG", config_path);
    }
    let output = command.output().unwrap();
    let text = fs::read_to_string(&ledger).unwrap();
    let rows: Vec<serde_json::Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let _ = fs::remove_dir_all(dir);
    assert_eq!(rows.len(), 1, "one record for {name}");
    (
        output.status.code().unwrap_or(1),
        rows.into_iter().next().unwrap(),
    )
}

// oracle: #9178 — selector-less PR close/reopen is a usage error before
// invoking gh or creating a successful closure record; the entry ledger still
// records that refusal. The fake gh would report success if it were reached.
#[cfg(all(unix, feature = "gh"))]
#[test]
fn selectorless_pr_closures_never_execute_gh_or_append_closure_records() {
    use std::os::unix::fs::PermissionsExt;

    let dir = std::env::temp_dir().join(format!("fleet-pr-selector-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let script = dir.join("fake-gh");
    let calls = dir.join("calls");
    let closures = dir.join("closures.jsonl");
    let invocations = dir.join("invocations.jsonl");
    let config = dir.join("config.toml");
    fs::write(&config, "").unwrap();
    fs::write(
        &script,
        "#!/bin/sh\nprintf 'called\\n' >> \"$FAKE_GH_CALLS\"\nexit 0\n",
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let cases: &[&[&str]] = &[
        &["pr", "close"],
        &["pr", "reopen"],
        &["pr", "close", "--delete-branch"],
        &["pr", "close", "--reason", "cancelled"],
        &["pr", "reopen", "--comment", "42"],
        &["--repo", "a/b", "pr", "close"],
        &["--repo=a/b", "pr", "reopen"],
        &["-Ra/b", "pr", "close", "--reason", "cancelled"],
        &["pr", "--repo", "a/b", "reopen"],
    ];
    for args in cases {
        let output = Command::new(fleet_bin())
            .arg("gh")
            .args(*args)
            .env("FLEET_CONFIG", &config)
            .env("FLEET_GH_BIN", &script)
            .env_remove("FLEET_GH_RAW")
            .env("FAKE_GH_CALLS", &calls)
            .env("FLEET_CLOSURE_LOG", &closures)
            .env("FLEET_INVOCATION_LEDGER", &invocations)
            .output()
            .unwrap();
        assert_eq!(
            output.status.code(),
            Some(2),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("needs an item number or URL"),
            "{args:?}: {:?}",
            output
        );
        assert!(!calls.exists(), "gh executed for {args:?}");
        assert!(!closures.exists(), "closure recorded for {args:?}");
    }
    let rows: Vec<serde_json::Value> = fs::read_to_string(&invocations)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(rows.len(), cases.len());
    assert!(rows.iter().all(|row| row["exit_code"] == 2));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn entry_path_records_success_usage_error_and_config_failure_once() {
    let (code, row) = run_case("success", &["version"], None);
    assert_eq!(code, 0);
    assert_eq!(row["exit_code"], 0);

    let (code, row) = run_case("usage", &["--not-a-fleet-command"], None);
    assert_eq!(code, 2);
    assert_eq!(row["exit_code"], 2);

    let (code, row) = run_case("config-error", &["version"], Some("not = [valid toml"));
    assert_eq!(code, 2);
    assert_eq!(row["exit_code"], 2);
}
