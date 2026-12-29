//! Pure metadata model for a local text-companion intake manifest.
//!
//! The caller supplies paths and bytes after its own permission check. This
//! crate performs no filesystem or network access and never retains file
//! contents in the returned manifest.
//!
//! The [`filing`] module builds on [`ManifestEntry`] with in-memory
//! paper-inbox labels and reversible confirmation receipts invoked after
//! explicit user confirmation, without modifying files or persisting state.

pub mod filing;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LocalTextCompanion<'a> {
    pub relative_path: &'a str,
    pub bytes: &'a [u8],
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManifestEntry {
    pub relative_path: String,
    pub byte_length: u64,
    pub blake3_digest: [u8; 32],
    pub duplicate_group: String,
}

impl ManifestEntry {
    /// Returns the lowercase 64-character hexadecimal representation of
    /// `blake3_digest`.
    #[must_use]
    pub fn digest_hex(&self) -> String {
        hex_digest(&self.blake3_digest)
    }

    /// Returns `true` when `duplicate_group` carries a collision-disambiguation
    /// suffix (`:collision-`).
    #[must_use]
    pub fn is_collision_group(&self) -> bool {
        self.duplicate_group.contains(":collision-")
    }

    /// Returns the final path segment (file name) of `relative_path`.
    #[must_use]
    pub fn file_name(&self) -> &str {
        self.relative_path
            .rsplit('/')
            .next()
            .unwrap_or(self.relative_path.as_str())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ManifestError {
    InvalidPath { path: String, reason: &'static str },
    DuplicatePath(String),
}

impl std::fmt::Display for ManifestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidPath { path, reason } => {
                write!(f, "invalid relative path {path:?}: {reason}")
            }
            Self::DuplicatePath(path) => {
                write!(f, "multiple input records normalize to {path:?}")
            }
        }
    }
}

impl std::error::Error for ManifestError {}

impl ManifestError {
    /// Returns a stable, snake_case machine-readable error code for this error.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::InvalidPath { .. } => "invalid_path",
            Self::DuplicatePath(_) => "duplicate_path",
        }
    }

    /// Returns the offending input or normalized path associated with this error.
    #[must_use]
    pub fn path(&self) -> &str {
        match self {
            Self::InvalidPath { path, .. } | Self::DuplicatePath(path) => path.as_str(),
        }
    }
}

/// Counts the number of distinct `duplicate_group` identifiers across `entries`.
#[must_use]
pub fn unique_duplicate_group_count(entries: &[ManifestEntry]) -> usize {
    use std::collections::BTreeSet;

    let groups: BTreeSet<&str> = entries
        .iter()
        .map(|entry| entry.duplicate_group.as_str())
        .collect();
    groups.len()
}

/// Returns the saturating sum of `byte_length` across all `entries`.
#[must_use]
pub fn total_byte_length(entries: &[ManifestEntry]) -> u64 {
    entries
        .iter()
        .fold(0u64, |acc, entry| acc.saturating_add(entry.byte_length))
}

