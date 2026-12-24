//! Synthetic `git init` tests for the immutable snapshot adapter.
//!
//! Skips loudly if `git` is unavailable (e.g. minimal Nix check sandbox).

use fleet_units::git::{load_snapshot, read_blob_from_snapshot, resolve_head_sha, verify_commit};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn git_available() -> bool {
    Command::new("git")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("fleet-units-git-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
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

#[test]
fn loads_immutable_snapshot_and_ignores_dirty_worktree() {
    if !git_available() {
        eprintln!("SKIPPED: git not found in environment");
        return;
    }
    let dir = scratch("immutable");
    run_git(&dir, &["init"]);
    fs::create_dir_all(dir.join("p/u0")).unwrap();
    fs::write(dir.join("p/u0/hello.txt"), "committed").unwrap();
    run_git(&dir, &["add", "p/u0/hello.txt"]);
    run_git(&dir, &["commit", "-m", "initial"]);

    let sha = resolve_head_sha(&dir).unwrap();
    assert_eq!(sha.len(), 40);

    // Dirty the working tree and add an untracked file.
    fs::write(dir.join("p/u0/hello.txt"), "dirty").unwrap();
    fs::write(dir.join("untracked.txt"), "noise").unwrap();

    // Immutable ref validation rejects HEAD, branch, short SHA.
    assert!(verify_commit(&dir, "HEAD").is_err());
    assert!(verify_commit(&dir, &sha[..12]).is_err());

    let snap = load_snapshot(&dir, &sha).unwrap();
    assert_eq!(snap.entries.len(), 1);
    assert!(snap.entries.contains_key("p/u0/hello.txt"));
    let body = read_blob_from_snapshot(&dir, &snap, "p/u0/hello.txt").unwrap();
    assert_eq!(body, b"committed");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn reads_symlink_targets_in_batch() {
    if !git_available() {
        eprintln!("SKIPPED: git not found in environment");
        return;
    }
    #[cfg(unix)]
    {
        let dir = scratch("symlink");
        run_git(&dir, &["init"]);
        fs::create_dir_all(dir.join("lib")).unwrap();
        fs::create_dir_all(dir.join("app")).unwrap();
        fs::write(dir.join("lib/util.sh"), "echo ok\n").unwrap();
        std::os::unix::fs::symlink("../lib/util.sh", dir.join("app/util.sh")).unwrap();
        run_git(&dir, &["add", "-A"]);
        run_git(&dir, &["commit", "-m", "with symlink"]);

        let sha = resolve_head_sha(&dir).unwrap();
        let snap = load_snapshot(&dir, &sha).unwrap();
        let entry = snap.entries.get("app/util.sh").unwrap();
        assert!(entry.is_symlink());
        assert_eq!(entry.symlink_target.as_deref(), Some("../lib/util.sh"));
        let _ = fs::remove_dir_all(&dir);
    }
}
