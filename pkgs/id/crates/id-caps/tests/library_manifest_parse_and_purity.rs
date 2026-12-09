#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest};
use id_caps::world_caps::PROVIDER_REGISTRY;

const PURE_LIB: &str = r##"
library "math-utils" version="0.2.0" {
    kind "source-library"
    build-mode "compile-in"
    hash "blake3:abc123"
    license "MIT"
}
"##;

const CAP_LIB: &str = r##"
library "greeter" version="1.0.0" {
    kind "source-library"
    build-mode "dual"
    hash "blake3:9f2"
    license "Apache-2.0"
    platform {
        requires "time.now" version=1
        requires "chat.post"
    }
}
"##;

#[test]
fn parses_pure_and_capability_bearing_library_manifests() {
    let pure = LibraryManifest::parse(PURE_LIB).unwrap();
    assert_eq!(pure.name, "math-utils");
    assert_eq!(pure.kind, LibraryKind::SourceLibrary);
    assert_eq!(pure.kind.as_str(), "source-library");
    assert_eq!(pure.build_mode, BuildMode::CompileIn);
    assert_eq!(pure.build_mode.as_str(), "compile-in");
    assert!(pure.is_pure());
    assert!(pure.is_structurally_pure(&PROVIDER_REGISTRY));
    assert!(pure.requirement_names().is_empty());

    let cap = LibraryManifest::parse(CAP_LIB).unwrap();
    assert_eq!(cap.build_mode, BuildMode::Dual);
    assert!(!cap.is_pure());
    let reqs = cap.requirement_names();
    assert!(reqs.contains("time.now"));
    assert!(reqs.contains("chat.post"));
}
