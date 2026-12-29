#![allow(missing_docs)]

use std::collections::BTreeMap;

use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest, PlatformRequirement};
use id_caps::library_resolution::{
    CheckedSurface, ImportRequest, ImportSource, ManifestRegistry, RegistryEntry,
    ResolutionOutcome, ResolutionRefusal, UrlPinError, resolve_import,
    resolve_import_with_url_bytes,
};

struct MapRegistry {
    manifests: BTreeMap<String, (LibraryManifest, Vec<String>)>,
}

impl MapRegistry {
    fn new() -> Self {
        Self {
            manifests: BTreeMap::new(),
        }
    }

    fn insert(&mut self, hash: &str, name: &str, reqs: Vec<(&str, Option<u32>)>, deps: Vec<&str>) {
        let manifest = LibraryManifest {
            name: name.to_owned(),
            version: "1.0.0".to_owned(),
            kind: LibraryKind::SourceLibrary,
            build_mode: BuildMode::CompileIn,
            hash: hash.to_owned(),
            license: "MIT".to_owned(),
            requirements: reqs
                .into_iter()
                .map(|(req_name, version_pin)| PlatformRequirement {
                    name: req_name.to_owned(),
                    version_pin,
                })
                .collect(),
            subtypes: Vec::new(),
            attachments: Vec::new(),
            migrations: Vec::new(),
            source_url: None,
        };
        let dep_vec = deps.into_iter().map(str::to_owned).collect();
        self.manifests.insert(hash.to_owned(), (manifest, dep_vec));
    }
}

impl ManifestRegistry for MapRegistry {
    fn entry(&self, manifest_hash: &str) -> Option<RegistryEntry<'_>> {
        self.manifests
            .get(manifest_hash)
            .map(|(manifest, deps)| RegistryEntry {
                manifest,
                dependencies: deps.as_slice(),
            })
    }
}

fn req(hash: &str, name: &str, source: ImportSource) -> ImportRequest {
    ImportRequest {
        importing_world: "world-alpha".to_owned(),
        library_name: name.to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: hash.to_owned(),
        source,
    }
}

#[test]
fn resolves_transitive_closure_and_merges_unpinned_into_pinned() {
    let mut reg = MapRegistry::new();
    reg.insert(
        "h-root",
        "root-lib",
        vec![("fs.read", None)],
        vec!["h-leaf"],
    );
    reg.insert(
        "h-leaf",
        "leaf-lib",
        vec![("fs.read", Some(2)), ("clock.now", Some(1))],
        vec![],
    );

    let surface = CheckedSurface {
        platform: "roc/desktop".to_owned(),
        catalog_version: "2026.1".to_owned(),
    };
    let record = resolve_import(
        &reg,
        &req("h-root", "root-lib", ImportSource::Registry),
        Some(surface.clone()),
    );
    assert!(record.is_resolved());
    assert!(record.refusal().is_none());
    assert!(!record.declared_only);
    assert!(!record.is_pure());
    assert_eq!(record.closure_len(), 2);
    assert_eq!(record.checked_surface, Some(surface));
    assert!(record.requires("fs.read"));
    assert!(record.requires("clock.now"));
    assert_eq!(record.pinned_version("fs.read"), Some(2));
    assert_eq!(record.pinned_version("clock.now"), Some(1));
}

#[test]
fn refuses_cycles_unknown_manifests_and_pin_conflicts() {
    // Cycle refusal names the repeated manifest at start and end.
    let mut cycle_reg = MapRegistry::new();
    cycle_reg.insert("h-a", "lib-a", vec![], vec!["h-b"]);
    cycle_reg.insert("h-b", "lib-b", vec![], vec!["h-a"]);
    let cyc = resolve_import(
        &cycle_reg,
        &req("h-a", "lib-a", ImportSource::Registry),
        None,
    );
    assert!(!cyc.is_resolved());
    assert!(cyc.transitive_requirements.is_empty());
    assert!(matches!(
        cyc.refusal(),
        Some(ResolutionRefusal::Cycle { cycle }) if cycle.len() >= 3 && cycle.first() == cycle.last()
    ));

    // Unknown manifest refusal.
    let mut missing_reg = MapRegistry::new();
    missing_reg.insert("h-root", "root", vec![], vec!["h-missing"]);
    let miss = resolve_import(
        &missing_reg,
        &req("h-root", "root", ImportSource::Upload),
        None,
    );
    assert_eq!(
        miss.outcome,
        ResolutionOutcome::Refused(ResolutionRefusal::UnknownManifest {
            hash: "h-missing".to_owned(),
        })
    );

    // Pin conflict refusal lists distinct pins ascending.
    let mut conflict_reg = MapRegistry::new();
    conflict_reg.insert("h-top", "top", vec![("net.fetch", Some(3))], vec!["h-dep"]);
    conflict_reg.insert("h-dep", "dep", vec![("net.fetch", Some(1))], vec![]);
    let conf = resolve_import(
        &conflict_reg,
        &req("h-top", "top", ImportSource::Registry),
        None,
    );
    assert_eq!(
        conf.outcome,
        ResolutionOutcome::Refused(ResolutionRefusal::PinConflict {
            name: "net.fetch".to_owned(),
            pins: vec![1, 3],
        })
    );
}

#[test]
fn url_import_pin_verification_checks_source_format_and_digest() {
    let mut reg = MapRegistry::new();
    let zero_pin = format!("blake3:{}", "0".repeat(64));
    reg.insert(&zero_pin, "url-lib", vec![], vec![]);

    // Plain resolve_import marks URL imports as declared_only.
    let url_req = req(
        &zero_pin,
        "url-lib",
        ImportSource::Url {
            url: "https://example.invalid/lib.tar".to_owned(),
        },
    );
    let declared = resolve_import(&reg, &url_req, None);
    assert!(declared.is_resolved());
    assert!(declared.declared_only);
    assert!(declared.is_pure());

    // Non-URL import rejected by resolve_import_with_url_bytes.
    let non_url = req(&zero_pin, "url-lib", ImportSource::Registry);
    assert_eq!(
        resolve_import_with_url_bytes(&reg, &non_url, None, b"bytes"),
        Err(UrlPinError::NotUrlImport)
    );

    // Malformed pin rejected.
    let bad_pin = req(
        "sha256:abcd",
        "url-lib",
        ImportSource::Url {
            url: "https://example.invalid/lib.tar".to_owned(),
        },
    );
    assert_eq!(
        resolve_import_with_url_bytes(&reg, &bad_pin, None, b"bytes"),
        Err(UrlPinError::InvalidPin)
    );

    // Wrong bytes rejected with DigestMismatch.
    assert_eq!(
        resolve_import_with_url_bytes(&reg, &url_req, None, b"definitely-not-zero-hash"),
        Err(UrlPinError::DigestMismatch)
    );
}
