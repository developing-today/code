//! Replay the GitHub objects leg (#18761) end to end against a synthetic
//! `gh`: dry run, plan, the sweep run, cursor commit, and a replay of the
//! same range. No network is used.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use atlas_core::sweep::{Measurements, RunRequest, RunStatus, run_once_with_landing};
use base64::Engine;
use serde_json::{Value, json};

/// Resolves the `atlas-github-objects` binary under test: a runtime `CARGO_BIN_EXE_atlas-github-objects`
/// (set when the test package has been relocated) wins over the
/// compile-time path Cargo baked in at build time.
fn atlas_github_objects_bin() -> PathBuf {
    std::env::var_os("CARGO_BIN_EXE_atlas-github-objects")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_atlas-github-objects")))
}

const FAKE_GH: &str = r#"#!/usr/bin/env python3
import json, os, re, sys
root = os.environ["FAKE_GH_ROOT"]
args = sys.argv[1:]
assert args[0] == "api", args
path = args[1]
paginate = "--jq" in args
base = path.split("?", 1)[0]
with open(os.path.join(root, "calls.log"), "a") as log:
    log.write(path + "\n")
if base.endswith("/commits"):
    page = re.search(r"[?&]page=(\d+)", path)
    if page and page.group(1) != "1":
        print("[]")
        sys.exit(0)
key = re.sub(r"[^A-Za-z0-9]", "_", base)
err = os.path.join(root, key + ".err")
if os.path.exists(err):
    sys.stderr.write(open(err).read())
    sys.exit(1)
data = json.load(open(os.path.join(root, key + ".json")))
if paginate:
    for row in data:
        print(json.dumps(row))
else:
    print(json.dumps(data))
"#;

fn fixture(root: &Path, api_path: &str, value: &Value) {
    let key: String = api_path
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    std::fs::write(root.join(format!("{key}.json")), value.to_string()).expect("fixture");
}

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

struct Env {
    dir: PathBuf,
    bin_dir: PathBuf,
}

