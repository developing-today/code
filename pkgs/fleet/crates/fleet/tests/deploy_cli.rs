//! `fleet deploy` integration tests through the real compiled binary.
#![cfg(feature = "deploy")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// Resolves the `fleet` binary under test (#24851): a runtime
/// `CARGO_BIN_EXE_fleet` (set when the test package has been
/// relocated) wins over the compile-time path Cargo baked in.
fn fleet_bin() -> std::path::PathBuf {
    std::env::var_os("CARGO_BIN_EXE_fleet")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_BIN_EXE_fleet")))
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("fleet-deploy-cli-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn fleet(dir: &Path, args: &[&str]) -> Output {
    Command::new(fleet_bin())
        .args(args)
        .current_dir(dir)
        .env("HOME", dir)
        .env("XDG_STATE_HOME", dir.join("state"))
        .env("FLEET_INVOCATION_LEDGER", dir.join("ledger.jsonl"))
        .output()
        .unwrap()
}

fn run_git(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=t@example.com",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn git_available() -> bool {
    Command::new("git")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[test]
fn usage_errors_exit_2_before_touching_fs_or_git() {
    let dir = scratch("usage");
    // Nonexistent repo + bad flag MUST exit 2 (usage), not 4 (git/registry error).
    let out = fleet(
        &dir,
        &[
            "deploy",
            "plan",
            "--repo",
            "/nonexistent-canary-repo",
            "--sha",
            "d11a847846300854ebb922824b6f9f4277833e30",
            "--unknown-flag",
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let help = fleet(&dir, &["deploy", "plan", "--help"]);
    assert_eq!(help.status.code(), Some(0));

    let rhelp = fleet(&dir, &["deploy", "registry", "check", "--help"]);
    assert_eq!(rhelp.status.code(), Some(0));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn plan_returns_exit_3_on_blocked_unmapped_and_exit_4_on_invalid_registry() {
    if !git_available() {
        eprintln!("SKIPPED: git not found in environment");
        return;
    }
    let dir = scratch("blocked");
    let repo = dir.join("repo");
    fs::create_dir_all(repo.join("deploy")).unwrap();
    fs::create_dir_all(repo.join("p/u0")).unwrap();
    fs::create_dir_all(repo.join("unmapped")).unwrap();

    let reg = r#"{
  "schema": "deploy-units/v1",
  "map_version": 1,
  "defaults": { "unmapped_policy": "block", "ignored_globs": [], "bot_globs": [] },
  "shared": {},
  "units": [{
    "id": "u0",
    "kind": "worker",
    "owner": "t",
    "paths": ["p/u0/**"],
    "build": { "tool": "wrangler", "target": null, "remote_only": true },
    "test": { "suite": null, "registry": null },
    "artifact": { "type": "worker-version", "name": "u0", "identity": "sha256" },
    "destination": { "class": "cloudflare-worker", "environment": "production", "serialize_key": "u0/production" },
    "verify": { "kind": "none", "url": null, "expect": null },
    "tags": { "prefix": "u0", "legacy_ignore": [] },
    "migration": { "status": "not-started", "issue": null, "exclusion_reason": null }
  }],
  "exclusions": [],
  "classified_paths": []
}"#;
    fs::write(repo.join("deploy/units.json"), reg).unwrap();
    fs::write(repo.join("p/u0/index.ts"), "export default {}\n").unwrap();
    fs::write(repo.join("unmapped/oops.txt"), "x\n").unwrap();

    run_git(&repo, &["init"]);
    run_git(&repo, &["add", "-A"]);
    run_git(&repo, &["commit", "-m", "init"]);
    let sha = run_git(&repo, &["rev-parse", "HEAD"]);

    let out = fleet(
        &dir,
        &[
            "deploy",
            "plan",
            "--repo",
            repo.to_str().unwrap(),
            "--sha",
            &sha,
            "--format",
            "json",
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(3),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let val: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid plan json");
    assert_eq!(val["schema"], "deploy-plan/v1");
    assert_eq!(val["promote_allowed"], false);

    // registry check exits 4 when unmapped paths exist, still printing JSON.
    let rc = fleet(
        &dir,
        &[
            "deploy",
            "registry",
            "check",
            "--repo",
            repo.to_str().unwrap(),
            "--sha",
            &sha,
            "--format",
            "json",
        ],
    );
    assert_eq!(
        rc.status.code(),
        Some(4),
        "stderr={}",
        String::from_utf8_lossy(&rc.stderr)
    );
    let rval: serde_json::Value = serde_json::from_slice(&rc.stdout).expect("valid check json");
    assert_eq!(rval["schema"], "deploy-registry-check/v1");
    assert_eq!(rval["ok"], false);

    // Invalid registry override exits 4.
    let bad = dir.join("bad.json");
    fs::write(&bad, r#"{"schema":"wrong"}"#).unwrap();
    let bad_out = fleet(
        &dir,
        &[
            "deploy",
            "plan",
            "--repo",
            repo.to_str().unwrap(),
            "--sha",
            &sha,
            "--registry",
            bad.to_str().unwrap(),
        ],
    );
    assert_eq!(bad_out.status.code(), Some(4));

    let _ = fs::remove_dir_all(&dir);
}
