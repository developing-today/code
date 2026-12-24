//! Integration tests for `fleet release`, `fleet pre-release`, `fleet version`
//! (v2 + legacy no-arg compat), and `fleet build` through the real binary.
#![cfg(feature = "release")]

use std::process::{Command, Output};

/// Resolves the `fleet` binary under test (#24851): a runtime
/// `CARGO_BIN_EXE_fleet` (set when the test package has been
/// relocated) wins over the compile-time path Cargo baked in.
fn fleet_bin() -> std::path::PathBuf {
    std::env::var_os("CARGO_BIN_EXE_fleet")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_BIN_EXE_fleet")))
}

fn fleet(args: &[&str]) -> Output {
    Command::new(fleet_bin())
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

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "fleet-build-int-{label}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run_git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("spawn git");
    assert!(out.status.success(), "git {args:?}: {}", stderr(&out));
}

fn init_repo(dir: &Path) {
    run_git(dir, &["init", "-b", "main"]);
    run_git(dir, &["config", "user.email", "test@example.com"]);
    run_git(dir, &["config", "user.name", "Fleet Test"]);
}

#[test]
fn fleet_build_derives_tag_and_enforces_dirty_deploy_dir_contract() {
    // Oracle: #25901 & R-PRE-5 — real `fleet build` binary derives scoped unit version
    // from git tags/distance and distinguishes dirty-deploy-dir vs dirty-tree (exit 3).
    let tmp = TempDir::new("contract");
    fs::create_dir_all(tmp.path().join("pkgs/fleet")).expect("mkdir fleet");
    fs::create_dir_all(tmp.path().join("pkgs/other")).expect("mkdir other");
    fs::create_dir_all(tmp.path().join("deploy")).expect("mkdir deploy");

    init_repo(tmp.path());
    fs::write(tmp.path().join("pkgs/fleet/main.rs"), "fn main() {}\n").unwrap();
    fs::write(tmp.path().join("pkgs/other/note.txt"), "ok\n").unwrap();
    fs::write(
        tmp.path().join("deploy/units.json"),
        r#"{"schema":"deploy-units/v1","units":[{"id":"fleet","paths":["pkgs/fleet/**"],"excludes":[]}]}"#,
    )
    .unwrap();
    run_git(tmp.path(), &["add", "."]);
    run_git(tmp.path(), &["commit", "-m", "init"]);
    run_git(tmp.path(), &["tag", "fleet/v0.4.2"]);
    fs::write(
        tmp.path().join("pkgs/fleet/main.rs"),
        "fn main() { /* v2 */ }\n",
    )
    .unwrap();
    run_git(tmp.path(), &["add", "pkgs/fleet/main.rs"]);
    run_git(tmp.path(), &["commit", "-m", "bump"]);

    let repo_arg = tmp.path().to_string_lossy().into_owned();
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
    assert_eq!(clean_json["shallow"], false);
    assert_eq!(clean_json["deploy_dir_checked"], true);
    assert!(
        clean_json["version"]
            .as_str()
            .unwrap()
            .starts_with("0.4.3-dev.1+g")
    );

    // Unrelated dirty file -> exit 3 with code dirty-tree, deploy_dir_dirty=false.
    fs::write(tmp.path().join("pkgs/other/note.txt"), "dirty\n").unwrap();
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
    run_git(tmp.path(), &["checkout", "--", "pkgs/other/note.txt"]);
    fs::write(tmp.path().join("pkgs/fleet/dirty.rs"), "// dirty\n").unwrap();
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
}

