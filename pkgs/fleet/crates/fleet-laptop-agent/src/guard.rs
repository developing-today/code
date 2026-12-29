//! Primary-checkout guards (code#10095). A primary checkout has a
//! `.git` directory at its repository root; a linked worktree's `.git` is
//! a file. Paths inside a primary checkout resolve to that root. Two refusals,
//! both overridable with `LAPTOP_AGENT_PRIMARY_OK=1`:
//!
//! * a job whose working directory is a primary checkout;
//! * a git mutation (commit, push, reset, ...) whose target is one.
//!
//! The checks run on the path as this client sees it. The daemon's
//! working directory is not visible here, so a job with no `--cwd` is
//! not checked.

use std::path::{Path, PathBuf};

pub const PRIMARY_OK_ENV: &str = "LAPTOP_AGENT_PRIMARY_OK";

/// Git subcommands that change a repository.
const MUTATING: &[&str] = &[
    "add",
    "am",
    "apply",
    "branch",
    "checkout",
    "cherry-pick",
    "clean",
    "commit",
    "gc",
    "merge",
    "mv",
    "pull",
    "push",
    "rebase",
    "reset",
    "restore",
    "revert",
    "rm",
    "stash",
    "switch",
    "tag",
    "update-ref",
    "worktree",
];

fn canonicalize_existing_ancestor(dir: &Path) -> Option<PathBuf> {
    if let Ok(canon) = dir.canonicalize() {
        return Some(canon);
    }
    for ancestor in dir.ancestors().skip(1) {
        if let Ok(canon) = ancestor.canonicalize() {
            return Some(canon);
        }
    }
    None
}

pub fn is_primary_checkout(dir: &Path) -> bool {
    let Some(dir) = canonicalize_existing_ancestor(dir) else {
        return false;
    };

    for ancestor in dir.ancestors() {
        let git_marker = ancestor.join(".git");
        if git_marker.is_dir() {
            return true;
        }
        // Stop at the nearest repository marker. A linked worktree's `.git`
        // file means its subdirectories must remain eligible.
        if std::fs::symlink_metadata(&git_marker).is_ok() {
            return false;
        }
    }
    false
}

/// Refuse a job that would run inside a primary checkout, or a git
/// mutation aimed at one. `words` is the argv, or the shell string split
/// on whitespace for `--shell`.
pub fn check_job(cwd: Option<&str>, words: &[String]) -> Result<(), String> {
    if std::env::var(PRIMARY_OK_ENV).as_deref() == Ok("1") {
        return Ok(());
    }
    if let Some(dir) = cwd
        && is_primary_checkout(Path::new(dir))
    {
        return Err(format!(
            "refusing to run a job in primary checkout {dir} (use a worktree, or {PRIMARY_OK_ENV}=1)"
        ));
    }
    if let Some((sub, targets)) = git_mutation_targets(words, cwd) {
        for dir in targets {
            if is_primary_checkout(&dir) {
                return Err(format!(
                    "refusing git {sub} against primary checkout {} (use a worktree, or {PRIMARY_OK_ENV}=1)",
                    dir.display()
                ));
            }
        }
    }
    Ok(())
}

fn is_git_binary(arg0: &str) -> bool {
    Path::new(arg0).file_name().and_then(|n| n.to_str()) == Some("git")
}

fn takes_separate_value(flag: &str) -> bool {
    matches!(
        flag,
        "-c" | "--config-env" | "--namespace" | "--super-prefix" | "--exec-path"
    )
}

