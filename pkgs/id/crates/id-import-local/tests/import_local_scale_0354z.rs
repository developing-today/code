//! Scale, deduplication, and path-normalization regression tests for `id-import-local`.

use id_import_local::{
    LocalTextCompanion, ManifestError, local_intake_manifest, total_byte_length,
    unique_duplicate_group_count,
};

#[test]
fn large_batch_manifest_is_sorted_and_deduplicates_identical_payloads()
-> Result<(), Box<dyn std::error::Error>> {
    let mut paths = Vec::with_capacity(256);
    let mut payloads = Vec::with_capacity(256);
    for idx in (0..256usize).rev() {
        paths.push(format!("archive/bucket_{:02}/note_{idx:03}.txt", idx % 8));
        // 32 distinct payloads repeated 8 times each across buckets.
        let group_idx = idx % 32;
        payloads.push(format!("deterministic local companion body #{group_idx:02}\n").into_bytes());
    }

    let records: Vec<LocalTextCompanion<'_>> = paths
        .iter()
        .zip(payloads.iter())
        .map(|(path, bytes)| LocalTextCompanion {
            relative_path: path.as_str(),
            bytes: bytes.as_slice(),
        })
        .collect();

    let manifest = local_intake_manifest(&records)?;
    assert_eq!(manifest.len(), 256);
    assert_eq!(unique_duplicate_group_count(&manifest), 32);

    // Verify strict lexicographic ordering on normalized relative_path.
    for pair in manifest.windows(2) {
        assert!(pair[0].relative_path < pair[1].relative_path);
    }

    let expected_bytes: u64 = payloads.iter().map(|b| b.len() as u64).sum();
    assert_eq!(total_byte_length(&manifest), expected_bytes);

    for entry in &manifest {
        assert_eq!(entry.digest_hex().len(), 64);
        assert!(!entry.is_collision_group());
        assert!(entry.file_name().ends_with(".txt"));
    }
    Ok(())
}

#[test]
fn path_normalization_merges_slashes_and_rejects_escape_vectors()
-> Result<(), Box<dyn std::error::Error>> {
    let valid_records = [
        LocalTextCompanion {
            relative_path: r".\notes\\sub\./alpha.md",
            bytes: b"alpha",
        },
        LocalTextCompanion {
            relative_path: "notes/sub/beta.md",
            bytes: b"alpha",
        },
    ];
    let entries = local_intake_manifest(&valid_records)?;
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].relative_path, "notes/sub/alpha.md");
    assert_eq!(entries[1].relative_path, "notes/sub/beta.md");
    assert_eq!(entries[0].duplicate_group, entries[1].duplicate_group);
    assert_eq!(unique_duplicate_group_count(&entries), 1);

    // Duplicate after normalization must return DuplicatePath with stable error code.
    let dup_records = [
        LocalTextCompanion {
            relative_path: "dir/file.txt",
            bytes: b"one",
        },
        LocalTextCompanion {
            relative_path: r".\dir\\file.txt",
            bytes: b"two",
        },
    ];
    match local_intake_manifest(&dup_records) {
        Err(err @ ManifestError::DuplicatePath(_)) => {
            assert_eq!(err.code(), "duplicate_path");
            assert_eq!(err.path(), "dir/file.txt");
        }
        other => {
            return Err(format!("expected DuplicatePath error, got {other:?}").into());
        }
    }

    for bad_path in ["/etc/passwd", r"C:\secret\doc.txt", "a/../b.txt", "./."] {
        let bad = [LocalTextCompanion {
            relative_path: bad_path,
            bytes: b"x",
        }];
        match local_intake_manifest(&bad) {
            Err(err @ ManifestError::InvalidPath { .. }) => {
                assert_eq!(err.code(), "invalid_path");
                assert_eq!(err.path(), bad_path);
            }
            other => {
                return Err(
                    format!("expected InvalidPath for {bad_path:?}, got {other:?}").into(),
                );
            }
        }
    }
    Ok(())
}

#[test]
fn empty_intake_manifest_reports_zero_totals() -> Result<(), Box<dyn std::error::Error>> {
    let entries = local_intake_manifest(&[])?;
    assert!(entries.is_empty());
    assert_eq!(unique_duplicate_group_count(&entries), 0);
    assert_eq!(total_byte_length(&entries), 0);
    Ok(())
}