#[test]
fn fleet_build_missing_git_fails_closed_exit_3() {
    // Oracle: challenger repro 8 — dirty git repo with empty PATH must fail closed
    // with exit 3 and code git-error instead of exiting 0 with dirty=false.
    let tmp = TempDir::new("missing-git");
    init_repo(tmp.path());
    fs::write(tmp.path().join("a.txt"), "1\n").unwrap();
    run_git(tmp.path(), &["add", "a.txt"]);
    run_git(tmp.path(), &["commit", "-m", "init"]);
    fs::write(tmp.path().join("a.txt"), "dirty\n").unwrap();

    let repo_arg = tmp.path().to_string_lossy().into_owned();
    let out = Command::new(fleet_bin())
        .env("PATH", "")
        .args([
            "build",
            "--unit",
            "fleet",
            "--repo-dir",
            &repo_arg,
            "--format",
            "json",
        ])
        .output()
        .expect("spawn fleet binary");
    assert_eq!(
        out.status.code(),
        Some(3),
        "stdout={} stderr={}",
        stdout(&out),
        stderr(&out)
    );
    let body: serde_json::Value = serde_json::from_str(&stdout(&out)).expect("json");
    assert_eq!(body["codes"][0], "git-error");
}

#[test]
fn fleet_build_relative_deploy_dir_never_falls_back_to_cwd() {
    // Oracle: challenger repro 6 — when `<repo_dir>/typo` does not exist, a dirty
    // `<CWD>/typo` must NEVER be inspected; exit 2 with deploy-dir-not-found.
    let repo = TempDir::new("no-cwd-repo");
    init_repo(repo.path());
    fs::write(repo.path().join("README.md"), "ok\n").unwrap();
    run_git(repo.path(), &["add", "."]);
    run_git(repo.path(), &["commit", "-m", "init"]);
    run_git(repo.path(), &["tag", "fleet/v0.1.0"]);

    let cwd_dir = TempDir::new("no-cwd-holder");
    let cwd_typo = cwd_dir.path().join("typo");
    fs::create_dir_all(&cwd_typo).unwrap();
    init_repo(&cwd_typo);
    fs::write(cwd_typo.join("x.txt"), "1\n").unwrap();
    run_git(&cwd_typo, &["add", "."]);
    run_git(&cwd_typo, &["commit", "-m", "init"]);
    fs::write(cwd_typo.join("x.txt"), "dirty\n").unwrap();

    let repo_arg = repo.path().to_string_lossy().into_owned();
    let out = Command::new(fleet_bin())
        .current_dir(cwd_dir.path())
        .args([
            "build",
            "--unit",
            "fleet",
            "--repo-dir",
            &repo_arg,
            "--deploy-dir",
            "typo",
            "--format",
            "json",
        ])
        .output()
        .expect("spawn fleet binary");
    assert_eq!(
        out.status.code(),
        Some(2),
        "stdout={} stderr={}",
        stdout(&out),
        stderr(&out)
    );
    let body: serde_json::Value = serde_json::from_str(&stdout(&out)).expect("json");
    assert_eq!(body["codes"][0], "deploy-dir-not-found");
}

