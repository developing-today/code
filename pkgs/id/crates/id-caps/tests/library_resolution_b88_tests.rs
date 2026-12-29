#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_caps::library_manifest::LibraryManifest;
use id_caps::library_resolution::{
    ImportRequest, ImportSource, ManifestRegistry, RegistryEntry, ResolutionOutcome,
    ResolutionRefusal, resolve_import,
};

struct TestRegistry {
    entries: BTreeMap<String, (LibraryManifest, Vec<String>)>,
}

impl ManifestRegistry for TestRegistry {
    fn entry(&self, manifest_hash: &str) -> Option<RegistryEntry<'_>> {
        self.entries
            .get(manifest_hash)
            .map(|(m, deps)| RegistryEntry {
                manifest: m,
                dependencies: deps.as_slice(),
            })
    }
}

fn sample_manifest(name: &str, hash: &str) -> LibraryManifest {
    let text = format!(
        r#"
library "{name}" version="1.0.0" {{
    kind "source-library"
    build-mode "compile-in"
    hash "{hash}"
    license "MIT"
}}
"#
    );
    LibraryManifest::parse(&text).unwrap()
}

#[test]
fn resolves_acyclic_two_node_closure() {
    let mut entries = BTreeMap::new();
    entries.insert(
        "blake3:root".to_owned(),
        (
            sample_manifest("root", "blake3:root"),
            vec!["blake3:leaf".to_owned()],
        ),
    );
    entries.insert(
        "blake3:leaf".to_owned(),
        (sample_manifest("leaf", "blake3:leaf"), vec![]),
    );
    let reg = TestRegistry { entries };
    let req = ImportRequest {
        importing_world: "world-1".to_owned(),
        library_name: "root".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "blake3:root".to_owned(),
        source: ImportSource::Registry,
    };

    let record = resolve_import(&reg, &req, None);
    assert!(matches!(record.outcome, ResolutionOutcome::Resolved));
}

#[test]
fn refuses_unknown_manifest_hash() {
    let reg = TestRegistry {
        entries: BTreeMap::new(),
    };
    let req = ImportRequest {
        importing_world: "world-1".to_owned(),
        library_name: "missing".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "blake3:does-not-exist".to_owned(),
        source: ImportSource::Upload,
    };
    let record = resolve_import(&reg, &req, None);
    assert!(matches!(
        record.outcome,
        ResolutionOutcome::Refused(ResolutionRefusal::UnknownManifest { .. })
    ));
}

#[test]
fn refuses_dependency_cycle_and_names_cycle_members() {
    let mut entries = BTreeMap::new();
    entries.insert(
        "blake3:a".to_owned(),
        (
            sample_manifest("a", "blake3:a"),
            vec!["blake3:b".to_owned()],
        ),
    );
    entries.insert(
        "blake3:b".to_owned(),
        (
            sample_manifest("b", "blake3:b"),
            vec!["blake3:a".to_owned()],
        ),
    );
    let reg = TestRegistry { entries };
    let req = ImportRequest {
        importing_world: "world-1".to_owned(),
        library_name: "a".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "blake3:a".to_owned(),
        source: ImportSource::Url {
            url: "https://example.invalid/a".to_owned(),
        },
    };
    let record = resolve_import(&reg, &req, None);
    match record.outcome {
        ResolutionOutcome::Refused(ResolutionRefusal::Cycle { cycle }) => {
            assert!(cycle.len() >= 3);
            assert_eq!(cycle.first(), cycle.last());
        }
        other => assert_eq!(format!("{other:?}"), "expected Cycle refusal"),
    }
}
