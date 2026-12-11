//! Contract tests for `fleet_laptop_agent::guard`.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use fleet_laptop_agent::guard::{check_job, is_primary_checkout, PRIMARY_OK_ENV};

fn unique_temp_dir(tag: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "fleet-laptop-agent-guard-{tag}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn primary_checkout_distinguishes_git_dir_from_worktree_file() {
    assert_eq!(PRIMARY_OK_ENV, "LAPTOP_AGENT_PRIMARY_OK");

    let primary = unique_temp_dir("primary");
    fs::create_dir(primary.join(".git")).expect("create .git dir");
    assert!(is_primary_checkout(&primary));

    let worktree = unique_temp_dir("worktree");
    fs::write(worktree.join(".git"), "gitdir: /tmp/fake-git-dir\n").expect("write .git file");
    assert!(!is_primary_checkout(&worktree));

    let plain = unique_temp_dir("plain");
    assert!(!is_primary_checkout(&plain));

    let _ = fs::remove_dir_all(&primary);
    let _ = fs::remove_dir_all(&worktree);
    let _ = fs::remove_dir_all(&plain);
}

#[test]
fn check_job_allows_worktree_cwd() {
    let worktree = unique_temp_dir("job-wt");
    fs::write(worktree.join(".git"), "gitdir: /tmp/fake\n").expect("write .git file");
    let cwd = worktree.to_string_lossy().to_string();
    let res = check_job(Some(&cwd), &["cargo".to_string(), "check".to_string()]);
    assert!(res.is_ok());
    let _ = fs::remove_dir_all(&worktree);
}
