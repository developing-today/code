//! Integration tests for `id_caps::library_manifest` covering KDL manifest
//! parsing, pure vs. platform-requiring libraries, exact version pinning,
//! kind/build-mode agreement, URL libraries, migrations, subtypes/attachments,
//! and fail-closed rejection paths.
//!
//! Refs #5956, Refs #5969, Refs #10027, Refs #12640.

use id_caps::library_manifest::{
    AttachmentDecl, BuildMode, LibraryKind, LibraryManifest, MigrationDecl, PlatformRequirement,
    SubtypeDecl,
};
use id_caps::world_caps::PRODUCTION_CATALOG_ENTRIES;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn pure_source_library_parses_with_optional_metadata_and_migrations() -> TestResult {
    let kdl = r#"
// Pure Roc library manifest with subtype, attachment, and migration metadata.
library "roc-geometry" version="1.2.0" {
    kind "source-library"
    build-mode "compile-in"
    hash "blake3:0123456789abcdef"
    license "MIT OR Apache-2.0"
    subtype "geo/shape" version="1.0.0" hash="blake3:aaaa"
    attach "genre:graphics" mode="discover"
    migrate from="1.0.0"
    migrate from="1.1.0"
}
"#;
    let m = LibraryManifest::parse(kdl)?;
    assert_eq!(m.name, "roc-geometry");
    assert_eq!(m.version, "1.2.0");
    assert_eq!(m.kind, LibraryKind::SourceLibrary);
    assert_eq!(m.kind.as_str(), "source-library");
    assert_eq!(m.build_mode, BuildMode::CompileIn);
    assert_eq!(m.build_mode.as_str(), "compile-in");
    assert_eq!(m.hash, "blake3:0123456789abcdef");
    assert_eq!(m.license, "MIT OR Apache-2.0");
    assert!(m.is_pure());
    assert!(!m.is_url_library());
    assert!(m.requirement_names().is_empty());
    assert!(!m.requires("records.read"));
    assert_eq!(m.pinned_version("records.read"), None);
    assert!(m.has_migrations());
    assert!(m.migrates_from("1.0.0"));
    assert!(m.migrates_from("1.1.0"));
    assert!(!m.migrates_from("0.9.0"));
    assert_eq!(
        m.migrations,
        vec![
            MigrationDecl {
                from: "1.0.0".to_owned()
            },
            MigrationDecl {
                from: "1.1.0".to_owned()
            },
        ]
    );
    assert_eq!(
        m.subtypes,
        vec![SubtypeDecl {
            name: "geo/shape".to_owned(),
            version: Some("1.0.0".to_owned()),
            hash: Some("blake3:aaaa".to_owned()),
        }]
    );
    assert_eq!(
        m.attachments,
        vec![AttachmentDecl {
            target: "genre:graphics".to_owned(),
            mode: Some("discover".to_owned()),
        }]
    );
    assert_eq!(m.source_url, None);
    Ok(())
}

#[test]
fn platform_requirements_exact_pin_and_unpinned_accessors() -> TestResult {
    let first = PRODUCTION_CATALOG_ENTRIES
        .first()
        .ok_or("PRODUCTION_CATALOG_ENTRIES must be non-empty")?;
    let second = PRODUCTION_CATALOG_ENTRIES
        .get(1)
        .ok_or("PRODUCTION_CATALOG_ENTRIES must have at least two entries")?;

    let kdl = format!(
        r#"
library "roc-net-helper" version="0.4.0" {{
    kind "dll-library"
    build-mode "dual"
    hash "blake3:fedcba9876543210"
    license "Apache-2.0"
    platform {{
        requires "{first_name}" version={first_ver}
        requires "{second_name}"
    }}
}}
"#,
        first_name = first.name,
        first_ver = first.version,
        second_name = second.name,
    );

    let m = LibraryManifest::parse(&kdl)?;
    assert_eq!(m.kind, LibraryKind::DllLibrary);
    assert_eq!(m.kind.as_str(), "dll-library");
    assert_eq!(m.build_mode, BuildMode::Dual);
    assert_eq!(m.build_mode.as_str(), "dual");
    assert!(!m.is_pure());
    assert!(!m.has_migrations());
    assert!(m.requires(first.name));
    assert!(m.requires(second.name));
    assert_eq!(m.pinned_version(first.name), Some(first.version));
    assert_eq!(m.pinned_version(second.name), None);

    let names = m.requirement_names();
    assert_eq!(names.len(), 2);
    assert!(names.contains(first.name));
    assert!(names.contains(second.name));

    let req0 = m.requirements.first().ok_or("missing req0")?;
    let req1 = m.requirements.get(1).ok_or("missing req1")?;
    assert!(req0.is_pinned());
    assert!(!req1.is_pinned());
    assert_eq!(
        *req0,
        PlatformRequirement {
            name: first.name.to_owned(),
            version_pin: Some(first.version),
        }
    );
    Ok(())
}

