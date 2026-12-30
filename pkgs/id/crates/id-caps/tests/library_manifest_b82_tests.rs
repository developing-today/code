#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest};
use id_caps::world_caps::PROVIDER_REGISTRY;

#[test]
fn library_kind_and_build_mode_wire_names() {
    assert_eq!(LibraryKind::DllLibrary.as_str(), "dll-library");
    assert_eq!(LibraryKind::SourceLibrary.as_str(), "source-library");
    assert_eq!(LibraryKind::UrlLibrary.as_str(), "url-library");

    assert_eq!(BuildMode::Dll.as_str(), "dll");
    assert_eq!(BuildMode::CompileIn.as_str(), "compile-in");
    assert_eq!(BuildMode::Dual.as_str(), "dual");
}

#[test]
fn parse_pure_dll_manifest_succeeds() {
    let text = r#"
library "pure-helper" version="0.1.0" {
    kind "dll-library"
    build-mode "dll"
    hash "blake3:b82test"
    license "MIT"
}
"#;
    let manifest = LibraryManifest::parse(text).unwrap();
    assert_eq!(manifest.name, "pure-helper");
    assert_eq!(manifest.version, "0.1.0");
    assert_eq!(manifest.kind, LibraryKind::DllLibrary);
    assert_eq!(manifest.build_mode, BuildMode::Dll);
    assert!(manifest.is_pure());
    assert!(manifest.is_structurally_pure(&PROVIDER_REGISTRY));
    assert!(manifest.requirement_names().is_empty());
}

#[test]
fn parse_rejects_mismatched_kind_and_build_mode() {
    let text = r#"
library "bad-mode" version="0.1.0" {
    kind "dll-library"
    build-mode "compile-in"
    hash "blake3:b82bad"
    license "MIT"
}
"#;
    assert!(LibraryManifest::parse(text).is_err());
}
