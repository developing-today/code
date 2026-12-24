#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest};

const VALID_KDL: &str = r##"
library "math-utils" version="1.2.0" {
    kind "source-library"
    build-mode "compile-in"
    hash "blake3:1234"
    license "MIT"
    platform {
        requires "time.now" version=1
    }
}
"##;

const PURE_KDL: &str = r##"
library "pure-lib" version="0.1.0" {
    kind "source-library"
    build-mode "dual"
    hash "blake3:5678"
    license "Apache-2.0"
}
"##;

#[test]
fn parses_valid_kdl_manifest_and_extracts_requirements() {
    let manifest = LibraryManifest::parse(VALID_KDL).unwrap();
    assert_eq!(manifest.name, "math-utils");
    assert_eq!(manifest.version, "1.2.0");
    assert_eq!(manifest.kind, LibraryKind::SourceLibrary);
    assert_eq!(manifest.build_mode, BuildMode::CompileIn);
    assert_eq!(manifest.requirement_names(), BTreeSet::from(["time.now"]));
    assert_eq!(manifest.requirements[0].version_pin, Some(1));
    assert!(!manifest.is_pure());
}

#[test]
fn manifest_without_requirements_reports_pure() {
    let manifest = LibraryManifest::parse(PURE_KDL).unwrap();
    assert!(manifest.is_pure());
    assert_eq!(manifest.build_mode.as_str(), "dual");
    assert_eq!(manifest.kind.as_str(), "source-library");
}

#[test]
fn rejects_missing_library_root_or_version() {
    assert!(LibraryManifest::parse("other \"x\" version=\"1.0.0\" {}").is_err());
    assert!(LibraryManifest::parse("library \"x\" { kind \"source-library\" }").is_err());
}
