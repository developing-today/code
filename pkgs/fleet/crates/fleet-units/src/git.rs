//! Git snapshot adapter reading strictly from immutable commits via
//! `git ls-tree -r -z <sha>`. Never reads the dirty working tree.
//!
//! Hygiene: clears `GIT_*` environment variables, runs with `git -C <repo>`,
//! `GIT_OPTIONAL_LOCKS=0`, `LC_ALL=C`, `--no-pager`, and validates every commit
//! SHA against `git rev-parse --verify --end-of-options <sha>^{commit}` requiring
//! exact equality with the lowercase 40/64-hex input.

use crate::planner::AncestryState;
use crate::snapshot::{MODE_SYMLINK, ObjectFormat, Snapshot, TreeEntry, validate_immutable_sha};
use std::collections::BTreeMap;
use std::fmt;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

const MAX_LS_TREE_BYTES: usize = 256 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitError {
    ShaInvalid(String),
    CommandFailed { args: String, stderr: String },
    MalformedOutput(String),
    NonUtf8Path { hex: String },
    OutputTooLarge(usize),
    BlobNotFound(String),
}

impl fmt::Display for GitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GitError::ShaInvalid(s) => write!(f, "{s}"),
            GitError::CommandFailed { args, stderr } => {
                write!(f, "git {args} failed: {stderr}")
            }
            GitError::MalformedOutput(s) => write!(f, "malformed git output: {s}"),
            GitError::NonUtf8Path { hex } => write!(f, "non-utf8-path:{hex}"),
            GitError::OutputTooLarge(n) => write!(f, "git output exceeded cap ({n} bytes)"),
            GitError::BlobNotFound(p) => write!(f, "path {p:?} not found in commit snapshot"),
        }
    }
}

impl std::error::Error for GitError {}

fn git_cmd(repo: &Path) -> Command {
    let mut cmd = Command::new("git");
    for var in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_COMMON_DIR",
    ] {
        cmd.env_remove(var);
    }
    cmd.env("GIT_OPTIONAL_LOCKS", "0")
        .env("LC_ALL", "C")
        .arg("-C")
        .arg(repo)
        .arg("--no-pager")
        .arg("-c")
        .arg("core.quotepath=false");
    cmd
}

/// Resolve `HEAD` to its immutable lowercase commit SHA.
pub fn resolve_head_sha(repo: &Path) -> Result<String, GitError> {
    let out = git_cmd(repo)
        .args(["rev-parse", "--verify", "HEAD^{commit}"])
        .output()
        .map_err(|e| GitError::CommandFailed {
            args: "rev-parse HEAD^{commit}".to_string(),
            stderr: e.to_string(),
        })?;
    if !out.status.success() {
        return Err(GitError::CommandFailed {
            args: "rev-parse HEAD^{commit}".to_string(),
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        });
    }
    let sha = String::from_utf8_lossy(&out.stdout).trim().to_string();
    validate_immutable_sha(&sha).map_err(|e| GitError::ShaInvalid(e.to_string()))?;
    Ok(sha)
}

/// Verify `sha` is an immutable 40/64-hex commit SHA existing in `repo`,
/// returning `(object_format, tree_sha)`.
pub fn verify_commit(repo: &Path, sha: &str) -> Result<(ObjectFormat, String), GitError> {
    let fmt = validate_immutable_sha(sha).map_err(|e| GitError::ShaInvalid(e.to_string()))?;
    let spec = format!("{sha}^{{commit}}");
    let out = git_cmd(repo)
        .args(["rev-parse", "--verify", "--end-of-options", &spec])
        .output()
        .map_err(|e| GitError::CommandFailed {
            args: format!("rev-parse {spec}"),
            stderr: e.to_string(),
        })?;
    if !out.status.success() {
        return Err(GitError::CommandFailed {
            args: format!("rev-parse {spec}"),
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        });
    }
    let resolved = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if resolved != sha {
        return Err(GitError::ShaInvalid(format!(
            "commit {sha:?} resolved to {resolved:?}; immutable exact SHA required"
        )));
    }
    let tree_spec = format!("{sha}^{{tree}}");
    let tout = git_cmd(repo)
        .args(["rev-parse", "--verify", "--end-of-options", &tree_spec])
        .output()
        .map_err(|e| GitError::CommandFailed {
            args: format!("rev-parse {tree_spec}"),
            stderr: e.to_string(),
        })?;
    if !tout.status.success() {
        return Err(GitError::CommandFailed {
            args: format!("rev-parse {tree_spec}"),
            stderr: String::from_utf8_lossy(&tout.stderr).trim().to_string(),
        });
    }
    let tree_sha = String::from_utf8_lossy(&tout.stdout).trim().to_string();
    Ok((fmt, tree_sha))
}