impl Env {
    fn run(&self, args: &[&str]) -> Output {
        let path = format!(
            "{}:{}",
            self.bin_dir.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        Command::new(atlas_github_objects_bin())
            .args(args)
            .env("PATH", path)
            .env("FAKE_GH_ROOT", &self.dir)
            .output()
            .expect("run atlas-github-objects")
    }

    fn p(&self, name: &str) -> String {
        self.dir.join(name).display().to_string()
    }

    fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("calls.log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }
}

fn stdout(output: &Output) -> String {
    assert!(
        output.status.success(),
        "exit {}: {}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn setup() -> Env {
    let dir = std::env::temp_dir().join(format!("atlas-github-objects-cli-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let bin_dir = dir.join("bin");
    std::fs::create_dir_all(&bin_dir).expect("bin dir");
    let gh = bin_dir.join("gh");
    std::fs::write(&gh, FAKE_GH).expect("fake gh");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    }
    let repo = "developing-today/demo";
    fixture(
        &dir,
        "rate_limit",
        &json!({"resources": {"core": {"remaining": 4999, "reset": 0}}}),
    );
    fixture(
        &dir,
        &format!("repos/{repo}"),
        &json!({"full_name": repo, "default_branch": "main"}),
    );
    fixture(
        &dir,
        &format!("repos/{repo}/issues"),
        &json!([
            {"number": 1, "state": "closed", "title": "Fix it", "body": "Done.",
             "user": {"login": "someone"}, "updated_at": "2026-12-01T00:00:00Z"},
            {"number": 2, "state": "open", "title": "WIP", "body": "Not yet.",
             "user": {"login": "someone"}, "updated_at": "2026-12-02T00:00:00Z",
             "pull_request": {"url": "x"}},
        ]),
    );
    fixture(
        &dir,
        &format!("repos/{repo}/commits"),
        &json!([
            {"sha": "c2", "author": {"login": "AuthorTwo"}, "commit": {"message": "second", "author": {"name": "a", "date": "2026-12-02T00:00:00Z"}, "tree": {"sha": "t1"}}},
            {"sha": "c1", "commit": {"message": "first", "author": {"name": "a", "date": "2026-12-01T00:00:00Z"}, "tree": {"sha": "t0"}}},
        ]),
    );
    fixture(
        &dir,
        &format!("repos/{repo}/git/trees/t1"),
        &json!({"sha": "t1", "truncated": false, "tree": [
            {"path": "README.md", "type": "blob", "mode": "100644", "sha": "b1", "size": 6},
            {"path": "logo.bin", "type": "blob", "mode": "100644", "sha": "b2", "size": 2},
        ]}),
    );
    fixture(
        &dir,
        &format!("repos/{repo}/git/blobs/b1"),
        &json!({"encoding": "base64", "content": b64(b"hello\n")}),
    );
    fixture(
        &dir,
        &format!("repos/{repo}/git/blobs/b2"),
        &json!({"encoding": "base64", "content": b64(&[0xff, 0xfe])}),
    );
    std::fs::write(
        dir.join("repos_dezren39_blocked.err"),
        "gh: Repository access blocked (HTTP 451)",
    )
    .expect("blocked fixture");
    Env { dir, bin_dir }
}

#[test]
fn github_objects_leg_plans_commits_and_replays() {
    let env = setup();
    let common = |extra: &[&str]| -> Vec<String> {
        let mut args: Vec<String> = vec![
            "--cursors".into(),
            env.p("state/cursors.json"),
            "--sweep-state".into(),
            env.p("sweep"),
            "--plan".into(),
            env.p("plan.json"),
        ];
        args.extend(extra.iter().map(|s| s.to_string()));
        args
    };
    let repos = [
        "--repo",
        "developing-today/demo",
        "--repo",
        "dezren39/blocked",
    ];

    // External repositories are refused before anything is read.
    let refused = env.run(&[
        "plan",
        "--dry-run",
        "--repo",
        "rust-lang/rust",
        "--cursors",
        "c",
        "--sweep-state",
        "s",
        "--plan",
        "p",
    ]);
    assert_eq!(refused.status.code(), Some(2));
    assert!(env.calls().is_empty());

    // Dry run: prints what it would stage, writes nothing.
    let mut args = vec!["plan".to_string(), "--dry-run".to_string()];
    args.extend(common(&repos));
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = stdout(&env.run(&refs));
    for line in [
        "developing-today/demo: issues=1 pulls=1 commits=2 files=2 tree=complete",
        "would accept github:developing-today/demo/issues/1",
        "would hold github:developing-today/demo/pull/2",
        "would accept github:developing-today/demo/commit/c2",
        "would accept github:developing-today/demo/blob/t1/README.md",
        "would reject no-question github:developing-today/demo/blob/t1/logo.bin",
        "dezren39/blocked: skipped (access-blocked)",
        "would offer 6 candidates; nothing written",
    ] {
        assert!(out.contains(line), "missing {line:?} in\n{out}");
    }
    for name in ["state", "sweep", "plan.json", "request.json"] {
        assert!(!env.dir.join(name).exists(), "dry run wrote {name}");
    }

    // Plan for real: the request is the sweep's run-once input.
    let mut args = vec!["plan".to_string()];
    args.extend(common(&repos));
    args.extend([
        "--request".to_string(),
        env.p("request.json"),
        "--batch-id".into(),
        "b1".into(),
    ]);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = stdout(&env.run(&refs));
    assert!(
        out.contains("planned batch b1: 6 candidates in 1 repos, 1 skipped"),
        "{out}"
    );
    let mut request: RunRequest = serde_json::from_str(
        &std::fs::read_to_string(env.dir.join("request.json")).expect("request"),
    )
    .expect("parse request");
    assert_eq!(request.candidates.len(), 6);
    let saved = atlas_core::github_objects::LegPlan::load(&env.dir.join("plan.json"))
        .expect("resume the producer plan");
    assert_eq!(
        serde_json::to_value(saved.candidates().collect::<Vec<_>>()).expect("plan"),
        serde_json::to_value(&request.candidates).expect("request")
    );
    let held = request
        .candidates
        .iter()
        .find(|c| c.source_ref.ends_with("/pull/2"))
        .expect("PR");
    assert!(held.generic_labels.is_empty());

    // Before the sweep runs, nothing is durable: the cursor stays put.
    let mut args = vec!["commit".to_string()];
    args.extend(common(&[]));
    let commit: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = stdout(&env.run(&commit));
    assert!(out.contains("developing-today/demo: pending"), "{out}");
    let cursors: Value = serde_json::from_str(
        &std::fs::read_to_string(env.dir.join("state/cursors.json")).expect("cursors"),
    )
    .expect("parse cursors");
    assert!(cursors["repos"].as_object().expect("repos").is_empty());
    assert_eq!(cursors["skipped"]["dezren39/blocked"], "access-blocked");

    // The sweep run (healthy host measurements; the probe's are host-specific).
    request.measurements = Measurements {
        src_free_bytes: 500 << 30,
        src_volume_bytes: 1000 << 30,
        stg_free_bytes: 500 << 30,
        src_io_wait_pct: 0.0,
        ..request.measurements
    };
    // The publisher's trusted input is the actual accepted candidate.
    let mut landed = std::collections::BTreeMap::new();
    let outcome = run_once_with_landing(&env.dir.join("sweep"), &request, |facts| {
        landed.insert(facts.source_ref.clone(), facts.generic_labels.clone());
        Ok(())
    })
    .expect("run once");
    assert_eq!(landed.len(), 4);
    assert_eq!(
        landed["github:developing-today/demo/issues/1"]["owner"],
        ["someone"]
    );
    assert_eq!(
        landed["github:developing-today/demo/commit/c2"]["owner"],
        ["AuthorTwo"]
    );
    assert!(landed["github:developing-today/demo/commit/c1"].is_empty());
    assert!(landed["github:developing-today/demo/blob/t1/README.md"].is_empty());
    assert!(outcome.records.iter().all(|r| {
        serde_json::to_value(r)
            .expect("decision")
            .get("generic_labels")
            .is_none()
    }));
    assert_eq!(outcome.status, RunStatus::Completed);
    let decisions: Vec<(String, String, Option<String>)> = outcome
        .records
        .iter()
        .map(|r| {
            (
                r.source_ref.clone(),
                r.outcome.clone(),
                r.reason_code.clone(),
            )
        })
        .collect();
    assert!(decisions.contains(&(
        "github:developing-today/demo/pull/2".into(),
        "held".into(),
        None
    )));
    assert!(decisions.contains(&(
        "github:developing-today/demo/blob/t1/logo.bin".into(),
        "rejected".into(),
        Some("no-question".into())
    )));
    assert_eq!(
        outcome
            .records
            .iter()
            .filter(|r| r.outcome == "accepted")
            .count(),
        4
    );

    // Now durable: the cursor advances and the plan is retired.
    let out = stdout(&env.run(&commit));
    assert!(
        out.contains("developing-today/demo: cursor advanced"),
        "{out}"
    );
    assert!(out.contains("batch b1 committed"), "{out}");
    assert!(!env.dir.join("plan.json").exists());
    let cursors: Value = serde_json::from_str(
        &std::fs::read_to_string(env.dir.join("state/cursors.json")).expect("cursors"),
    )
    .expect("parse cursors");
    let demo = &cursors["repos"]["developing-today/demo"];
    assert_eq!(demo["issues_updated_at"], "2026-12-01T00:00:00Z");
    assert_eq!(demo["pulls_updated_at"], "2026-12-02T00:00:00Z");
    assert_eq!(demo["commit_head"], "c2");
    assert_eq!(demo["tree_id"], "t1");
    assert_eq!(demo["tree_complete"], true);

    // Replay of the same range: nothing new, and no tree or blob reads.
    let before = env.calls().len();
    let mut args = vec!["plan".to_string(), "--dry-run".to_string()];
    args.extend(common(&repos));
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = stdout(&env.run(&refs));
    assert!(
        out.contains("developing-today/demo: issues=0 pulls=0 commits=0 files=0 tree=unchanged"),
        "{out}"
    );
    assert!(out.contains("would offer 0 candidates"), "{out}");
    let replay = &env.calls()[before..];
    assert!(
        replay.iter().all(|c| !c.contains("/git/")),
        "replay read trees or blobs: {replay:?}"
    );
    let _ = std::fs::remove_dir_all(&env.dir);
}
