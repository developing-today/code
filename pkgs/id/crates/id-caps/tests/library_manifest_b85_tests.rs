#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest};

#[test]
fn parses_manifest_with_platform_requirements_and_version_pin() {
    let text = r##"
library "greeter" version="1.0.0" {
    kind "source-library"
    build-mode "compile-in"
    hash "blake3:9f2"
    license "MIT"
    platform {
        requires "records.read"
        requires "time.now" version=1
    }
}
"##;
    let manifest = LibraryManifest::parse(text).expect("valid manifest");
    assert_eq!(manifest.name, "greeter");
    assert_eq!(manifest.version, "1.0.0");
    assert_eq!(manifest.kind, LibraryKind::SourceLibrary);
    assert_eq!(manifest.build_mode, BuildMode::CompileIn);
    assert!(!manifest.is_pure());
    assert_eq!(
        manifest.requirement_names(),
        BTreeSet::from(["records.read", "time.now"])
    );
}

#[test]
fn absent_platform_block_parses_as_pure_library() {
    let text = r##"
library "pure-math" version="0.2.0" {
    kind "dll-library"
    build-mode "dll"
    hash "blake3:abc"
    license "Apache-2.0"
}
"##;
    let manifest = LibraryManifest::parse(text).expect("pure manifest");
    assert!(manifest.is_pure());
    assert!(manifest.requirement_names().is_empty());
    assert_eq!(manifest.kind.as_str(), "dll-library");
    assert_eq!(manifest.build_mode.as_str(), "dll");
}

#[test]
fn malformed_manifest_text_is_rejected() {
    assert!(LibraryManifest::parse("not a valid library manifest").is_err());
    assert!(LibraryManifest::parse("").is_err());
}