#[test]
fn url_library_accepts_any_build_mode_and_requires_source_url() -> TestResult {
    let valid_url = r#"
library "ext-codec" version="2.0.0" {
    kind "url-library"
    build-mode "dll"
    hash "blake3:deadbeef"
    license "MIT"
    source url="https://example.invalid/ext-codec-2.0.0.tar.gz"
}
"#;
    let m = LibraryManifest::parse(valid_url)?;
    assert!(m.is_url_library());
    assert_eq!(m.kind.as_str(), "url-library");
    assert_eq!(m.build_mode.as_str(), "dll");
    assert_eq!(
        m.source_url.as_deref(),
        Some("https://example.invalid/ext-codec-2.0.0.tar.gz")
    );

    let missing_source = r#"
library "ext-codec" version="2.0.0" {
    kind "url-library"
    build-mode "compile-in"
    hash "blake3:deadbeef"
    license "MIT"
}
"#;
    assert!(LibraryManifest::parse(missing_source).is_err());
    Ok(())
}

#[test]
fn fail_closed_rejects_mismatched_modes_wildcards_duplicates_and_bad_pins() -> TestResult {
    let first = PRODUCTION_CATALOG_ENTRIES
        .first()
        .ok_or("PRODUCTION_CATALOG_ENTRIES must be non-empty")?;

    // dll-library with compile-in must fail.
    let mode_mismatch = r#"
library "bad-mode" version="1.0.0" {
    kind "dll-library"
    build-mode "compile-in"
    hash "blake3:1111"
    license "MIT"
}
"#;
    assert!(LibraryManifest::parse(mode_mismatch).is_err());

    // Wildcard platform requirement must fail.
    let wildcard_req = r#"
library "bad-wild" version="1.0.0" {
    kind "source-library"
    build-mode "compile-in"
    hash "blake3:1111"
    license "MIT"
    platform {
        requires "records.*"
    }
}
"#;
    assert!(LibraryManifest::parse(wildcard_req).is_err());

    // Unknown catalog requirement must fail.
    let unknown_req = r#"
library "bad-unknown" version="1.0.0" {
    kind "source-library"
    build-mode "compile-in"
    hash "blake3:1111"
    license "MIT"
    platform {
        requires "nonexistent.capability.entry"
    }
}
"#;
    assert!(LibraryManifest::parse(unknown_req).is_err());

    // Duplicate requirement must fail.
    let dup_req = format!(
        r#"
library "bad-dup" version="1.0.0" {{
    kind "source-library"
    build-mode "compile-in"
    hash "blake3:1111"
    license "MIT"
    platform {{
        requires "{name}"
        requires "{name}"
    }}
}}
"#,
        name = first.name,
    );
    assert!(LibraryManifest::parse(&dup_req).is_err());

    // Version pin mismatch must fail.
    let bad_pin = format!(
        r#"
library "bad-pin" version="1.0.0" {{
    kind "source-library"
    build-mode "compile-in"
    hash "blake3:1111"
    license "MIT"
    platform {{
        requires "{name}" version={wrong}
    }}
}}
"#,
        name = first.name,
        wrong = first.version + 99,
    );
    assert!(LibraryManifest::parse(&bad_pin).is_err());

    // Duplicate migrate from must fail.
    let dup_migrate = r#"
library "bad-migrate" version="1.2.0" {
    kind "source-library"
    build-mode "compile-in"
    hash "blake3:1111"
    license "MIT"
    migrate from="1.0.0"
    migrate from="1.0.0"
}
"#;
    assert!(LibraryManifest::parse(dup_migrate).is_err());

    // Empty hash must fail.
    let empty_hash = r#"
library "bad-hash" version="1.0.0" {
    kind "source-library"
    build-mode "compile-in"
    hash ""
    license "MIT"
}
"#;
    assert!(LibraryManifest::parse(empty_hash).is_err());
    Ok(())
}
