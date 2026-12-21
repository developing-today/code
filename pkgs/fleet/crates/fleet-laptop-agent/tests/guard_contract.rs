//! Contract tests for `fleet_laptop_agent::guard`.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use fleet_laptop_agent::guard::{PRIMARY_OK_ENV, check_job, is_primary_checkout};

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

fn git_commit_in(dir: &std::path::Path) -> Vec<String> {
    vec![
        "git".to_string(),
        "-C".to_string(),
        dir.to_string_lossy().into_owned(),
        "commit".to_string(),
    ]
}

#[test]
fn primary_checkout_detection_includes_subdirectories_and_stops_at_worktrees() {
    assert_eq!(PRIMARY_OK_ENV, "LAPTOP_AGENT_PRIMARY_OK");

    let primary = unique_temp_dir("primary");
    fs::create_dir(primary.join(".git")).expect("create primary .git dir");
    let primary_subdirectory = primary.join("pkgs/fleet");
    fs::create_dir_all(&primary_subdirectory).expect("create primary subdirectory");
    assert!(
        is_primary_checkout(&primary),
        "oracle: primary root has a .git directory"
    );
    assert!(
        is_primary_checkout(&primary_subdirectory),
        "oracle: subdirectory resolves to its nearest primary .git directory"
    );

    let worktree = primary.join("linked-worktree");
    let worktree_subdirectory = worktree.join("pkgs/fleet");
    fs::create_dir_all(&worktree_subdirectory).expect("create worktree subdirectory");
    fs::write(worktree.join(".git"), "gitdir: /tmp/fake-git-dir\n").expect("write .git file");
    assert!(
        !is_primary_checkout(&worktree),
        "oracle: linked worktree has a .git file"
    );
    assert!(
        !is_primary_checkout(&worktree_subdirectory),
        "oracle: nearest linked-worktree marker keeps its subdirectory eligible"
    );

    let plain = unique_temp_dir("plain");
    assert!(
        !is_primary_checkout(&plain),
        "oracle: plain directory has no git marker"
    );

    let _ = fs::remove_dir_all(&primary);
    let _ = fs::remove_dir_all(&plain);
}

#[test]
fn check_job_rejects_primary_root_and_subdirectory_mutations() {
    let primary = unique_temp_dir("job-primary");
    fs::create_dir(primary.join(".git")).expect("create primary .git dir");
    let subdirectory = primary.join("pkgs/fleet");
    fs::create_dir_all(&subdirectory).expect("create primary subdirectory");
    let root = primary.to_string_lossy().to_string();
    let subdirectory_path = subdirectory.to_string_lossy().to_string();

    assert!(
        check_job(Some(&root), &[]).is_err(),
        "oracle: cwd at the primary root is rejected"
    );
    assert!(
        check_job(Some(&subdirectory_path), &[]).is_err(),
        "oracle: cwd in a primary subdirectory is rejected"
    );
    assert!(
        check_job(None, &git_commit_in(&subdirectory)).is_err(),
        "oracle: git -C mutation targeting a primary subdirectory is rejected"
    );
    assert!(
        check_job(Some(&subdirectory_path), &["git".into(), "commit".into()]).is_err(),
        "oracle: git mutation uses a primary subdirectory cwd when -C is absent"
    );

    let _ = fs::remove_dir_all(&primary);
}

#[test]
fn check_job_allows_linked_worktree_root_and_subdirectories() {
    let primary = unique_temp_dir("job-worktree-parent");
    fs::create_dir(primary.join(".git")).expect("create enclosing primary .git dir");
    let worktree = primary.join("worktree");
    let subdirectory = worktree.join("pkgs/fleet");
    fs::create_dir_all(&subdirectory).expect("create linked-worktree subdirectory");
    fs::write(worktree.join(".git"), "gitdir: /tmp/fake\n").expect("write .git file");
    let worktree_path = worktree.to_string_lossy().to_string();
    let subdirectory_path = subdirectory.to_string_lossy().to_string();

    assert!(
        check_job(Some(&worktree_path), &["cargo".into(), "check".into()]).is_ok(),
        "oracle: linked-worktree root cwd is allowed"
    );
    assert!(
        check_job(Some(&subdirectory_path), &["cargo".into(), "check".into()]).is_ok(),
        "oracle: linked-worktree subdirectory cwd is allowed"
    );
    assert!(
        check_job(None, &git_commit_in(&subdirectory)).is_ok(),
        "oracle: git -C mutation targeting linked-worktree subdirectory is allowed"
    );

    let _ = fs::remove_dir_all(&primary);
}