/// Load an immutable commit snapshot via `git ls-tree -r -z <sha>`.
/// Also resolves raw link text for `120000` symlink entries in a single
/// `git cat-file --batch` pass when symlinks exist.
pub fn load_snapshot(repo: &Path, sha: &str) -> Result<Snapshot, GitError> {
    let (format, tree_sha) = verify_commit(repo, sha)?;
    let out = git_cmd(repo)
        .args(["ls-tree", "-r", "-z", sha])
        .output()
        .map_err(|e| GitError::CommandFailed {
            args: format!("ls-tree -r -z {sha}"),
            stderr: e.to_string(),
        })?;
    if !out.status.success() {
        return Err(GitError::CommandFailed {
            args: format!("ls-tree -r -z {sha}"),
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        });
    }
    if out.stdout.len() > MAX_LS_TREE_BYTES {
        return Err(GitError::OutputTooLarge(out.stdout.len()));
    }
    let mut entries = parse_ls_tree_z(&out.stdout)?;
    populate_symlink_targets(repo, &mut entries)?;
    Ok(Snapshot::new(sha.to_string(), tree_sha, format, entries))
}

/// Parse raw `git ls-tree -r -z` output strictly (fails on truncation or non-UTF-8).
pub fn parse_ls_tree_z(raw: &[u8]) -> Result<BTreeMap<String, TreeEntry>, GitError> {
    let mut entries = BTreeMap::new();
    if raw.is_empty() {
        return Ok(entries);
    }
    if *raw.last().unwrap() != 0 {
        return Err(GitError::MalformedOutput(
            "ls-tree -z output did not end with NUL (possible truncation)".to_string(),
        ));
    }
    for rec in raw.split(|&b| b == 0) {
        if rec.is_empty() {
            continue;
        }
        let Some(tab_pos) = rec.iter().position(|&b| b == b'\t') else {
            return Err(GitError::MalformedOutput(
                "missing tab delimiter in ls-tree record".to_string(),
            ));
        };
        let meta = std::str::from_utf8(&rec[..tab_pos]).map_err(|_| {
            GitError::MalformedOutput("non-UTF-8 metadata in ls-tree record".to_string())
        })?;
        let mut parts = meta.split(' ');
        let mode_str = parts
            .next()
            .ok_or_else(|| GitError::MalformedOutput("missing mode".to_string()))?;
        let _obj_type = parts
            .next()
            .ok_or_else(|| GitError::MalformedOutput("missing object type".to_string()))?;
        let oid = parts
            .next()
            .ok_or_else(|| GitError::MalformedOutput("missing object id".to_string()))?;
        if parts.next().is_some() {
            return Err(GitError::MalformedOutput(
                "unexpected extra metadata field".to_string(),
            ));
        }
        let mode = u32::from_str_radix(mode_str, 8)
            .map_err(|_| GitError::MalformedOutput(format!("invalid octal mode {mode_str:?}")))?;
        let path_bytes = &rec[tab_pos + 1..];
        let path = std::str::from_utf8(path_bytes)
            .map_err(|_| GitError::NonUtf8Path {
                hex: crate::hash::hex_encode(path_bytes),
            })?
            .to_string();
        entries.insert(
            path,
            TreeEntry {
                mode,
                oid: oid.to_string(),
                symlink_target: None,
            },
        );
    }
    Ok(entries)
}

/// Read raw bytes of a blob inside `snapshot` by repo-root-relative path.
pub fn read_blob_from_snapshot(
    repo: &Path,
    snapshot: &Snapshot,
    path: &str,
) -> Result<Vec<u8>, GitError> {
    let entry = snapshot
        .entries
        .get(path)
        .ok_or_else(|| GitError::BlobNotFound(path.to_string()))?;
    read_blob_oid(repo, &entry.oid)
}