#[test]
fn fleet_build_challenger_w2_2_cli_regressions() {
    // Oracle: challenger repros 1, 2, 3, 9 — verify through the real `fleet build` binary:
    // multi-tag semver tie-break, external subdir scoping, monorepo-subdir toplevel match,
    // and shallow clone warning.
    let tmp = TempDir::new("multi-tag");
    init_repo(tmp.path());
    fs::write(tmp.path().join("a.txt"), "1\n").unwrap();
    run_git(tmp.path(), &["add", "."]);
    run_git(tmp.path(), &["commit", "-m", "init"]);
    run_git(tmp.path(), &["tag", "fleet/v0.10.0"]);
    run_git(tmp.path(), &["tag", "-a", "fleet/v0.2.0", "-m", "ann"]);

    let repo_arg = tmp.path().to_string_lossy().into_owned();
    let out = fleet(&[
        "build",
        "--unit",
        "fleet",
        "--repo-dir",
        &repo_arg,
        "--format",
        "json",
    ]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let body: serde_json::Value = serde_json::from_str(&stdout(&out)).expect("json");
    assert_eq!(body["version"], "0.10.0");

    // External clean subdir with dirty sibling.
    let ext = TempDir::new("ext-sub");
    init_repo(ext.path());
    fs::create_dir_all(ext.path().join("sub")).unwrap();
    fs::create_dir_all(ext.path().join("other")).unwrap();
    fs::write(ext.path().join("sub/ok.txt"), "ok\n").unwrap();
    fs::write(ext.path().join("other/dirty.txt"), "clean\n").unwrap();
    run_git(ext.path(), &["add", "."]);
    run_git(ext.path(), &["commit", "-m", "init"]);
    fs::write(ext.path().join("other/dirty.txt"), "dirty\n").unwrap();

    let ext_sub = ext.path().join("sub").to_string_lossy().into_owned();
    let out_ext = fleet(&[
        "build",
        "--unit",
        "fleet",
        "--repo-dir",
        &repo_arg,
        "--deploy-dir",
        &ext_sub,
        "--format",
        "json",
    ]);
    assert_eq!(
        out_ext.status.code(),
        Some(0),
        "stdout={} stderr={}",
        stdout(&out_ext),
        stderr(&out_ext)
    );
    let ext_body: serde_json::Value = serde_json::from_str(&stdout(&out_ext)).expect("json");
    assert_eq!(ext_body["deploy_dir_checked"], true);
    assert_eq!(ext_body["deploy_dir_dirty"], false);

    // Monorepo subdir --repo-dir.
    let mono = TempDir::new("mono");
    init_repo(mono.path());
    fs::create_dir_all(mono.path().join("sub/pkgs/fleet")).unwrap();
    fs::write(mono.path().join("sub/pkgs/fleet/a.rs"), "1\n").unwrap();
    run_git(mono.path(), &["add", "."]);
    run_git(mono.path(), &["commit", "-m", "init"]);
    run_git(mono.path(), &["tag", "fleet/v0.1.0"]);
    fs::write(mono.path().join("sub/pkgs/fleet/a.rs"), "dirty\n").unwrap();

    let sub_arg = mono.path().join("sub").to_string_lossy().into_owned();
    let sub_deploy = mono
        .path()
        .join("sub/pkgs/fleet")
        .to_string_lossy()
        .into_owned();
    let out_mono = fleet(&[
        "build",
        "--unit",
        "fleet",
        "--repo-dir",
        &sub_arg,
        "--deploy-dir",
        &sub_deploy,
        "--format",
        "json",
    ]);
    assert_eq!(out_mono.status.code(), Some(3), "{}", stderr(&out_mono));
    let mono_body: serde_json::Value = serde_json::from_str(&stdout(&out_mono)).expect("json");
    assert_eq!(mono_body["codes"][0], "dirty-deploy-dir");
    assert_eq!(mono_body["dirty_deploy_paths"][0], "sub/pkgs/fleet/a.rs");

    // Shallow clone (--depth=1) warns explicitly.
    let origin = TempDir::new("shallow-src");
    init_repo(origin.path());
    fs::write(origin.path().join("a.txt"), "1\n").unwrap();
    run_git(origin.path(), &["add", "."]);
    run_git(origin.path(), &["commit", "-m", "c1"]);
    run_git(origin.path(), &["tag", "fleet/v0.4.2"]);
    fs::write(origin.path().join("a.txt"), "2\n").unwrap();
    run_git(origin.path(), &["add", "."]);
    run_git(origin.path(), &["commit", "-m", "c2"]);

    let shallow_parent = TempDir::new("shallow-dst");
    let clone_path = shallow_parent.path().join("repo");
    let origin_url = format!("file://{}", origin.path().display());
    let clone_out = Command::new("git")
        .args([
            "clone",
            "--depth=1",
            &origin_url,
            clone_path.to_str().unwrap(),
        ])
        .output()
        .expect("git clone");
    assert!(clone_out.status.success(), "{}", stderr(&clone_out));

    let clone_arg = clone_path.to_string_lossy().into_owned();
    let out_shallow = fleet(&[
        "build",
        "--unit",
        "fleet",
        "--repo-dir",
        &clone_arg,
        "--format",
        "json",
    ]);
    assert_eq!(
        out_shallow.status.code(),
        Some(0),
        "{}",
        stderr(&out_shallow)
    );
    let shallow_body: serde_json::Value =
        serde_json::from_str(&stdout(&out_shallow)).expect("json");
    assert_eq!(shallow_body["shallow"], true);
    assert!(
        shallow_body["warnings"]
            .as_array()
            .is_some_and(|w| !w.is_empty()),
        "expected non-empty warnings: {shallow_body}"
    );
}