/// The mutating subcommand and the last explicit target path, when `words` is
/// a git command that changes a repository.
fn git_mutation(words: &[String]) -> Option<(String, Option<&str>)> {
    let first = words.first().map(String::as_str)?;
    if !is_git_binary(first) {
        return None;
    }
    let mut target = None;
    let mut i = 1;
    while i < words.len() {
        let w = words[i].as_str();
        if w == "-C" || w == "--work-tree" || w == "--git-dir" {
            target = words.get(i + 1).map(String::as_str);
            i += 2;
        } else if let Some(rest) = w
            .strip_prefix("-C")
            .filter(|r| !r.is_empty())
            .or_else(|| w.strip_prefix("--work-tree="))
            .or_else(|| w.strip_prefix("--git-dir="))
        {
            target = Some(rest);
            i += 1;
        } else if takes_separate_value(w) {
            i += 2;
        } else if w == "--" {
            i += 1;
            break;
        } else if w.starts_with('-') {
            i += 1;
        } else {
            break;
        }
    }
    let sub = words.get(i)?;
    if MUTATING.contains(&sub.as_str()) {
        Some((sub.clone(), target))
    } else {
        None
    }
}

/// Resolve all target directories referenced by a mutating git invocation,
/// including chained `-C` flags, `--work-tree`, and `--git-dir` (plus its
/// parent directory when pointing at `<repo>/.git`).
fn git_mutation_targets(words: &[String], cwd: Option<&str>) -> Option<(String, Vec<PathBuf>)> {
    let first = words.first().map(String::as_str)?;
    if !is_git_binary(first) {
        return None;
    }
    let mut current_c: Option<PathBuf> = cwd.map(PathBuf::from);
    let mut targets: Vec<PathBuf> = Vec::new();
    let mut i = 1;
    while i < words.len() {
        let w = words[i].as_str();
        if w == "-C" {
            if let Some(arg) = words.get(i + 1) {
                let next = match &current_c {
                    Some(prev) => prev.join(arg),
                    None => PathBuf::from(arg),
                };
                targets.push(next.clone());
                current_c = Some(next);
            }
            i += 2;
        } else if let Some(arg) = w.strip_prefix("-C").filter(|r| !r.is_empty()) {
            let next = match &current_c {
                Some(prev) => prev.join(arg),
                None => PathBuf::from(arg),
            };
            targets.push(next.clone());
            current_c = Some(next);
            i += 1;
        } else if w == "--work-tree" {
            if let Some(arg) = words.get(i + 1) {
                targets.push(PathBuf::from(arg));
            }
            i += 2;
        } else if let Some(arg) = w.strip_prefix("--work-tree=") {
            targets.push(PathBuf::from(arg));
            i += 1;
        } else if w == "--git-dir" {
            if let Some(arg) = words.get(i + 1) {
                let p = PathBuf::from(arg);
                if let Some(parent) = p.parent()
                    && !parent.as_os_str().is_empty()
                {
                    targets.push(parent.to_path_buf());
                }
                targets.push(p);
            }
            i += 2;
        } else if let Some(arg) = w.strip_prefix("--git-dir=") {
            let p = PathBuf::from(arg);
            if let Some(parent) = p.parent()
                && !parent.as_os_str().is_empty()
            {
                targets.push(parent.to_path_buf());
            }
            targets.push(p);
            i += 1;
        } else if takes_separate_value(w) {
            i += 2;
        } else if w == "--" {
            i += 1;
            break;
        } else if w.starts_with('-') {
            i += 1;
        } else {
            break;
        }
    }
    let sub = words.get(i)?;
    if !MUTATING.contains(&sub.as_str()) {
        return None;
    }
    if targets.is_empty()
        && let Some(dir) = cwd
    {
        targets.push(PathBuf::from(dir));
    }
    Some((sub.clone(), targets))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_string).collect()
    }

    #[test]
    fn git_mutations_are_found_past_global_options() {
        assert_eq!(
            git_mutation(&words("git -C /x commit -m m")),
            Some(("commit".into(), Some("/x")))
        );
        assert_eq!(git_mutation(&words("git status")), None);
        assert_eq!(git_mutation(&words("ls -la")), None);
    }

    fn temp_tree(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("la-guard-{name}-{}", std::process::id()))
    }

    #[test]
    fn primary_checkout_root_and_subdirectory_jobs_are_refused() {
        let dir = temp_tree("primary-subdirectory");
        let primary = dir.join("primary");
        let subdirectory = primary.join("pkgs/fleet");
        std::fs::create_dir_all(primary.join(".git")).unwrap();
        std::fs::create_dir_all(&subdirectory).unwrap();

        assert!(
            is_primary_checkout(&primary),
            "oracle: primary root is refused"
        );
        assert!(
            is_primary_checkout(&subdirectory),
            "oracle: a path below the primary root resolves to that primary checkout"
        );
        assert!(
            check_job(Some(primary.to_str().unwrap()), &[]).is_err(),
            "oracle: cwd at the primary root is rejected"
        );
        assert!(
            check_job(Some(subdirectory.to_str().unwrap()), &[]).is_err(),
            "oracle: cwd in a primary subdirectory is rejected"
        );
        assert!(
            check_job(
                None,
                &[
                    "git".into(),
                    "-C".into(),
                    subdirectory.to_string_lossy().into_owned(),
                    "commit".into(),
                ],
            )
            .is_err(),
            "oracle: git -C mutation targeting a primary subdirectory is rejected"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn linked_worktree_root_and_subdirectories_remain_allowed() {
        let dir = temp_tree("linked-worktree-subdirectory");
        let primary = dir.join("primary");
        let worktree = primary.join("worktree");
        let subdirectory = worktree.join("pkgs/fleet");
        std::fs::create_dir_all(primary.join(".git")).unwrap();
        std::fs::create_dir_all(&subdirectory).unwrap();
        std::fs::write(worktree.join(".git"), "gitdir: /elsewhere").unwrap();

        assert!(
            is_primary_checkout(&primary),
            "oracle: enclosing primary checkout is detected"
        );
        assert!(
            !is_primary_checkout(&worktree),
            "oracle: linked worktree is allowed"
        );
        assert!(
            !is_primary_checkout(&subdirectory),
            "oracle: linked-worktree subdirectory remains allowed"
        );
        assert!(
            check_job(Some(subdirectory.to_str().unwrap()), &[]).is_ok(),
            "oracle: cwd in linked-worktree subdirectory is allowed"
        );
        assert!(
            check_job(
                None,
                &[
                    "git".into(),
                    "-C".into(),
                    subdirectory.to_string_lossy().into_owned(),
                    "commit".into(),
                ],
            )
            .is_ok(),
            "oracle: git -C mutation targeting a linked-worktree subdirectory is allowed"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn git_option_bypasses_and_nonexistent_subdirs_are_refused() {
        assert_eq!(
            git_mutation(&words("/usr/bin/git -c user.name=x -C/x commit -m m")),
            Some(("commit".into(), Some("/x")))
        );
        assert_eq!(
            git_mutation(&words("git --work-tree=/x reset --hard")),
            Some(("reset".into(), Some("/x")))
        );

        let dir = temp_tree("bypass-hardening");
        let primary = dir.join("primary");
        let missing_sub = primary.join("does-not-exist-yet/nested");
        std::fs::create_dir_all(primary.join(".git")).unwrap();

        assert!(is_primary_checkout(&missing_sub));
        assert!(
            check_job(
                None,
                &[
                    "/usr/bin/git".into(),
                    "-c".into(),
                    "user.name=test".into(),
                    format!("-C{}", primary.display()),
                    "commit".into(),
                ],
            )
            .is_err()
        );
        assert!(
            check_job(
                None,
                &[
                    "git".into(),
                    format!("--git-dir={}", primary.join(".git").display()),
                    "push".into(),
                ],
            )
            .is_err()
        );
        assert!(
            check_job(
                None,
                &[
                    "git".into(),
                    "-C".into(),
                    primary.to_string_lossy().into_owned(),
                    "-C".into(),
                    "does-not-exist-yet".into(),
                    "checkout".into(),
                ],
            )
            .is_err()
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
