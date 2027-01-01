//! Integration tests for `id_caps::library_resolution` (Refs #5956, #10027).

use std::collections::HashMap;

use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest, PlatformRequirement};
use id_caps::library_resolution::{
    CheckedSurface, ClosureEntry, ImportRequest, ImportSource, ManifestRegistry, RegistryEntry,
    ResolutionOutcome, ResolutionRefusal, UrlPinError, resolve_import,
    resolve_import_with_url_bytes,
};

fn make_manifest(name: &str, hash: &str, reqs: &[(&str, Option<u32>)]) -> LibraryManifest {
    LibraryManifest {
        name: name.to_owned(),
        version: "1.0.0".to_owned(),
        kind: LibraryKind::SourceLibrary,
        build_mode: BuildMode::CompileIn,
        hash: hash.to_owned(),
        license: "MIT".to_owned(),
        requirements: reqs
            .iter()
            .map(|(req_name, pin)| PlatformRequirement {
                name: (*req_name).to_owned(),
                version_pin: *pin,
            })
            .collect(),
        subtypes: Vec::new(),
        attachments: Vec::new(),
        migrations: Vec::new(),
        source_url: None,
    }
}

#[derive(Default)]
struct MapRegistry {
    manifests: HashMap<String, LibraryManifest>,
    deps: HashMap<String, Vec<String>>,
}

impl MapRegistry {
    fn insert(&mut self, manifest: LibraryManifest, deps: &[&str]) {
        self.deps.insert(
            manifest.hash.clone(),
            deps.iter().map(|d| (*d).to_owned()).collect(),
        );
        self.manifests.insert(manifest.hash.clone(), manifest);
    }
}

impl ManifestRegistry for MapRegistry {
    fn entry(&self, manifest_hash: &str) -> Option<RegistryEntry<'_>> {
        let manifest = self.manifests.get(manifest_hash)?;
        let dependencies = self.deps.get(manifest_hash).map_or(&[][..], Vec::as_slice);
        Some(RegistryEntry {
            manifest,
            dependencies,
        })
    }
}

fn make_request(hash: &str, source: ImportSource) -> ImportRequest {
    ImportRequest {
        importing_world: "world:roc-core".to_owned(),
        library_name: "root-lib".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: hash.to_owned(),
        source,
    }
}

#[test]
fn pure_closure_resolves_with_zero_requirements() {
    let mut reg = MapRegistry::default();
    reg.insert(make_manifest("root-lib", "h-root", &[]), &["h-leaf"]);
    reg.insert(make_manifest("leaf-lib", "h-leaf", &[]), &[]);

    let surface = CheckedSurface {
        platform: "roc/cli".to_owned(),
        catalog_version: "1".to_owned(),
    };
    let req = make_request("h-root", ImportSource::Registry);
    let rec = resolve_import(&reg, &req, Some(surface.clone()));

    assert!(rec.is_resolved());
    assert!(rec.is_pure());
    assert!(!rec.declared_only);
    assert_eq!(rec.refusal(), None);
    assert_eq!(rec.closure_len(), 2);
    assert_eq!(rec.checked_surface, Some(surface));
    assert_eq!(
        rec.closure,
        vec![
            ClosureEntry {
                name: "root-lib".to_owned(),
                hash: "h-root".to_owned(),
            },
            ClosureEntry {
                name: "leaf-lib".to_owned(),
                hash: "h-leaf".to_owned(),
            },
        ]
    );
}

#[test]
fn diamond_dag_merges_unpinned_and_pinned_requirements_in_sorted_order() {
    let mut reg = MapRegistry::default();
    reg.insert(
        make_manifest("root-lib", "h-root", &[("records.read", None)]),
        &["h-left", "h-right"],
    );
    reg.insert(
        make_manifest("left-lib", "h-left", &[("records.read", Some(2))]),
        &["h-shared"],
    );
    reg.insert(
        make_manifest("right-lib", "h-right", &[("RocCap", Some(1))]),
        &["h-shared"],
    );
    reg.insert(
        make_manifest("shared-lib", "h-shared", &[("clock.now", None)]),
        &[],
    );

    let req = make_request("h-root", ImportSource::Upload);
    let rec = resolve_import(&reg, &req, None);

    assert!(rec.is_resolved());
    assert!(!rec.is_pure());
    assert_eq!(rec.closure_len(), 4);
    assert!(rec.requires("RocCap"));
    assert!(rec.requires("clock.now"));
    assert!(rec.requires("records.read"));
    assert!(!rec.requires("net.http"));
    assert_eq!(rec.pinned_version("RocCap"), Some(1));
    assert_eq!(rec.pinned_version("clock.now"), None);
    assert_eq!(rec.pinned_version("records.read"), Some(2));
    assert_eq!(
        rec.transitive_requirements,
        vec![
            PlatformRequirement {
                name: "RocCap".to_owned(),
                version_pin: Some(1),
            },
            PlatformRequirement {
                name: "clock.now".to_owned(),
                version_pin: None,
            },
            PlatformRequirement {
                name: "records.read".to_owned(),
                version_pin: Some(2),
            },
        ]
    );
}

