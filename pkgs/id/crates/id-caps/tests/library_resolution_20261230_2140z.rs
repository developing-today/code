//! Integration tests for `id_caps::library_resolution` transitive resolution,
//! pin-conflict detection, cycle handling, and URL digest verification.
//!
//! Refs #5956.

use std::collections::BTreeMap;

use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest, PlatformRequirement};
use id_caps::library_resolution::{
    CheckedSurface, ImportRequest, ImportSource, ManifestRegistry, RegistryEntry,
    ResolutionOutcome, ResolutionRefusal, UrlPinError, resolve_import,
    resolve_import_with_url_bytes,
};

#[derive(Debug, Default)]
struct MapRegistry {
    entries: BTreeMap<String, (LibraryManifest, Vec<String>)>,
}

impl MapRegistry {
    fn insert(&mut self, manifest: LibraryManifest, deps: Vec<String>) {
        self.entries.insert(manifest.hash.clone(), (manifest, deps));
    }
}

impl ManifestRegistry for MapRegistry {
    fn entry(&self, manifest_hash: &str) -> Option<RegistryEntry<'_>> {
        self.entries
            .get(manifest_hash)
            .map(|(manifest, deps)| RegistryEntry {
                manifest,
                dependencies: deps.as_slice(),
            })
    }
}

fn make_manifest(
    name: &str,
    version: &str,
    hash: &str,
    kind: LibraryKind,
    requirements: Vec<PlatformRequirement>,
) -> LibraryManifest {
    LibraryManifest {
        name: name.to_string(),
        version: version.to_string(),
        kind,
        build_mode: BuildMode::Dual,
        hash: hash.to_string(),
        license: "MIT".to_string(),
        requirements,
        subtypes: Vec::new(),
        attachments: Vec::new(),
        migrations: Vec::new(),
        source_url: None,
    }
}

fn req(name: &str, version_pin: Option<u32>) -> PlatformRequirement {
    PlatformRequirement {
        name: name.to_string(),
        version_pin,
    }
}

#[test]
fn url_import_without_bytes_is_declared_only_with_checked_surface() {
    let mut registry = MapRegistry::default();
    let hash = format!("blake3:{}", "a".repeat(64));
    registry.insert(
        make_manifest(
            "roc-http-kit",
            "1.2.0",
            &hash,
            LibraryKind::UrlLibrary,
            vec![req("net.http", Some(1))],
        ),
        Vec::new(),
    );

    let request = ImportRequest {
        importing_world: "world.alpha".to_string(),
        library_name: "roc-http-kit".to_string(),
        library_version: "1.2.0".to_string(),
        manifest_hash: hash.clone(),
        source: ImportSource::Url {
            url: "https://packages.example.org/roc-http-kit.tar".to_string(),
        },
    };
    let surface = CheckedSurface {
        platform: "android".to_string(),
        catalog_version: "2026.12".to_string(),
    };

    let record = resolve_import(&registry, &request, Some(surface.clone()));

    assert!(record.is_resolved());
    assert!(record.refusal().is_none());
    assert!(record.declared_only);
    assert_eq!(record.checked_surface, Some(surface));
    assert_eq!(record.closure_len(), 1);
    assert!(!record.is_pure());
    assert!(record.requires("net.http"));
    assert_eq!(record.pinned_version("net.http"), Some(1));
    assert_eq!(record.manifest_hash, hash);
}

#[test]
fn url_bytes_verification_rejects_non_url_invalid_pin_and_digest_mismatch() {
    let payload = b"roc-library-bundle-v1";
    let digest = blake3::hash(payload).to_hex().to_string();
    let valid_pin = format!("blake3:{digest}");

    let mut registry = MapRegistry::default();
    registry.insert(
        make_manifest(
            "roc-core-ext",
            "0.4.0",
            &valid_pin,
            LibraryKind::UrlLibrary,
            Vec::new(),
        ),
        Vec::new(),
    );

    let non_url_request = ImportRequest {
        importing_world: "world.alpha".to_string(),
        library_name: "roc-core-ext".to_string(),
        library_version: "0.4.0".to_string(),
        manifest_hash: valid_pin.clone(),
        source: ImportSource::Registry,
    };
    assert_eq!(
        resolve_import_with_url_bytes(&registry, &non_url_request, None, payload),
        Err(UrlPinError::NotUrlImport)
    );

    for bad_pin in [
        digest.clone(),
        "blake3:abcd".to_string(),
        format!("blake3:{}", digest.to_ascii_uppercase()),
    ] {
        let bad_pin_request = ImportRequest {
            importing_world: "world.alpha".to_string(),
            library_name: "roc-core-ext".to_string(),
            library_version: "0.4.0".to_string(),
            manifest_hash: bad_pin,
            source: ImportSource::Url {
                url: "https://packages.example.org/roc-core-ext.tar".to_string(),
            },
        };
        assert_eq!(
            resolve_import_with_url_bytes(&registry, &bad_pin_request, None, payload),
            Err(UrlPinError::InvalidPin)
        );
    }

    let mismatch_request = ImportRequest {
        importing_world: "world.alpha".to_string(),
        library_name: "roc-core-ext".to_string(),
        library_version: "0.4.0".to_string(),
        manifest_hash: valid_pin,
        source: ImportSource::Url {
            url: "https://packages.example.org/roc-core-ext.tar".to_string(),
        },
    };
    assert_eq!(
        resolve_import_with_url_bytes(&registry, &mismatch_request, None, b"tampered-bytes"),
        Err(UrlPinError::DigestMismatch)
    );
}

