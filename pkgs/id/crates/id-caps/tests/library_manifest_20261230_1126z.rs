//! Integration tests for `id_caps::library_manifest` KDL parsing,
//! `LibraryKind`/`BuildMode` spellings, purity detection, pinned catalog
//! requirements, and fail-closed rejection (Refs #10027).

use std::collections::BTreeSet;

use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest};

#[test]
fn kind_and_build_mode_kdl_spellings_match_contract() {
    assert_eq!(LibraryKind::DllLibrary.as_str(), "dll-library");
    assert_eq!(LibraryKind::SourceLibrary.as_str(), "source-library");
    assert_eq!(LibraryKind::UrlLibrary.as_str(), "url-library");

    assert_eq!(BuildMode::Dll.as_str(), "dll");
    assert_eq!(BuildMode::CompileIn.as_str(), "compile-in");
    assert_eq!(BuildMode::Dual.as_str(), "dual");
}

#[test]
fn parses_pinned_and_unpinned_platform_requirements_in_order()
-> Result<(), Box<dyn std::error::Error>> {
    let manifest_kdl = r#"
library "clock-helper" version="1.2.0" {
    kind "source-library"
    build-mode "compile-in"
    hash "blake3:0123456789abcdef"
    license "MIT"
    platform {
        requires "RocCap"
        requires "records.read"
        requires "time.now" version=1
    }
}
"#;

    let manifest = LibraryManifest::parse(manifest_kdl)?;
    assert_eq!(manifest.name, "clock-helper");
    assert_eq!(manifest.version, "1.2.0");
    assert_eq!(manifest.kind, LibraryKind::SourceLibrary);
    assert_eq!(manifest.build_mode, BuildMode::CompileIn);
    assert_eq!(manifest.hash, "blake3:0123456789abcdef");
    assert_eq!(manifest.license, "MIT");
    assert!(!manifest.is_pure());
    assert_eq!(
        manifest.requirement_names(),
        BTreeSet::from(["RocCap", "records.read", "time.now"])
    );
    assert_eq!(manifest.requirements.len(), 3);
    assert!(!manifest.requirements[0].is_pinned());
    assert!(!manifest.requirements[1].is_pinned());
    assert!(manifest.requirements[2].is_pinned());
    assert_eq!(manifest.requirements[2].version_pin, Some(1));
    Ok(())
}

#[test]
fn absent_or_empty_platform_block_marks_library_pure() -> Result<(), Box<dyn std::error::Error>> {
    let absent_kdl = r#"
library "math-core" version="0.4.0" {
    kind "dll-library"
    build-mode "dll"
    hash "blake3:aaaa"
    license "Apache-2.0"
}
"#;
    let empty_block_kdl = r#"
library "math-empty" version="0.4.1" {
    kind "source-library"
    build-mode "compile-in"
    hash "blake3:bbbb"
    license "MIT"
    platform {}
}
"#;

    let absent = LibraryManifest::parse(absent_kdl)?;
    assert!(absent.is_pure());
    assert!(absent.requirements.is_empty());

    let empty_block = LibraryManifest::parse(empty_block_kdl)?;
    assert!(empty_block.is_pure());
    assert!(empty_block.requirements.is_empty());
    Ok(())
}

#[test]
fn fail_closed_on_world_kind_unknown_cap_duplicate_req_and_missing_hash() {
    let world_kind = r#"
library "bad-kind" version="1.0.0" {
    kind "world"
    build-mode "compile-in"
    hash "blake3:1111"
    license "MIT"
}
"#;
    assert!(LibraryManifest::parse(world_kind).is_err());

    let unknown_cap = r#"
library "bad-cap" version="1.0.0" {
    kind "source-library"
    build-mode "compile-in"
    hash "blake3:2222"
    license "MIT"
    platform {
        requires "unknown.capability.v99"
    }
}
"#;
    assert!(LibraryManifest::parse(unknown_cap).is_err());

    let duplicate_req = r#"
library "dup-cap" version="1.0.0" {
    kind "source-library"
    build-mode "compile-in"
    hash "blake3:3333"
    license "MIT"
    platform {
        requires "time.now"
        requires "time.now"
    }
}
"#;
    assert!(LibraryManifest::parse(duplicate_req).is_err());

    let missing_hash = r#"
library "no-hash" version="1.0.0" {
    kind "source-library"
    build-mode "compile-in"
    license "MIT"
}
"#;
    assert!(LibraryManifest::parse(missing_hash).is_err());
}