#[test]
fn cycle_refusal_names_exact_cycle_and_clears_requirements() {
    let mut reg = MapRegistry::default();
    reg.insert(
        make_manifest("alpha", "h-a", &[("records.read", None)]),
        &["h-b"],
    );
    reg.insert(make_manifest("beta", "h-b", &[]), &["h-a"]);

    let req = make_request("h-a", ImportSource::Registry);
    let rec = resolve_import(&reg, &req, None);

    assert!(!rec.is_resolved());
    assert!(!rec.is_pure());
    assert!(rec.transitive_requirements.is_empty());
    assert_eq!(rec.closure_len(), 2);
    assert_eq!(
        rec.outcome,
        ResolutionOutcome::Refused(ResolutionRefusal::Cycle {
            cycle: vec![
                "alpha (h-a)".to_owned(),
                "beta (h-b)".to_owned(),
                "alpha (h-a)".to_owned(),
            ],
        })
    );
}

#[test]
fn unknown_manifest_and_pin_conflict_refusals_are_structured() {
    let mut reg = MapRegistry::default();
    reg.insert(make_manifest("root-lib", "h-root", &[]), &["h-missing"]);

    let missing_rec = resolve_import(&reg, &make_request("h-root", ImportSource::Registry), None);
    assert_eq!(
        missing_rec.refusal(),
        Some(&ResolutionRefusal::UnknownManifest {
            hash: "h-missing".to_owned(),
        })
    );

    let mut conflict_reg = MapRegistry::default();
    conflict_reg.insert(
        make_manifest("root-lib", "h-root", &[("records.read", Some(2))]),
        &["h-dep"],
    );
    conflict_reg.insert(
        make_manifest("dep-lib", "h-dep", &[("records.read", Some(1))]),
        &[],
    );

    let conflict_rec = resolve_import(
        &conflict_reg,
        &make_request("h-root", ImportSource::Registry),
        None,
    );
    assert_eq!(
        conflict_rec.refusal(),
        Some(&ResolutionRefusal::PinConflict {
            name: "records.read".to_owned(),
            pins: vec![1, 2],
        })
    );
    assert!(conflict_rec.transitive_requirements.is_empty());
}

#[test]
fn url_import_pin_verification_clears_declared_only_and_rejects_mismatches() {
    let artifact = b"roc-library-artifact-v1";
    let digest = blake3::hash(artifact).to_hex().to_string();
    let pin = format!("blake3:{digest}");

    let mut reg = MapRegistry::default();
    reg.insert(
        make_manifest("url-lib", &pin, &[("clock.now", Some(1))]),
        &[],
    );

    let url_source = ImportSource::Url {
        url: "https://example.invalid/url-lib-1.0.0.tar".to_owned(),
    };
    let req = make_request(&pin, url_source.clone());

    let declared_rec = resolve_import(&reg, &req, None);
    assert!(declared_rec.is_resolved());
    assert!(declared_rec.declared_only);

    let verified = resolve_import_with_url_bytes(&reg, &req, None, artifact);
    assert!(verified.is_ok());
    if let Ok(rec) = verified {
        assert!(rec.is_resolved());
        assert!(!rec.declared_only);
        assert_eq!(rec.pinned_version("clock.now"), Some(1));
    }

    let non_url = make_request(&pin, ImportSource::Registry);
    assert_eq!(
        resolve_import_with_url_bytes(&reg, &non_url, None, artifact),
        Err(UrlPinError::NotUrlImport)
    );

    let bad_prefix = make_request("sha256:deadbeef", url_source.clone());
    assert_eq!(
        resolve_import_with_url_bytes(&reg, &bad_prefix, None, artifact),
        Err(UrlPinError::InvalidPin)
    );

    let upper_pin = make_request(&format!("blake3:{}", digest.to_uppercase()), url_source);
    assert_eq!(
        resolve_import_with_url_bytes(&reg, &upper_pin, None, artifact),
        Err(UrlPinError::InvalidPin)
    );

    assert_eq!(
        resolve_import_with_url_bytes(&reg, &req, None, b"tampered-bytes"),
        Err(UrlPinError::DigestMismatch)
    );
}
