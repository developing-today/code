#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_caps::library_manifest::LibraryManifest;
use id_caps::library_resolution::{
    CheckedSurface, ImportRequest, ImportSource, ManifestRegistry, RegistryEntry,
    ResolutionOutcome, ResolutionRefusal, resolve_import,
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

fn make_manifest(name: &str, hash: &str) -> LibraryManifest {
    let text = format!(
        r##"
library "{name}" version="1.0.0" {{
    kind "source-library"
    build-mode "compile-in"
    hash "{hash}"
    license "MIT"
    platform {{
        requires "time.now" version=1
    }}
}}
"##
    );
    LibraryManifest::parse(&text).unwrap()
}

#[test]
fn resolve_import_builds_closure_and_detects_missing_or_cycles() {
    let mut manifests = BTreeMap::new();
    manifests.insert(
        "h-root".to_owned(),
        (make_manifest("root", "h-root"), vec!["h-leaf".to_owned()]),
    );
    manifests.insert(
        "h-leaf".to_owned(),
        (make_manifest("leaf", "h-leaf"), Vec::new()),
    );
    let reg = MemRegistry { manifests };

    let req = ImportRequest {
        importing_world: "arena".to_owned(),
        library_name: "root".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "h-root".to_owned(),
        source: ImportSource::Registry,
    };
    let rec = resolve_import(
        &reg,
        &req,
        Some(CheckedSurface {
            platform: "roc-world".to_owned(),
            catalog_version: "1".to_owned(),
        }),
    );
    assert_eq!(rec.outcome, ResolutionOutcome::Resolved);
    assert_eq!(rec.closure.len(), 2);

    let missing_req = ImportRequest {
        manifest_hash: "h-missing".to_owned(),
        ..req.clone()
    };
    let missing_rec = resolve_import(&reg, &missing_req, None);
    assert_eq!(
        missing_rec.outcome,
        ResolutionOutcome::Refused(ResolutionRefusal::UnknownManifest {
            hash: "h-missing".to_owned(),
        })
    );

    let mut cyc = BTreeMap::new();
    cyc.insert(
        "h-a".to_owned(),
        (make_manifest("a", "h-a"), vec!["h-b".to_owned()]),
    );
    cyc.insert(
        "h-b".to_owned(),
        (make_manifest("b", "h-b"), vec!["h-a".to_owned()]),
    );
    let cyc_reg = MemRegistry { manifests: cyc };
    let cyc_req = ImportRequest {
        manifest_hash: "h-a".to_owned(),
        ..req
    };
    let cyc_rec = resolve_import(&cyc_reg, &cyc_req, None);
    assert!(matches!(
        cyc_rec.outcome,
        ResolutionOutcome::Refused(ResolutionRefusal::Cycle { .. })
    ));
}
