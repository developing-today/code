//! Additive integration tests for `id_import_local` path normalization,
//! duplicate-path rejection, content-addressed grouping, and totals.

use id_import_local::{
    LocalTextCompanion, ManifestError, local_intake_manifest, total_byte_length,
    unique_duplicate_group_count,
};

#[test]
fn intake_manifest_normalizes_sorts_and_deduplicates_by_exact_bytes() -> Result<(), ManifestError> {
    let records = [
        LocalTextCompanion {
            relative_path: "notes\\sub/./b.md",
            bytes: b"shared-body",
        },
        LocalTextCompanion {
            relative_path: "a.md",
            bytes: b"unique-body-1234",
        },
        LocalTextCompanion {
            relative_path: "./notes/sub/c.md",
            bytes: b"shared-body",
        },
    ];

    let entries = local_intake_manifest(&records)?;
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0].relative_path, "a.md");
    assert_eq!(entries[1].relative_path, "notes/sub/b.md");
    assert_eq!(entries[2].relative_path, "notes/sub/c.md");

    assert_eq!(entries[1].file_name(), "b.md");
    assert_eq!(entries[1].digest_hex().len(), 64);
    assert!(!entries[1].is_collision_group());
    assert_eq!(entries[1].duplicate_group, entries[2].duplicate_group);
    assert_ne!(entries[0].duplicate_group, entries[1].duplicate_group);

    assert_eq!(unique_duplicate_group_count(&entries), 2);
    assert_eq!(total_byte_length(&entries), 16 + 11 + 11);
    Ok(())
}

#[test]
fn invalid_and_colliding_normalized_paths_return_structured_errors() {
    for bad in [
        "/etc/passwd",
        "\\root\\file.txt",
        "C:/Windows/win.ini",
        "notes/../secret.md",
        "././",
        "",
    ] {
        let err = local_intake_manifest(&[LocalTextCompanion {
            relative_path: bad,
            bytes: b"x",
        }]);
        assert!(matches!(err, Err(ManifestError::InvalidPath { .. })));
        if let Err(e) = err {
            assert_eq!(e.code(), "invalid_path");
            assert_eq!(e.path(), bad);
        }
    }

    let dup = local_intake_manifest(&[
        LocalTextCompanion {
            relative_path: "docs/readme.md",
            bytes: b"one",
        },
        LocalTextCompanion {
            relative_path: "./docs\\readme.md",
            bytes: b"two",
        },
    ]);
    assert_eq!(
        dup,
        Err(ManifestError::DuplicatePath("docs/readme.md".to_owned()))
    );
    if let Err(e) = dup {
        assert_eq!(e.code(), "duplicate_path");
        assert_eq!(e.path(), "docs/readme.md");
    }
}
