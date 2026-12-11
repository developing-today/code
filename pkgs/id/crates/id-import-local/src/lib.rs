//! Pure metadata model for a local text-companion intake manifest.
//!
//! The caller supplies paths and bytes after its own permission check. This
//! crate performs no filesystem or network access and never retains file
//! contents in the returned manifest.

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

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManifestError {
    pub path: String,
}

/// Build a deterministic, metadata-only manifest for caller-provided files.
pub fn local_intake_manifest(
    _records: &[LocalTextCompanion<'_>],
) -> Result<Vec<ManifestEntry>, ManifestError> {
    Ok(Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;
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
            assert_eq!(entry.byte_length as usize, records.iter().find(|r| {
                r.relative_path == entry.relative_path
            }).unwrap().bytes.len());
        }
        let actual_groups: BTreeSet<BTreeSet<String>> = actual.into_values().collect();
        let expected_groups: BTreeSet<BTreeSet<String>> = expected.into_values().collect();
        assert_eq!(actual_groups, expected_groups);
    }

    #[test]
    fn local_intake_manifest_uses_raw_blake3_256_and_normalizes_paths() {
        let records = [LocalTextCompanion {
            relative_path: "./docs\\guide.txt",
            bytes: b"guide",
        }];

        let manifest = local_intake_manifest(&records).unwrap();
        assert_eq!(manifest[0].relative_path, "docs/guide.txt");
        assert_eq!(manifest[0].blake3_digest, *blake3::hash(b"guide").as_bytes());
    }
}
