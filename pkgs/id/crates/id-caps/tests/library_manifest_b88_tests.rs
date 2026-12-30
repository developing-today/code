#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest};

#[test]
fn library_kind_and_build_mode_as_str_are_stable() {
    assert_eq!(LibraryKind::DllLibrary.as_str(), "dll-library");
    assert_eq!(LibraryKind::SourceLibrary.as_str(), "source-library");
    assert_eq!(LibraryKind::UrlLibrary.as_str(), "url-library");
    assert_eq!(BuildMode::Dll.as_str(), "dll");
    assert_eq!(BuildMode::CompileIn.as_str(), "compile-in");
    assert_eq!(BuildMode::Dual.as_str(), "dual");
}

#[test]
fn parses_manifest_with_requirements_and_version_pin() {
    let text = r#"
library "helper" version="1.2.3" {
    kind "source-library"
    build-mode "compile-in"
    hash "blake3:abc123"
    license "Apache-2.0"
    platform {
        requires "records.read"
        requires "time.now" version=1
    }
}
"#;
    let m = LibraryManifest::parse(text).unwrap();
    assert_eq!(m.name, "helper");
    assert_eq!(m.version, "1.2.3");
    assert_eq!(m.kind, LibraryKind::SourceLibrary);
    assert_eq!(m.build_mode, BuildMode::CompileIn);
    assert!(!m.is_pure());
    assert_eq!(
        m.requirement_names(),
        BTreeSet::from(["records.read", "time.now"])
    );
}

#[test]
fn absent_platform_block_is_pure() {
    let text = r#"
library "pure_util" version="0.1.0" {
    kind "source-library"
    build-mode "compile-in"
    hash "blake3:000"
    license "MIT"
}
"#;
    let m = LibraryManifest::parse(text).unwrap();
    assert!(m.is_pure());
    assert!(m.requirement_names().is_empty());
}

#[test]
fn rejects_non_library_root_node() {
    let text = r#"package "not_a_library" version="1.0.0" {}"#;
    assert!(LibraryManifest::parse(text).is_err());
}
