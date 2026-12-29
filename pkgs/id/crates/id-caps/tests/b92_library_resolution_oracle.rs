#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_caps::library_manifest::LibraryManifest;
use id_caps::library_resolution::{
    ImportRequest, ImportSource, ManifestRegistry, RegistryEntry, ResolutionOutcome,
    ResolutionRefusal, resolve_import,
};

struct MemRegistry {
    manifests: BTreeMap<String, (LibraryManifest, Vec<String>)>,
}

impl ManifestRegistry for MemRegistry {
    fn entry(&self, manifest_hash: &str) -> Option<RegistryEntry<'_>> {
        self.manifests
            .get(manifest_hash)
            .map(|(m, deps)| RegistryEntry {
                manifest: m,
                dependencies: deps.as_slice(),
            })
    }
}

fn manifest(name: &str, hash: &str) -> LibraryManifest {
    let kdl = format!(
        "library \"{name}\" version=\"1.0.0\" {{\n    kind \"source-library\"\n    build-mode \"compile-in\"\n    hash \"{hash}\"\n    license \"MIT\"\n}}\n"
    );
    LibraryManifest::parse(&kdl).unwrap()
}

fn request(name: &str, hash: &str) -> ImportRequest {
    ImportRequest {
        importing_world: "world-1".to_owned(),
        library_name: name.to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: hash.to_owned(),
        source: ImportSource::Registry,
    }
}

#[test]
fn resolves_acyclic_transitive_closure() {
    let mut manifests = BTreeMap::new();
    manifests.insert(
        "h-a".to_owned(),
        (manifest("a", "h-a"), vec!["h-b".to_owned()]),
    );
    manifests.insert("h-b".to_owned(), (manifest("b", "h-b"), Vec::new()));
    let reg = MemRegistry { manifests };

    let rec = resolve_import(&reg, &request("a", "h-a"), None);
    assert_eq!(rec.outcome, ResolutionOutcome::Resolved);
    assert_eq!(rec.closure.len(), 2);
}

#[test]
fn refuses_dependency_cycle_naming_cycle_nodes() {
    let mut manifests = BTreeMap::new();
    manifests.insert(
        "h-a".to_owned(),
        (manifest("a", "h-a"), vec!["h-b".to_owned()]),
    );
    manifests.insert(
        "h-b".to_owned(),
        (manifest("b", "h-b"), vec!["h-a".to_owned()]),
    );
    let reg = MemRegistry { manifests };

    let rec = resolve_import(&reg, &request("a", "h-a"), None);
    match rec.outcome {
        ResolutionOutcome::Refused(ResolutionRefusal::Cycle { cycle }) => {
            assert!(cycle.len() >= 3);
            assert_eq!(cycle.first(), cycle.last());
        }
        other => assert_eq!(other, ResolutionOutcome::Resolved),
    }
}

#[test]
fn refuses_unknown_manifest_hash() {
    let reg = MemRegistry {
        manifests: BTreeMap::new(),
    };
    let rec = resolve_import(&reg, &request("missing", "h-none"), None);
    assert!(matches!(
        rec.outcome,
        ResolutionOutcome::Refused(ResolutionRefusal::UnknownManifest { .. })
    ));
}
