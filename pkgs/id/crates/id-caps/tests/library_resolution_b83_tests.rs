#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::library_resolution::{
    CheckedSurface, ImportRequest, ImportSource, ManifestRegistry, RegistryEntry,
    ResolutionOutcome, ResolutionRefusal, resolve_import,
};

struct EmptyRegistry;

impl ManifestRegistry for EmptyRegistry {
    fn get(&self, _manifest_hash: &str) -> Option<RegistryEntry<'_>> {
        None
    }
}

#[test]
fn resolve_import_refuses_unknown_manifest_deterministically() {
    let req = ImportRequest {
        importing_world: "world-alpha".to_owned(),
        library_name: "math-lib".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "deadbeef".to_owned(),
        source: ImportSource::Registry,
        url_bytes_verified: false,
    };
    let record = resolve_import(&EmptyRegistry, &req, None);
    assert_eq!(record.importing_world, "world-alpha");
    assert_eq!(record.library_name, "math-lib");
    assert_eq!(
        record.outcome,
        ResolutionOutcome::Refused(ResolutionRefusal::UnknownManifest {
            hash: "deadbeef".to_owned(),
        })
    );
}

#[test]
fn resolve_import_marks_unverified_url_import_as_declared_only() {
    let req = ImportRequest {
        importing_world: "world-beta".to_owned(),
        library_name: "remote-lib".to_owned(),
        library_version: "0.2.0".to_owned(),
        manifest_hash: "cafebabe".to_owned(),
        source: ImportSource::Url {
            url: "https://example.invalid/lib.roc".to_owned(),
        },
        url_bytes_verified: false,
    };
    let surface = CheckedSurface {
        platform: "id-host".to_owned(),
        catalog_version: "1.0".to_owned(),
    };
    let record = resolve_import(&EmptyRegistry, &req, Some(surface));
    assert!(record.declared_only);
    assert!(matches!(
        record.outcome,
        ResolutionOutcome::Refused(ResolutionRefusal::UnknownManifest { .. })
    ));
}

#[test]
fn resolution_refusal_variants_are_distinct() {
    let cycle = ResolutionRefusal::Cycle {
        cycle: vec!["a".to_owned(), "b".to_owned(), "a".to_owned()],
    };
    let pin = ResolutionRefusal::PinConflict {
        name: "core".to_owned(),
        pins: vec![1, 2],
    };
    assert_ne!(cycle, pin);
    assert_ne!(ResolutionOutcome::Resolved, ResolutionOutcome::Refused(cycle));
}