/// Read raw bytes of a single git blob OID.
pub fn read_blob_oid(repo: &Path, oid: &str) -> Result<Vec<u8>, GitError> {
    let out = git_cmd(repo)
        .args(["cat-file", "blob", oid])
        .output()
        .map_err(|e| GitError::CommandFailed {
            args: format!("cat-file blob {oid}"),
            stderr: e.to_string(),
        })?;
    if !out.status.success() {
        return Err(GitError::CommandFailed {
            args: format!("cat-file blob {oid}"),
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        });
    }
    Ok(out.stdout)
}

fn populate_symlink_targets(
    repo: &Path,
    entries: &mut BTreeMap<String, TreeEntry>,
) -> Result<(), GitError> {
    let mut oids: Vec<String> = entries
        .values()
        .filter(|e| e.mode == MODE_SYMLINK)
        .map(|e| e.oid.clone())
        .collect();
    if oids.is_empty() {
        return Ok(());
    }
    oids.sort();
    oids.dedup();

    let mut child = git_cmd(repo)
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| GitError::CommandFailed {
            args: "cat-file --batch".to_string(),
            stderr: e.to_string(),
        })?;

    if let Some(mut stdin) = child.stdin.take() {
        for oid in &oids {
            let _ = writeln!(stdin, "{oid}");
        }
    }
    let out = child
        .wait_with_output()
        .map_err(|e| GitError::CommandFailed {
            args: "cat-file --batch".to_string(),
            stderr: e.to_string(),
        })?;
    if !out.status.success() {
        return Err(GitError::CommandFailed {
            args: "cat-file --batch".to_string(),
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        });
    }

    let mut targets: BTreeMap<String, String> = BTreeMap::new();
    let buf = &out.stdout;
    let mut pos = 0;
    while pos < buf.len() {
        let Some(nl) = buf[pos..].iter().position(|&b| b == b'\n') else {
            break;
        };
        let header = String::from_utf8_lossy(&buf[pos..pos + nl]).to_string();
        pos += nl + 1;
        let parts: Vec<&str> = header.split(' ').collect();
        if parts.len() == 3 && parts[1] == "blob" {
            let size: usize = parts[2]
                .parse()
                .map_err(|_| GitError::MalformedOutput(format!("bad blob size in {header:?}")))?;
            if pos + size > buf.len() {
                return Err(GitError::MalformedOutput(
                    "truncated cat-file --batch body".to_string(),
                ));
            }
            if let Ok(target) = std::str::from_utf8(&buf[pos..pos + size]) {
                targets.insert(parts[0].to_string(), target.to_string());
            }
            pos += size;
            if pos < buf.len() && buf[pos] == b'\n' {
                pos += 1;
            }
        }
    }

    for entry in entries.values_mut() {
        if entry.mode == MODE_SYMLINK {
            if let Some(t) = targets.get(&entry.oid) {
                entry.symlink_target = Some(t.clone());
            }
        }
    }
    Ok(())
}

/// Best-effort ancestry comparison between `released_sha` and `batch_sha`.
/// Returns `Unknown` on shallow clones or unreachable commits.
pub fn check_ancestry(repo: &Path, released_sha: &str, batch_sha: &str) -> AncestryState {
    if released_sha == batch_sha {
        return AncestryState::Ahead;
    }
    let rel_is_anc = git_cmd(repo)
        .args(["merge-base", "--is-ancestor", released_sha, batch_sha])
        .status();
    let Ok(st1) = rel_is_anc else {
        return AncestryState::Unknown;
    };
    if st1.success() {
        return AncestryState::Ahead;
    }
    if st1.code() != Some(1) {
        return AncestryState::Unknown;
    }
    let batch_is_anc = git_cmd(repo)
        .args(["merge-base", "--is-ancestor", batch_sha, released_sha])
        .status();
    match batch_is_anc {
        Ok(st2) if st2.success() => AncestryState::Behind,
        Ok(st2) if st2.code() == Some(1) => AncestryState::Diverged,
        _ => AncestryState::Unknown,
    }
}
