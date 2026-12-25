#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest, PlatformRequirement};
use id_caps::library_resolution::{
    ImportRequest, ImportSource, ManifestRegistry, RegistryEntry, ResolutionOutcome,
    ResolutionRefusal, resolve_import,
};

struct MapRegistry {
    entries: BTreeMap<String, (LibraryManifest, Vec<String>)>,
}

impl ManifestRegistry for MapRegistry {
    fn entry(&self, manifest_hash: &str) -> Option<RegistryEntry<'_>> {
        self.entries
            .get(manifest_hash)
            .map(|(m, deps)| RegistryEntry {
                manifest: m,
                dependencies: deps.as_slice(),
            })
    }
}

fn manifest(name: &str, hash: &str, reqs: Vec<PlatformRequirement>) -> LibraryManifest {
    LibraryManifest {
        name: name.to_owned(),
        version: "1.0.0".to_owned(),
        kind: LibraryKind::SourceLibrary,
        build_mode: BuildMode::CompileIn,
        hash: hash.to_owned(),
        license: "MIT".to_owned(),
        requirements: reqs,
        subtypes: Vec::new(),
        attachments: Vec::new(),
        migrations: Vec::new(),
        source_url: None,
    }
}

fn req(hash: &str) -> ImportRequest {
    ImportRequest {
        importing_world: "world-r".to_owned(),
        library_name: "root".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: hash.to_owned(),
        source: ImportSource::Registry,
    }
}

#[test]
fn resolves_transitive_dependency_closure_and_requirements() {
    let mut entries = BTreeMap::new();
    entries.insert(
        "h-root".to_owned(),
        (
            manifest("root", "h-root", Vec::new()),
            vec!["h-leaf".to_owned()],
        ),
    );
    entries.insert(
        "h-leaf".to_owned(),
        (
            manifest(
                "leaf",
                "h-leaf",
                vec![PlatformRequirement {
                    name: "clock.now".to_owned(),
                    version_pin: Some(1),
                }],
            ),
            Vec::new(),
        ),
    );
    let reg = MapRegistry { entries };
    let rec = resolve_import(&reg, &req("h-root"), None);
    assert_eq!(rec.outcome, ResolutionOutcome::Resolved);
    assert_eq!(rec.closure.len(), 2);
    assert_eq!(rec.transitive_requirements.len(), 1);
    assert_eq!(rec.transitive_requirements[0].name, "clock.now");
}

#[test]
fn refuses_dependency_cycle() {
    let mut entries = BTreeMap::new();
    entries.insert(
        "h-a".to_owned(),
        (manifest("a", "h-a", Vec::new()), vec!["h-b".to_owned()]),
    );
    entries.insert(
        "h-b".to_owned(),
        (manifest("b", "h-b", Vec::new()), vec!["h-a".to_owned()]),
    );
    let reg = MapRegistry { entries };
    let rec = resolve_import(&reg, &req("h-a"), None);
    assert!(matches!(
        rec.outcome,
        ResolutionOutcome::Refused(ResolutionRefusal::Cycle { .. })
    ));
}

#[test]
fn refuses_missing_manifest_hash() {
    let reg = MapRegistry {
        entries: BTreeMap::new(),
    };
    let rec = resolve_import(&reg, &req("h-missing"), None);
    assert!(matches!(
        rec.outcome,
        ResolutionOutcome::Refused(ResolutionRefusal::UnknownManifest { .. })
    ));
}
