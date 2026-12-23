//! Immutable tree snapshot representation (`path -> (mode, oid)`) with
//! lexical in-snapshot symlink resolution.
//!
//! No filesystem or git IO lives here. The git adapter populates [`Snapshot`]
//! from `git ls-tree -r -z <commit-sha>`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

pub const MODE_FILE: u32 = 0o100644;
pub const MODE_EXEC: u32 = 0o100755;
pub const MODE_SYMLINK: u32 = 0o120000;
pub const MODE_GITLINK: u32 = 0o160000;

/// Maximum symlink indirection hops when resolving `120000` entries lexically.
pub const MAX_SYMLINK_HOPS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ObjectFormat {
    Sha1,
    Sha256,
}

impl ObjectFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            ObjectFormat::Sha1 => "sha1",
            ObjectFormat::Sha256 => "sha256",
        }
    }
}

/// One tree entry inside an immutable commit snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeEntry {
    pub mode: u32,
    pub oid: String,
    /// Optional raw link target text for `120000` symlinks (UTF-8).
    /// When present, [`Snapshot::resolve_symlink_targets`] follows it lexically
    /// inside the snapshot so changes to the symlink target reselect the owner.
    pub symlink_target: Option<String>,
}

impl TreeEntry {
    pub fn file(oid: impl Into<String>) -> Self {
        Self {
            mode: MODE_FILE,
            oid: oid.into(),
            symlink_target: None,
        }
    }

    pub fn mode_octal6(&self) -> String {
        format!("{:06o}", self.mode)
    }

    pub fn is_symlink(&self) -> bool {
        self.mode == MODE_SYMLINK
    }
}

/// Immutable commit snapshot sorted bytewise by repo-root-relative path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub commit_sha: String,
    pub tree_sha: String,
    pub object_format: ObjectFormat,
    pub entries: BTreeMap<String, TreeEntry>,
}

/// Outcome of lexical symlink resolution inside a snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SymlinkOutcome {
    /// Resolved to one or more concrete snapshot paths (file or directory contents).
    Resolved(Vec<String>),
    /// Escapes repo root, dangling, or exceeded hop/cycle limit.
    Dangling(String),
}

impl Snapshot {
    pub fn new(
        commit_sha: impl Into<String>,
        tree_sha: impl Into<String>,
        object_format: ObjectFormat,
        entries: BTreeMap<String, TreeEntry>,
    ) -> Self {
        Self {
            commit_sha: commit_sha.into(),
            tree_sha: tree_sha.into(),
            object_format,
            entries,
        }
    }

    pub fn sorted_paths(&self) -> Vec<&str> {
        self.entries.keys().map(String::as_str).collect()
    }

    /// Resolve a symlink entry lexically against this snapshot (no disk access).
    /// Handles relative `..`, directory symlinks (expands to every entry under
    /// that directory prefix), cycle detection, and hop caps.
    pub fn resolve_symlink_targets(&self, start_path: &str) -> SymlinkOutcome {
        let mut current = start_path.to_string();
        let mut seen = BTreeSet::new();
        seen.insert(current.clone());

        for _ in 0..MAX_SYMLINK_HOPS {
            let Some(entry) = self.entries.get(&current) else {
                return SymlinkOutcome::Dangling(format!("target missing: {current}"));
            };
            if !entry.is_symlink() {
                return SymlinkOutcome::Resolved(vec![current]);
            }
            let Some(target) = entry.symlink_target.as_deref() else {
                return SymlinkOutcome::Dangling(format!(
                    "symlink target text unavailable: {current}"
                ));
            };
            let Some(joined) = join_lexical(&current, target) else {
                return SymlinkOutcome::Dangling(format!("symlink escapes repo root: {target}"));
            };
            if !seen.insert(joined.clone()) {
                return SymlinkOutcome::Dangling(format!("symlink cycle at: {joined}"));
            }
            if let Some(next_entry) = self.entries.get(&joined) {
                if next_entry.is_symlink() {
                    current = joined;
                    continue;
                }
                return SymlinkOutcome::Resolved(vec![joined]);
            }
            // Check if `joined` refers to a directory in the snapshot.
            let prefix = format!("{joined}/");
            if seen.iter().any(|visited| visited.starts_with(&prefix)) {
                return SymlinkOutcome::Dangling(format!("symlink directory cycle at: {joined}"));
            }
            let under: Vec<String> = self
                .entries
                .range(prefix.clone()..)
                .take_while(|(p, _)| p.starts_with(&prefix))
                .map(|(p, _)| p.clone())
                .collect();
            if !under.is_empty() {
                return SymlinkOutcome::Resolved(under);
            }
            return SymlinkOutcome::Dangling(format!("dangling target: {joined}"));
        }

        SymlinkOutcome::Dangling(format!("exceeded {MAX_SYMLINK_HOPS} symlink hops"))
    }
}