#[test]
fn url_bytes_verification_clears_declared_only_on_matching_blake3_digest() {
    let payload = b"verified-roc-url-archive-payload";
    let digest = blake3::hash(payload).to_hex().to_string();
    let root_hash = format!("blake3:{digest}");
    let dep_hash = format!("blake3:{}", "1".repeat(64));

    let mut registry = MapRegistry::default();
    registry.insert(
        make_manifest(
            "roc-ui-shell",
            "2.0.0",
            &root_hash,
            LibraryKind::UrlLibrary,
            vec![req("ui.render", Some(2))],
        ),
        vec![dep_hash.clone()],
    );
    registry.insert(
        make_manifest(
            "roc-layout",
            "1.0.0",
            &dep_hash,
            LibraryKind::SourceLibrary,
            vec![req("clock.monotonic", None)],
        ),
        Vec::new(),
    );

    let request = ImportRequest {
        importing_world: "world.super".to_string(),
        library_name: "roc-ui-shell".to_string(),
        library_version: "2.0.0".to_string(),
        manifest_hash: root_hash,
        source: ImportSource::Url {
            url: "https://packages.example.org/roc-ui-shell.tar".to_string(),
        },
    };

    let result = resolve_import_with_url_bytes(&registry, &request, None, payload);
    assert!(result.is_ok());
    if let Ok(record) = result {
        assert!(record.is_resolved());
        assert!(!record.declared_only);
        assert_eq!(record.closure_len(), 2);
        assert!(record.requires("ui.render"));
        assert!(record.requires("clock.monotonic"));
        assert_eq!(record.pinned_version("ui.render"), Some(2));
        assert_eq!(record.pinned_version("clock.monotonic"), None);
    }
}

#[test]
fn diamond_dependency_deduplicates_closure_and_merges_pinned_and_unpinned_requirements() {
    let root_h = "h-root";
    let left_h = "h-left";
    let right_h = "h-right";
    let leaf_h = "h-leaf";

    let mut registry = MapRegistry::default();
    registry.insert(
        make_manifest(
            "app-root",
            "1.0.0",
            root_h,
            LibraryKind::SourceLibrary,
            Vec::new(),
        ),
        vec![left_h.to_string(), right_h.to_string()],
    );
    registry.insert(
        make_manifest(
            "dep-left",
            "1.0.0",
            left_h,
            LibraryKind::SourceLibrary,
            vec![req("net.http", None)],
        ),
        vec![leaf_h.to_string()],
    );
    registry.insert(
        make_manifest(
            "dep-right",
            "1.0.0",
            right_h,
            LibraryKind::DllLibrary,
            vec![req("net.http", Some(2))],
        ),
        vec![leaf_h.to_string()],
    );
    registry.insert(
        make_manifest(
            "dep-leaf",
            "1.0.0",
            leaf_h,
            LibraryKind::SourceLibrary,
            vec![req("kv.store", Some(1))],
        ),
        Vec::new(),
    );

    let request = ImportRequest {
        importing_world: "world.desktop".to_string(),
        library_name: "app-root".to_string(),
        library_version: "1.0.0".to_string(),
        manifest_hash: root_h.to_string(),
        source: ImportSource::Upload,
    };

    let record = resolve_import(&registry, &request, None);
    assert!(record.is_resolved());
    assert!(!record.declared_only);
    assert_eq!(record.closure_len(), 4);
    assert!(!record.is_pure());
    assert!(record.requires("net.http"));
    assert!(record.requires("kv.store"));
    assert_eq!(record.pinned_version("net.http"), Some(2));
    assert_eq!(record.pinned_version("kv.store"), Some(1));
}