/// Build a deterministic, metadata-only manifest for caller-provided files.
pub fn local_intake_manifest(
    records: &[LocalTextCompanion<'_>],
) -> Result<Vec<ManifestEntry>, ManifestError> {
    use std::collections::{BTreeMap, BTreeSet};

    let mut normalized = Vec::with_capacity(records.len());
    let mut paths = BTreeSet::new();
    for record in records {
        let relative_path = normalize_relative_path(record.relative_path)?;
        if !paths.insert(relative_path.clone()) {
            return Err(ManifestError::DuplicatePath(relative_path));
        }
        normalized.push((relative_path, record.bytes));
    }
    normalized.sort_by(|left, right| left.0.cmp(&right.0));

    // Group by the actual bytes first. The digest is metadata and the common
    // group identifier, but equality never relies on collision resistance.
    // Borrow each payload and carry its digest forward instead of allocating
    // byte-for-byte copies or hashing the same record again on lookup.
    let mut groups: BTreeMap<[u8; 32], BTreeSet<&[u8]>> = BTreeMap::new();
    let normalized: Vec<_> = normalized
        .into_iter()
        .map(|(relative_path, bytes)| {
            let digest = *blake3::hash(bytes).as_bytes();
            groups.entry(digest).or_default().insert(bytes);
            (relative_path, digest, bytes)
        })
        .collect();

    let mut group_ids: BTreeMap<([u8; 32], &[u8]), String> = BTreeMap::new();
    for (digest, contents) in groups {
        let digest_hex = hex_digest(&digest);
        let collision = contents.len() > 1;
        for (index, bytes) in contents.into_iter().enumerate() {
            let id = if collision {
                format!("blake3:{digest_hex}:collision-{index}")
            } else {
                format!("blake3:{digest_hex}")
            };
            group_ids.insert((digest, bytes), id);
        }
    }

    Ok(normalized
        .into_iter()
        .map(|(relative_path, digest, bytes)| {
            let duplicate_group = group_ids
                .get(&(digest, bytes))
                .expect("every input's exact bytes were assigned a group")
                .clone();
            ManifestEntry {
                relative_path,
                byte_length: bytes.len() as u64,
                blake3_digest: digest,
                duplicate_group,
            }
        })
        .collect())
}

fn normalize_relative_path(path: &str) -> Result<String, ManifestError> {
    let invalid = |reason| ManifestError::InvalidPath {
        path: path.to_owned(),
        reason,
    };
    let portable = path.replace('\\', "/");
    if portable.starts_with('/') {
        return Err(invalid("absolute paths are not allowed"));
    }
    let first = portable.split('/').next().unwrap_or_default();
    if first.as_bytes().get(1) == Some(&b':') && first.as_bytes()[0].is_ascii_alphabetic() {
        return Err(invalid("drive-prefixed paths are not allowed"));
    }

    let mut components = Vec::new();
    for component in portable.split('/') {
        match component {
            "" | "." => {}
            ".." => return Err(invalid("parent path segments are not allowed")),
            other => components.push(other),
        }
    }
    if components.is_empty() {
        return Err(invalid("path must name a file"));
    }
    Ok(components.join("/"))
}

fn hex_digest(digest: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(64);
    for byte in digest {
        encoded.push(HEX[(byte >> 4) as usize] as char);
        encoded.push(HEX[(byte & 0x0f) as usize] as char);
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::collections::{BTreeMap, BTreeSet};

    #[test]
    fn local_intake_manifest_matches_independent_exact_byte_oracle() {
        let records = [
            LocalTextCompanion {
                relative_path: "receipts/same.txt",
                bytes: b"first receipt",
            },
            LocalTextCompanion {
                relative_path: "manuals/copy.txt",
                bytes: b"shared manual",
            },
            LocalTextCompanion {
                relative_path: "manuals/same.txt",
                bytes: b"second receipt",
            },
            LocalTextCompanion {
                relative_path: "archive/manual.txt",
                bytes: b"shared manual",
            },
        ];

        // Oracle: group paths directly by their original byte vectors. It
        // does not call the implementation's hashing or grouping helpers.
        let mut expected: BTreeMap<Vec<u8>, BTreeSet<String>> = BTreeMap::new();
        for record in &records {
            expected
                .entry(record.bytes.to_vec())
                .or_default()
                .insert(record.relative_path.to_owned());
        }

        let manifest = local_intake_manifest(&records).unwrap();
        assert_eq!(manifest.len(), records.len());
        assert_eq!(
            manifest
                .iter()
                .map(|entry| entry.relative_path.as_str())
                .collect::<Vec<_>>(),
            [
                "archive/manual.txt",
                "manuals/copy.txt",
                "manuals/same.txt",
                "receipts/same.txt"
            ]
        );

        let mut actual: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for entry in &manifest {
            actual
                .entry(entry.duplicate_group.clone())
                .or_default()
                .insert(entry.relative_path.clone());
            assert_eq!(
                entry.byte_length as usize,
                records
                    .iter()
                    .find(|r| { r.relative_path == entry.relative_path })
                    .unwrap()
                    .bytes
                    .len()
            );
        }
        let actual_groups: BTreeSet<BTreeSet<String>> = actual.into_values().collect();
        let expected_groups: BTreeSet<BTreeSet<String>> = expected.into_values().collect();
        assert_eq!(actual_groups, expected_groups);
    }

    #[test]
    fn local_intake_manifest_groups_identical_bytes_from_separate_buffers() {
        let first = vec![b'a'; 4096];
        let second = first.clone();
        let mut distinct = first.clone();
        distinct[4095] = b'b';

        let records = [
            LocalTextCompanion {
                relative_path: "a/receipt.txt",
                bytes: &first,
            },
            LocalTextCompanion {
                relative_path: "b/copy.txt",
                bytes: &second,
            },
            LocalTextCompanion {
                relative_path: "b/receipt.txt",
                bytes: &distinct,
            },
        ];
        let manifest = local_intake_manifest(&records).unwrap();
        assert_eq!(manifest[0].duplicate_group, manifest[1].duplicate_group);
        assert_ne!(manifest[0].duplicate_group, manifest[2].duplicate_group);
        assert!(manifest.iter().all(|entry| entry.byte_length == 4096));
    }

    #[test]
    fn local_intake_manifest_uses_raw_blake3_256_and_normalizes_paths() {
        let records = [LocalTextCompanion {
            relative_path: "./docs\\guide.txt",
            bytes: b"guide",
        }];

        let manifest = local_intake_manifest(&records).unwrap();
        assert_eq!(manifest[0].relative_path, "docs/guide.txt");
        assert_eq!(
            manifest[0].blake3_digest,
            *blake3::hash(b"guide").as_bytes()
        );
    }

    #[test]
    fn local_intake_manifest_rejects_absolute_and_parent_paths() {
        for path in [
            "/etc/passwd",
            "../secret.txt",
            "folder/../secret.txt",
            r"C:\private\secret.txt",
            r"\server\share\secret.txt",
        ] {
            let records = [LocalTextCompanion {
                relative_path: path,
                bytes: b"private",
            }];
            assert!(
                local_intake_manifest(&records).is_err(),
                "accepted {path:?}"
            );
        }
    }

    proptest! {
        #[test]
        fn local_intake_manifest_is_independent_of_input_order(
            contents in prop::collection::vec(
                prop::collection::vec(any::<u8>(), 0..24),
                1..10
            )
        ) {
            let source: Vec<(String, Vec<u8>)> = contents
                .into_iter()
                .enumerate()
                .map(|(index, bytes)| (format!("file-{index}.txt"), bytes))
                .collect();
            let records: Vec<_> = source
                .iter()
                .map(|(path, bytes)| LocalTextCompanion {
                    relative_path: path,
                    bytes,
                })
                .collect();
            let reversed: Vec<_> = records.iter().rev().cloned().collect();

            prop_assert_eq!(
                local_intake_manifest(&records).unwrap(),
                local_intake_manifest(&reversed).unwrap()
            );
        }
    }

    #[test]
    fn manifest_entry_error_and_summary_helpers_work_consistently() {
        let records = [
            LocalTextCompanion {
                relative_path: "notes/a.txt",
                bytes: b"hello",
            },
            LocalTextCompanion {
                relative_path: "copies/b.txt",
                bytes: b"hello",
            },
            LocalTextCompanion {
                relative_path: "root.md",
                bytes: b"world!",
            },
        ];
        let manifest_res = local_intake_manifest(&records);
        assert!(manifest_res.is_ok());
        if let Ok(entries) = manifest_res {
            assert_eq!(entries.len(), 3);
            assert_eq!(unique_duplicate_group_count(&entries), 2);
            assert_eq!(total_byte_length(&entries), 16);

            let first = &entries[0];
            assert_eq!(first.file_name(), "b.txt");
            assert_eq!(first.digest_hex().len(), 64);
            assert!(!first.is_collision_group());
            assert_eq!(
                first.duplicate_group,
                format!("blake3:{}", first.digest_hex())
            );

            let root = &entries[2];
            assert_eq!(root.file_name(), "root.md");
        }

        let collision_entry = ManifestEntry {
            relative_path: "dir/col.txt".to_string(),
            byte_length: 4,
            blake3_digest: [0u8; 32],
            duplicate_group: "blake3:0000:collision-0".to_string(),
        };
        assert!(collision_entry.is_collision_group());

        let invalid = ManifestError::InvalidPath {
            path: "../bad.txt".to_string(),
            reason: "parent path segments are not allowed",
        };
        assert_eq!(invalid.code(), "invalid_path");
        assert_eq!(invalid.path(), "../bad.txt");

        let dup = ManifestError::DuplicatePath("dup.txt".to_string());
        assert_eq!(dup.code(), "duplicate_path");
        assert_eq!(dup.path(), "dup.txt");
    }
}
