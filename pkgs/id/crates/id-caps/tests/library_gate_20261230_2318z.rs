//! Integration tests for `id_caps::library_gate` compile-time import checks,
//! exhaustive excess reporting, provenance gating, and `ImportDiagnostic` formatting.
//!
//! Refs #5956.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_gate::{
    GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_manifest::{
    BuildMode, LibraryKind, LibraryManifest, PlatformRequirement,
};
use id_caps::library_resolution::{
    CheckedSurface, ImportRequest, ImportSource, ManifestRegistry, RegistryEntry,
    ResolutionRefusal, resolve_import,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

#[derive(Debug, Default)]
struct MapRegistry {
    entries: BTreeMap<String, (LibraryManifest, Vec<String>)>,
}

impl MapRegistry {
    fn insert(&mut self, manifest: LibraryManifest, deps: Vec<String>) {
        self.entries
            .insert(manifest.hash.clone(), (manifest, deps));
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

fn str_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

fn make_manifest(name: &str, hash: &str, reqs: Vec<(&str, Option<u32>)>) -> LibraryManifest {
    LibraryManifest {
        name: name.to_string(),
        version: "1.0.0".to_string(),
        kind: LibraryKind::SourceLibrary,
        build_mode: BuildMode::Dual,
        hash: hash.to_string(),
        license: "MIT".to_string(),
        requirements: reqs
            .into_iter()
            .map(|(n, pin)| PlatformRequirement {
                name: n.to_string(),
                version_pin: pin,
            })
            .collect(),
        subtypes: Vec::new(),
        attachments: Vec::new(),
        migrations: Vec::new(),
        source_url: None,
    }
}

#[test]
fn accepted_when_transitive_and_discovered_used_are_subsets_and_certified() {
    let mut reg = MapRegistry::default();
    reg.insert(
        make_manifest("clock-kit", "h-clock", vec![("time.now", None)]),
        Vec::new(),
    );

    let req = ImportRequest {
        importing_world: "world.main".to_string(),
        library_name: "clock-kit".to_string(),
        library_version: "1.0.0".to_string(),
        manifest_hash: "h-clock".to_string(),
        source: ImportSource::Registry,
    };
    let surface = CheckedSurface {
        platform: "desktop".to_string(),
        catalog_version: "v1".to_string(),
    };
    let record = resolve_import(&reg, &req, Some(surface));
    let inputs = GateInputs {
        platform_surface: str_set(&["time.now", "http.fetch"]),
        world_requested: str_set(&["time.now"]),
        discovered_used: str_set(&["time.now"]),
        discovered_used_certified: true,
        require_checked: true,
    };

    let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
    assert_eq!(verdict.outcome, GateOutcome::Accepted);
    assert_eq!(verdict.diagnostic, None);
}

#[test]
fn resolution_refusal_passes_through_without_gate_diagnostic() {
    let reg = MapRegistry::default();
    let req = ImportRequest {
        importing_world: "world.main".to_string(),
        library_name: "missing-lib".to_string(),
        library_version: "0.1.0".to_string(),
        manifest_hash: "h-absent".to_string(),
        source: ImportSource::Registry,
    };
    let record = resolve_import(&reg, &req, None);
    let inputs = GateInputs {
        platform_surface: BTreeSet::new(),
        world_requested: BTreeSet::new(),
        discovered_used: BTreeSet::new(),
        discovered_used_certified: true,
        require_checked: false,
    };

    let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
    assert_eq!(
        verdict.outcome,
        GateOutcome::ResolutionRefused(ResolutionRefusal::UnknownManifest {
            hash: "h-absent".to_string(),
        })
    );
    assert_eq!(verdict.diagnostic, None);
}

#[test]
fn uncertified_used_set_refuses_even_when_discovered_used_is_empty() {
    let mut reg = MapRegistry::default();
    reg.insert(make_manifest("pure-lib", "h-pure", Vec::new()), Vec::new());

    let req = ImportRequest {
        importing_world: "world.pure".to_string(),
        library_name: "pure-lib".to_string(),
        library_version: "1.0.0".to_string(),
        manifest_hash: "h-pure".to_string(),
        source: ImportSource::Registry,
    };
    let record = resolve_import(&reg, &req, None);
    let inputs = GateInputs {
        platform_surface: BTreeSet::new(),
        world_requested: BTreeSet::new(),
        discovered_used: BTreeSet::new(),
        discovered_used_certified: false,
        require_checked: false,
    };

    let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
    assert!(matches!(verdict.outcome, GateOutcome::Refused(_)));
    if let Some(diag) = verdict.diagnostic {
        assert_eq!(diag.code, IMPORT_REQUIREMENT_UNMET);
        assert!(
            diag.failures
                .iter()
                .any(|f| f.subreason == GateSubreason::UncertifiedUsedSet)
        );
        let rendered = diag.to_string();
        assert!(rendered.contains("import_requirement_unmet / uncertified_used_set"));
    } else {
        assert!(false, "expected ImportDiagnostic for uncertified used set");
    }
}

#[test]
fn unverified_url_provenance_unknown_and_mismatched_pins_refuse_exhaustively() {
    let mut reg = MapRegistry::default();
    reg.insert(
        make_manifest(
            "url-kit",
            "h-url",
            vec![("nonexistent.cap", None), ("time.now", Some(999))],
        ),
        Vec::new(),
    );

    let req = ImportRequest {
        importing_world: "world.web".to_string(),
        library_name: "url-kit".to_string(),
        library_version: "1.0.0".to_string(),
        manifest_hash: "h-url".to_string(),
        source: ImportSource::Url {
            url: "https://example.org/url-kit.tar".to_string(),
        },
    };
    let record = resolve_import(&reg, &req, None);
    let inputs = GateInputs {
        platform_surface: str_set(&["time.now"]),
        world_requested: str_set(&["time.now"]),
        discovered_used: BTreeSet::new(),
        discovered_used_certified: true,
        require_checked: true,
    };

    let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
    if let GateOutcome::Refused(failures) = verdict.outcome {
        let subreasons: Vec<_> = failures.iter().map(|f| f.subreason).collect();
        assert!(subreasons.contains(&GateSubreason::UnknownRequirement));
        assert!(subreasons.contains(&GateSubreason::VersionMismatch));
        assert!(subreasons.contains(&GateSubreason::UnverifiedProvenance));
    } else {
        assert!(false, "expected GateOutcome::Refused");
    }
}

#[test]
fn not_on_platform_not_requested_and_declaration_mismatch_report_subreasons() {
    assert_eq!(GateSubreason::NotOnPlatform.as_str(), "not_on_platform");
    assert_eq!(GateSubreason::NotRequested.as_str(), "not_requested");
    assert_eq!(
        GateSubreason::DeclarationMismatch.as_str(),
        "declaration_mismatch"
    );

    let mut reg = MapRegistry::default();
    reg.insert(
        make_manifest("net-kit", "h-net", vec![("http.fetch", None)]),
        Vec::new(),
    );
    let req = ImportRequest {
        importing_world: "world.sandbox".to_string(),
        library_name: "net-kit".to_string(),
        library_version: "1.0.0".to_string(),
        manifest_hash: "h-net".to_string(),
        source: ImportSource::Registry,
    };
    let record = resolve_import(&reg, &req, None);
    let inputs = GateInputs {
        platform_surface: str_set(&["time.now"]),
        world_requested: str_set(&["time.now"]),
        discovered_used: str_set(&["random.u64"]),
        discovered_used_certified: true,
        require_checked: false,
    };

    let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
    if let GateOutcome::Refused(failures) = verdict.outcome {
        let subreasons: Vec<_> = failures.iter().map(|f| f.subreason).collect();
        assert!(subreasons.contains(&GateSubreason::NotOnPlatform));
        assert!(subreasons.contains(&GateSubreason::NotRequested));
        assert!(subreasons.contains(&GateSubreason::DeclarationMismatch));
    } else {
        assert!(false, "expected GateOutcome::Refused");
    }
}