#[test]
fn transitive_pin_conflict_refuses_with_sorted_conflicting_pins() {
    let mut registry = MapRegistry::default();
    registry.insert(
        make_manifest(
            "root",
            "1.0.0",
            "h-root",
            LibraryKind::SourceLibrary,
            Vec::new(),
        ),
        vec!["h-a".to_string(), "h-b".to_string()],
    );
    registry.insert(
        make_manifest(
            "lib-a",
            "1.0.0",
            "h-a",
            LibraryKind::SourceLibrary,
            vec![req("storage.blob", Some(3))],
        ),
        Vec::new(),
    );
    registry.insert(
        make_manifest(
            "lib-b",
            "1.0.0",
            "h-b",
            LibraryKind::SourceLibrary,
            vec![req("storage.blob", Some(1))],
        ),
        Vec::new(),
    );

    let request = ImportRequest {
        importing_world: "world.web".to_string(),
        library_name: "root".to_string(),
        library_version: "1.0.0".to_string(),
        manifest_hash: "h-root".to_string(),
        source: ImportSource::Registry,
    };

    let record = resolve_import(&registry, &request, None);
    assert!(!record.is_resolved());
    assert_eq!(
        record.outcome,
        ResolutionOutcome::Refused(ResolutionRefusal::PinConflict {
            name: "storage.blob".to_string(),
            pins: vec![1, 3],
        })
    );
}

#[test]
fn cyclic_unknown_and_pure_graphs_behave_deterministically() {
    let mut registry = MapRegistry::default();
    registry.insert(
        make_manifest(
            "cyc-a",
            "1.0.0",
            "h-ca",
            LibraryKind::SourceLibrary,
            Vec::new(),
        ),
        vec!["h-cb".to_string()],
    );
    registry.insert(
        make_manifest(
            "cyc-b",
            "1.0.0",
            "h-cb",
            LibraryKind::SourceLibrary,
            Vec::new(),
        ),
        vec!["h-cc".to_string()],
    );
    registry.insert(
        make_manifest(
            "cyc-c",
            "1.0.0",
            "h-cc",
            LibraryKind::SourceLibrary,
            Vec::new(),
        ),
        vec!["h-ca".to_string()],
    );
    registry.insert(
        make_manifest(
            "dangling",
            "1.0.0",
            "h-dangling",
            LibraryKind::SourceLibrary,
            Vec::new(),
        ),
        vec!["h-missing".to_string()],
    );
    registry.insert(
        make_manifest(
            "pure-math",
            "1.0.0",
            "h-pure",
            LibraryKind::SourceLibrary,
            Vec::new(),
        ),
        Vec::new(),
    );

    let cycle_req = ImportRequest {
        importing_world: "world.cli".to_string(),
        library_name: "cyc-a".to_string(),
        library_version: "1.0.0".to_string(),
        manifest_hash: "h-ca".to_string(),
        source: ImportSource::Registry,
    };
    let cycle_rec = resolve_import(&registry, &cycle_req, None);
    assert!(!cycle_rec.is_resolved());
    match cycle_rec.refusal() {
        Some(ResolutionRefusal::Cycle { cycle }) => {
            assert!(!cycle.is_empty());
        }
        other => assert!(false, "expected Cycle refusal, got {other:?}"),
    }

    let missing_req = ImportRequest {
        importing_world: "world.cli".to_string(),
        library_name: "dangling".to_string(),
        library_version: "1.0.0".to_string(),
        manifest_hash: "h-dangling".to_string(),
        source: ImportSource::Registry,
    };
    let missing_rec = resolve_import(&registry, &missing_req, None);
    assert_eq!(
        missing_rec.refusal(),
        Some(&ResolutionRefusal::UnknownManifest {
            hash: "h-missing".to_string(),
        })
    );

    let pure_req = ImportRequest {
        importing_world: "world.cli".to_string(),
        library_name: "pure-math".to_string(),
        library_version: "1.0.0".to_string(),
        manifest_hash: "h-pure".to_string(),
        source: ImportSource::Registry,
    };
    let pure_rec = resolve_import(&registry, &pure_req, None);
    assert!(pure_rec.is_resolved());
    assert!(pure_rec.is_pure());
    assert_eq!(pure_rec.closure_len(), 1);
}