/// Join a relative symlink `target` against the parent directory of `link_path`,
/// normalizing `.` and `..`. Returns `None` if absolute or escapes repo root.
pub fn join_lexical(link_path: &str, target: &str) -> Option<String> {
    if link_path.is_empty()
        || link_path.bytes().any(|b| b == 0)
        || target.is_empty()
        || target.starts_with('/')
        || target.bytes().any(|b| b == 0)
    {
        return None;
    }
    let mut stack: Vec<&str> = match link_path.rsplit_once('/') {
        Some((parent, _)) => parent.split('/').filter(|s| !s.is_empty()).collect(),
        None => Vec::new(),
    };
    for seg in target.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                stack.pop()?;
            }
            other => stack.push(other),
        }
    }
    if stack.is_empty() {
        return None;
    }
    Some(stack.join("/"))
}

/// Error for immutable commit SHA validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShaError {
    pub input: String,
    pub reason: String,
}

impl fmt::Display for ShaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid commit sha {:?}: {}", self.input, self.reason)
    }
}

impl std::error::Error for ShaError {}

/// Validate an immutable lowercase 40-hex (SHA-1) or 64-hex (SHA-256) commit SHA.
/// Refuses branches, tags, `HEAD`, abbreviations, uppercase hex, and all-zero SHAs.
pub fn validate_immutable_sha(sha: &str) -> Result<ObjectFormat, ShaError> {
    let err = |reason: &str| ShaError {
        input: sha.to_string(),
        reason: reason.to_string(),
    };
    if sha.is_empty() {
        return Err(err("empty"));
    }
    if !sha
        .bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(err(
            "must be lowercase hexadecimal (no refs, HEAD, or uppercase)",
        ));
    }
    if sha.bytes().all(|b| b == b'0') {
        return Err(err("all-zero SHA is not an immutable commit"));
    }
    match sha.len() {
        40 => Ok(ObjectFormat::Sha1),
        64 => Ok(ObjectFormat::Sha256),
        other => Err(err(&format!("expected 40 or 64 hex chars, got {other}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lexical_join_and_escape() {
        assert_eq!(
            join_lexical("infra/dns/chmod_sh.sh", "../../lib/chmod_sh.sh").as_deref(),
            Some("lib/chmod_sh.sh")
        );
        assert_eq!(
            join_lexical("pkgs/id/.opencode", "../../.opencode").as_deref(),
            Some(".opencode")
        );
        assert_eq!(join_lexical("a/b", "../../../etc/passwd"), None);
        assert_eq!(join_lexical("a/b", "/abs"), None);
    }

    #[test]
    fn sha_validation() {
        assert_eq!(
            validate_immutable_sha("d11a847846300854ebb922824b6f9f4277833e30").unwrap(),
            ObjectFormat::Sha1
        );
        assert!(validate_immutable_sha("HEAD").is_err());
        assert!(validate_immutable_sha("d11a8478").is_err());
        assert!(validate_immutable_sha("D11A847846300854EBB922824B6F9F4277833E30").is_err());
        assert!(validate_immutable_sha(&"0".repeat(40)).is_err());
    }

    #[test]
    fn resolve_symlink_rejects_ancestor_directory_cycles() {
        let mut entries = BTreeMap::new();
        entries.insert(
            "foo/self_link".to_string(),
            TreeEntry {
                mode: MODE_SYMLINK,
                oid: "a".repeat(40),
                symlink_target: Some(".".to_string()),
            },
        );
        entries.insert(
            "foo/sub/parent_link".to_string(),
            TreeEntry {
                mode: MODE_SYMLINK,
                oid: "b".repeat(40),
                symlink_target: Some("..".to_string()),
            },
        );
        entries.insert("foo/file.txt".to_string(), TreeEntry::file("c".repeat(40)));
        entries.insert(
            "bar/dir_link".to_string(),
            TreeEntry {
                mode: MODE_SYMLINK,
                oid: "d".repeat(40),
                symlink_target: Some("../real".to_string()),
            },
        );
        entries.insert("real/a.txt".to_string(), TreeEntry::file("e".repeat(40)));

        let snap = Snapshot::new("1".repeat(40), "2".repeat(40), ObjectFormat::Sha1, entries);
        assert!(matches!(
            snap.resolve_symlink_targets("foo/self_link"),
            SymlinkOutcome::Dangling(_)
        ));
        assert!(matches!(
            snap.resolve_symlink_targets("foo/sub/parent_link"),
            SymlinkOutcome::Dangling(_)
        ));
        assert_eq!(
            snap.resolve_symlink_targets("bar/dir_link"),
            SymlinkOutcome::Resolved(vec!["real/a.txt".to_string()])
        );
        assert_eq!(join_lexical("", "a"), None);
        assert_eq!(join_lexical("a b", "c"), None);
    }
}
