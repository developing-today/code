//! Integration tests for `fleet release`, `fleet pre-release`, `fleet version`
//! (v2 + legacy no-arg compat), and `fleet build` through the real binary.
#![cfg(feature = "release")]

use std::process::{Command, Output};

fn fleet(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fleet"))
        .args(args)
        .output()
        .expect("spawn fleet binary")
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn version_no_args_preserves_legacy_derived_version_line() {
    let out = fleet(&["version"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let body = stdout(&out);
    assert!(
        body.contains("Derived version:"),
        "missing Derived version line: {body}"
    );
}

#[test]
fn help_flags_exit_zero_for_all_release_builtins() {
    for args in [
        &["release", "--help"][..],
        &["pre-release", "--help"][..],
        &["version", "--help"][..],
        &["build", "--help"][..],
    ] {
        let out = fleet(args);
        assert_eq!(
            out.status.code(),
            Some(0),
            "args={args:?} stderr={}",
            stderr(&out)
        );
    }
}

#[test]
fn strict_argument_contract_rejects_bad_invocations_exit_2() {
    let bad_cases: &[&[&str]] = &[
        &["release", "--bogus"],
        &["release", "--unit"],
        &["release", "--unit=pm", "--sha"],
        &[
            "release",
            "--from",
            "repo/v0.1.0-dev.1+x",
            "--evidence",
            "ev.json",
        ],
        &["release", "records", "--source", "magic"],
        &["release", "attempt", "--unit", "pm", "--sha", "abc"],
        &["release", "audit", "--bogus"],
        &["pre-release", "--no-latest"],
        &["pre-release", "--from", "repo/v0.1.0-dev.1+x"],
        &["version", "--unknown"],
        &["version", "--class", "feature"],
        &["build"],
        &["build", "--unit", "fleet", "--commit", "--dirty"],
        &["build", "--unit", "fleet", "--bogus"],
        &["build", "--unit", "fleet", "--deploy-dir"],
        &["build", "--unit", "fleet", "--enrollment"],
    ];
    for args in bad_cases {
        let out = fleet(args);
        assert_eq!(
            out.status.code(),
            Some(2),
            "expected exit 2 for {args:?}, got {:?} stderr={}",
            out.status.code(),
            stderr(&out)
        );
    }
}

#[test]
fn fleet_build_derives_tag_and_enforces_dirty_deploy_dir_contract() {
    // Oracle: #25901 & R-PRE-5 — real `fleet build` binary derives scoped unit version
    // from git tags/distance and distinguishes dirty-deploy-dir vs dirty-tree (exit 3).
    use std::fs;
    use std::path::PathBuf;

    let tmp = std::env::temp_dir().join(format!("fleet-build-int-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(tmp.join("pkgs/fleet")).expect("mkdir fleet");
    fs::create_dir_all(tmp.join("pkgs/other")).expect("mkdir other");
    fs::create_dir_all(tmp.join("deploy")).expect("mkdir deploy");

    let run_git = |args: &[&str]| {
        let out = Command::new("git")
            .arg("-C")
            .arg(&tmp)
            .args(args)
            .output()
            .expect("spawn git");
        assert!(out.status.success(), "git {args:?}: {}", stderr(&out));
    };

    run_git(&["init", "-b", "main"]);
    run_git(&["config", "user.email", "test@example.com"]);
    run_git(&["config", "user.name", "Fleet Test"]);
    fs::write(tmp.join("pkgs/fleet/main.rs"), "fn main() {}\n").unwrap();
    fs::write(tmp.join("pkgs/other/note.txt"), "ok\n").unwrap();
    fs::write(
        tmp.join("deploy/units.json"),
        r#"{"schema":"deploy-units/v1","units":[{"id":"fleet","paths":["pkgs/fleet/**"],"excludes":[]}]}"#,
    )
    .unwrap();
    run_git(&["add", "."]);
    run_git(&["commit", "-m", "init"]);
    run_git(&["tag", "fleet/v0.4.2"]);
    fs::write(tmp.join("pkgs/fleet/main.rs"), "fn main() { /* v2 */ }\n").unwrap();
    run_git(&["add", "pkgs/fleet/main.rs"]);
    run_git(&["commit", "-m", "bump"]);

    let repo_arg = tmp.to_string_lossy().into_owned();
    let clean = fleet(&[
        "build",
        "--unit",
        "fleet",
        "--repo-dir",
        &repo_arg,
        "--format",
        "json",
    ]);
    assert_eq!(clean.status.code(), Some(0), "{}", stderr(&clean));
    let clean_json: serde_json::Value = serde_json::from_str(&stdout(&clean)).expect("json");
    assert_eq!(clean_json["base_version"], "0.4.2");
    assert_eq!(clean_json["distance"], 1);
    assert_eq!(clean_json["dirty"], false);
    assert_eq!(clean_json["deploy_dir_checked"], true);
    assert!(
        clean_json["version"]
            .as_str()
            .unwrap()
            .starts_with("0.4.3-dev.1+g")
    );

    // Unrelated dirty file -> exit 3 with code dirty-tree, deploy_dir_dirty=false.
    fs::write(tmp.join("pkgs/other/note.txt"), "dirty\n").unwrap();
    let unrelated = fleet(&[
        "build",
        "--unit",
        "fleet",
        "--repo-dir",
        &repo_arg,
        "--format",
        "json",
    ]);
    assert_eq!(unrelated.status.code(), Some(3), "{}", stderr(&unrelated));
    let unrelated_json: serde_json::Value =
        serde_json::from_str(&stdout(&unrelated)).expect("json");
    assert_eq!(unrelated_json["codes"][0], "dirty-tree");
    assert_eq!(unrelated_json["tree_dirty"], true);
    assert_eq!(unrelated_json["deploy_dir_dirty"], false);

    // Dirty target unit deploy dir -> exit 3 with code dirty-deploy-dir.
    run_git(&["checkout", "--", "pkgs/other/note.txt"]);
    fs::write(tmp.join("pkgs/fleet/dirty.rs"), "// dirty\n").unwrap();
    let deploy_dirty = fleet(&[
        "build",
        "--unit",
        "fleet",
        "--repo-dir",
        &repo_arg,
        "--format",
        "json",
    ]);
    assert_eq!(
        deploy_dirty.status.code(),
        Some(3),
        "{}",
        stderr(&deploy_dirty)
    );
    let deploy_dirty_json: serde_json::Value =
        serde_json::from_str(&stdout(&deploy_dirty)).expect("json");
    assert_eq!(deploy_dirty_json["codes"][0], "dirty-deploy-dir");
    assert_eq!(deploy_dirty_json["deploy_dir_dirty"], true);

    // --dirty succeeds and stamps .dirty.
    let allow = fleet(&[
        "build",
        "--unit",
        "fleet",
        "--repo-dir",
        &repo_arg,
        "--dirty",
        "--format",
        "json",
    ]);
    assert_eq!(allow.status.code(), Some(0), "{}", stderr(&allow));
    let allow_json: serde_json::Value = serde_json::from_str(&stdout(&allow)).expect("json");
    assert_eq!(allow_json["dirty"], true);
    assert!(allow_json["version"].as_str().unwrap().ends_with(".dirty"));

    let _: PathBuf = tmp;
    let _ = fs::remove_dir_all(&tmp);
}
