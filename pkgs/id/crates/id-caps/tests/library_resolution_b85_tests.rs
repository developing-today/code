#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_caps::library_manifest::LibraryManifest;
use id_caps::library_resolution::{
    ImportRequest, ImportSource, ManifestRegistry, RegistryEntry, ResolutionOutcome,
    ResolutionRefusal, resolve_import,
};

struct MapRegistry {
    manifests: BTreeMap<String, (LibraryManifest, Vec<String>)>,
}

impl ManifestRegistry for MapRegistry {
    fn entry(&self, manifest_hash: &str) -> Option<RegistryEntry<'_>> {
        self.manifests.get(manifest_hash).map(|(m, deps)| RegistryEntry {
            manifest: m,
            dependencies: deps.as_slice(),
        })
    }
}

fn pure_manifest(name: &str, hash: &str) -> LibraryManifest {
    let text = format!(
        "library \"{name}\" version=\"1.0.0\" {{\n    kind \"dll-library\"\n    build-mode \"dll\"\n    hash \"{hash}\"\n    license \"MIT\"\n}}\n"
    );
    LibraryManifest::parse(&text).unwrap()
}

#[test]
fn resolves_acyclic_dependency_closure() {
    let mut manifests = BTreeMap::new();
    manifests.insert(
        "h-root".to_owned(),
        (pure_manifest("root", "h-root"), vec!["h-leaf".to_owned()]),
    );
    manifests.insert("h-leaf".to_owned(), (pure_manifest("leaf", "h-leaf"), Vec::new()));
    let reg = MapRegistry { manifests };

    let req = ImportRequest {
        importing_world: "w1".to_owned(),
        library_name: "root".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "h-root".to_owned(),
        source: ImportSource::Registry,
        url_bytes_verified: true,
    };
    let rec = resolve_import(&reg, &req, None);
    assert_eq!(rec.outcome, ResolutionOutcome::Resolved);
    assert_eq!(rec.closure.len(), 2);
}

#[test]
fn refuses_unknown_manifest_hash() {
    let reg = MapRegistry {
        manifests: BTreeMap::new(),
    };
    let req = ImportRequest {
        importing_world: "w1".to_owned(),
        library_name: "missing".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "h-missing".to_owned(),
        source: ImportSource::Registry,
        url_bytes_verified: true,
    };
    let rec = resolve_import(&reg, &req, None);
    assert_eq!(
        rec.outcome,
        ResolutionOutcome::Refused(ResolutionRefusal::UnknownManifest {
            hash: "h-missing".to_owned(),
        })
    );
}

#[test]
fn refuses_cyclic_dependency_graph() {
    let mut manifests = BTreeMap::new();
    manifests.insert(
        "h-a".to_owned(),
        (pure_manifest("a", "h-a"), vec!["h-b".to_owned()]),
    );
    manifests.insert(
        "h-b".to_owned(),
        (pure_manifest("b", "h-b"), vec!["h-a".to_owned()]),
    );
    let reg = MapRegistry { manifests };

    let req = ImportRequest {
        importing_world: "w1".to_owned(),
        library_name: "a".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "h-a".to_owned(),
        source: ImportSource::Registry,
        url_bytes_verified: true,
    };
    let rec = resolve_import(&reg, &req, None);
    assert!(matches!(
        rec.outcome,
        ResolutionOutcome::Refused(ResolutionRefusal::Cycle { .. })
    ));
}
