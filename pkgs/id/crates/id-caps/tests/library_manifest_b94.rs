#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::library_manifest::{
    BuildMode, LibraryKind, LibraryManifest, PlatformRequirement,
};
use id_caps::world_caps::ProviderRegistry;

fn sample_manifest(reqs: Vec<PlatformRequirement>) -> LibraryManifest {
    LibraryManifest {
        name: "pure-utils".to_owned(),
        version: "0.1.0".to_owned(),
        kind: LibraryKind::SourceLibrary,
        build_mode: BuildMode::CompileIn,
        hash: "sha256:abc123".to_owned(),
        license: "MIT".to_owned(),
        requirements: reqs,
        subtypes: Vec::new(),
        attachments: Vec::new(),
        migrations: Vec::new(),
        source_url: None,
    }
}

#[test]
fn library_kind_and_build_mode_expose_distinct_labels() {
    let kinds = BTreeSet::from([
        LibraryKind::DllLibrary.as_str(),
        LibraryKind::SourceLibrary.as_str(),
        LibraryKind::UrlLibrary.as_str(),
    ]);
    assert_eq!(kinds.len(), 3);

    let modes = BTreeSet::from([
        BuildMode::Dll.as_str(),
        BuildMode::CompileIn.as_str(),
        BuildMode::Dual.as_str(),
    ]);
    assert_eq!(modes.len(), 3);
}

#[test]
fn pure_manifest_reports_pure_and_structurally_pure() {
    let catalog = &id_caps::world_caps::PROVIDER_REGISTRY;
    let pure = sample_manifest(Vec::new());
    assert!(pure.is_pure());
    assert!(pure.is_structurally_pure(catalog));
    assert!(pure.requirement_names().is_empty());

    let impure = sample_manifest(vec![PlatformRequirement {
        name: "http.fetch".to_owned(),
        version_pin: Some(1),
    }]);
    assert!(!impure.is_pure());
    assert_eq!(impure.requirement_names(), BTreeSet::from(["http.fetch"]));
}

#[test]
fn parse_rejects_empty_and_malformed_manifest_text() {
    assert!(LibraryManifest::parse("").is_err());
    assert!(LibraryManifest::parse("not { valid } manifest").is_err());
}
