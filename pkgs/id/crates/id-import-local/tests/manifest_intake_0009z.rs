#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_import_local::{
    LocalTextCompanion, ManifestError, local_intake_manifest, total_byte_length,
    unique_duplicate_group_count,
};

#[test]
fn manifest_normalizes_sorts_deduplicates_groups_and_computes_totals() {
    let records = [
        LocalTextCompanion {
            relative_path: "notes\\b.txt",
            bytes: b"same payload",
        },
        LocalTextCompanion {
            relative_path: "./notes/a.txt",
            bytes: b"same payload",
        },
        LocalTextCompanion {
            relative_path: "docs//readme.md",
            bytes: b"different",
        },
    ];

    let entries = local_intake_manifest(&records).unwrap();
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0].relative_path, "docs/readme.md");
    assert_eq!(entries[0].file_name(), "readme.md");
    assert_eq!(entries[1].relative_path, "notes/a.txt");
    assert_eq!(entries[2].relative_path, "notes/b.txt");

    assert_eq!(entries[1].duplicate_group, entries[2].duplicate_group);
    assert_ne!(entries[0].duplicate_group, entries[1].duplicate_group);
    assert!(!entries[0].is_collision_group());
    assert_eq!(entries[0].digest_hex().len(), 64);

    assert_eq!(unique_duplicate_group_count(&entries), 2);
    assert_eq!(total_byte_length(&entries), 12 + 12 + 9);
}

#[test]
fn manifest_rejects_traversal_absolute_drive_prefixed_empty_and_duplicate_paths() {
    for bad in [
        "",
        ".",
        "/",
        "/etc/passwd",
        "\\\\server\\share",
        "C:/secret.txt",
        "d:\\notes.txt",
        "a/../b.txt",
        "../outside.txt",
    ] {
        let err = local_intake_manifest(&[LocalTextCompanion {
            relative_path: bad,
            bytes: b"x",
        }])
        .unwrap_err();
        assert_eq!(err.code(), "invalid_path", "path {bad:?}");
        assert_eq!(err.path(), bad);
    }

    let dup_err = local_intake_manifest(&[
        LocalTextCompanion {
            relative_path: "dir/file.txt",
            bytes: b"one",
        },
        LocalTextCompanion {
            relative_path: "./dir\\file.txt",
            bytes: b"two",
        },
    ])
    .unwrap_err();
    assert_eq!(
        dup_err,
        ManifestError::DuplicatePath("dir/file.txt".to_owned())
    );
    assert_eq!(dup_err.code(), "duplicate_path");
    assert_eq!(dup_err.path(), "dir/file.txt");
}
