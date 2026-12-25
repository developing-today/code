#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_gate::{
    GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_manifest::LibraryManifest;
use id_caps::library_resolution::{
    CheckedSurface, ImportRequest, ImportSource, ManifestRegistry, RegistryEntry, resolve_import,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, ProviderRegistry};

struct MapRegistry {
    manifests: BTreeMap<String, LibraryManifest>,
}

impl ManifestRegistry for MapRegistry {
    fn entry(&self, manifest_hash: &str) -> Option<RegistryEntry<'_>> {
        self.manifests.get(manifest_hash).map(|m| RegistryEntry {
            manifest: m,
            dependencies: &[],
        })
    }
}

#[test]
fn gate_subreason_codes_and_constant_are_stable() {
    assert_eq!(IMPORT_REQUIREMENT_UNMET, "import_requirement_unmet");
    assert_eq!(GateSubreason::NotOnPlatform.as_str(), "not_on_platform");
    assert_eq!(GateSubreason::NotRequested.as_str(), "not_requested");
    assert_eq!(
        GateSubreason::UnknownRequirement.as_str(),
        "unknown_requirement"
    );
    assert_eq!(GateSubreason::VersionMismatch.as_str(), "version_mismatch");
    assert_eq!(
        GateSubreason::DeclarationMismatch.as_str(),
        "declaration_mismatch"
    );
    assert_eq!(
        GateSubreason::UnverifiedProvenance.as_str(),
        "unverified_provenance"
    );
}

#[test]
fn pure_library_passes_import_gate() {
    let manifest = LibraryManifest::parse(
        r#"
library "pure_math" version="1.0.0" {
    kind "source-library"
    build-mode "compile-in"
    hash "blake3:pure1"
    license "MIT"
}
"#,
    )
    .unwrap();
    let mut manifests = BTreeMap::new();
    manifests.insert("blake3:pure1".to_owned(), manifest);
    let reg = MapRegistry { manifests };

    let req = ImportRequest {
        importing_world: "world-a".to_owned(),
        library_name: "pure_math".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "blake3:pure1".to_owned(),
        source: ImportSource::Registry,
    };
    let record = resolve_import(
        &reg,
        &req,
        Some(CheckedSurface {
            platform: "roc-world".to_owned(),
            catalog_version: "1".to_owned(),
        }),
    );
    let inputs = GateInputs {
        discovered_used_certified: true,
        require_checked: false,
        platform_surface: BTreeSet::new(),
        world_requested: BTreeSet::new(),
        discovered_used: BTreeSet::new(),
    };
    let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
    assert!(matches!(verdict.outcome, GateOutcome::Accepted));
    assert!(verdict.diagnostic.is_none());
}

#[test]
fn import_gate_refuses_unrequested_or_unoffered_requirement() {
    let manifest = LibraryManifest::parse(
        r#"
library "clock_lib" version="1.0.0" {
    kind "source-library"
    build-mode "compile-in"
    hash "blake3:clock1"
    license "MIT"
    platform {
        requires "time.now"
    }
}
"#,
    )
    .unwrap();
    let mut manifests = BTreeMap::new();
    manifests.insert("blake3:clock1".to_owned(), manifest);
    let reg = MapRegistry { manifests };

    let req = ImportRequest {
        importing_world: "world-a".to_owned(),
        library_name: "clock_lib".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "blake3:clock1".to_owned(),
        source: ImportSource::Registry,
    };
    let record = resolve_import(&reg, &req, None);
    let inputs = GateInputs {
        discovered_used_certified: true,
        require_checked: false,
        platform_surface: BTreeSet::new(),
        world_requested: BTreeSet::new(),
        discovered_used: BTreeSet::new(),
    };
    let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
    assert!(matches!(verdict.outcome, GateOutcome::Refused(_)));
    let diag = verdict.diagnostic.unwrap();
    assert_eq!(diag.code, IMPORT_REQUIREMENT_UNMET);
}
