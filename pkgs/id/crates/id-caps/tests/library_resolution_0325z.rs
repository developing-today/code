//! Integration contract tests for `id_caps::library_resolution` (#5956).
//!
//! Exercises transitive dependency closure resolution, diamond deduplication,
//! version-pin merging and conflict refusal, cycle naming, unknown manifest
//! refusal, and URL BLAKE3 pin verification.

use std::collections::HashMap;

use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest, PlatformRequirement};
use id_caps::library_resolution::{
    CheckedSurface, ClosureEntry, ImportRequest, ImportSource, ManifestRegistry, RegistryEntry,
    ResolutionOutcome, ResolutionRefusal, UrlPinError, resolve_import,
    resolve_import_with_url_bytes,
};

fn make_manifest(name: &str, hash: &str, reqs: &[(&str, Option<u32>)]) -> LibraryManifest {
    LibraryManifest {
        name: String::from(name),
        version: String::from("1.0.0"),
        kind: LibraryKind::SourceLibrary,
        build_mode: BuildMode::CompileIn,
        hash: String::from(hash),
        license: String::from("MIT"),
        requirements: reqs
            .iter()
            .map(|(req_name, version_pin)| PlatformRequirement {
                name: String::from(*req_name),
                version_pin: *version_pin,
            })
            .collect(),
        subtypes: Vec::new(),
        attachments: Vec::new(),
        migrations: Vec::new(),
        source_url: None,
    }
}

#[derive(Default)]
struct InMemoryRegistry {
    manifests: HashMap<String, LibraryManifest>,
    dependencies: HashMap<String, Vec<String>>,
}

impl InMemoryRegistry {
    fn insert(&mut self, manifest: LibraryManifest, deps: &[&str]) {
        self.dependencies.insert(
            manifest.hash.clone(),
            deps.iter().map(|d| String::from(*d)).collect(),
        );
        self.manifests.insert(manifest.hash.clone(), manifest);
    }
}

impl ManifestRegistry for InMemoryRegistry {
    fn entry(&self, manifest_hash: &str) -> Option<RegistryEntry<'_>> {
        let manifest = self.manifests.get(manifest_hash)?;
        let dependencies = self
            .dependencies
            .get(manifest_hash)
            .map_or(&[][..], Vec::as_slice);
        Some(RegistryEntry {
            manifest,
            dependencies,
        })
    }
}

fn registry_request(name: &str, hash: &str) -> ImportRequest {
    ImportRequest {
        importing_world: String::from("world:core-test"),
        library_name: String::from(name),
        library_version: String::from("1.0.0"),
        manifest_hash: String::from(hash),
        source: ImportSource::Registry,
    }
}

#[test]
fn diamond_closure_deduplicates_visits_and_merges_unpinned_with_pinned_requirements() {
    let mut reg = InMemoryRegistry::default();
    reg.insert(
        make_manifest("root", "h-root", &[("time.now", None)]),
        &["h-left", "h-right"],
    );
    reg.insert(
        make_manifest("left", "h-left", &[("records.read", Some(2))]),
        &["h-leaf"],
    );
    reg.insert(
        make_manifest("right", "h-right", &[("records.read", None)]),
        &["h-leaf"],
    );
    reg.insert(
        make_manifest("leaf", "h-leaf", &[("chat.say", Some(1))]),
        &[],
    );

    let surface = CheckedSurface {
        platform: String::from("roc-world"),
        catalog_version: String::from("2026.1"),
    };
    let record = resolve_import(
        &reg,
        &registry_request("root", "h-root"),
        Some(surface.clone()),
    );

    assert!(record.is_resolved());
    assert!(!record.is_pure());
    assert!(!record.declared_only);
    assert_eq!(record.refusal(), None);
    assert_eq!(record.checked_surface, Some(surface));
    assert_eq!(record.closure_len(), 4);
    assert_eq!(
        record.closure,
        vec![
            ClosureEntry {
                name: String::from("root"),
                hash: String::from("h-root"),
            },
            ClosureEntry {
                name: String::from("left"),
                hash: String::from("h-left"),
            },
            ClosureEntry {
                name: String::from("leaf"),
                hash: String::from("h-leaf"),
            },
            ClosureEntry {
                name: String::from("right"),
                hash: String::from("h-right"),
            },
        ]
    );

    assert!(record.requires("chat.say"));
    assert!(record.requires("records.read"));
    assert!(record.requires("time.now"));
    assert!(!record.requires("players.list"));
    assert_eq!(record.pinned_version("chat.say"), Some(1));
    assert_eq!(record.pinned_version("records.read"), Some(2));
    assert_eq!(record.pinned_version("time.now"), None);
}

#[test]
fn pure_library_closure_reports_is_pure_and_empty_requirements() {
    let mut reg = InMemoryRegistry::default();
    reg.insert(make_manifest("pure-math", "h-math", &[]), &["h-util"]);
    reg.insert(make_manifest("pure-util", "h-util", &[]), &[]);

    let record = resolve_import(&reg, &registry_request("pure-math", "h-math"), None);
    assert!(record.is_resolved());
    assert!(record.is_pure());
    assert!(record.transitive_requirements.is_empty());
    assert_eq!(record.closure_len(), 2);
}

#[test]
fn conflicting_version_pins_refuse_with_sorted_pins_and_empty_requirements() {
    let mut reg = InMemoryRegistry::default();
    reg.insert(
        make_manifest("root", "h-root", &[("records.read", Some(3))]),
        &["h-dep"],
    );
    reg.insert(
        make_manifest("dep", "h-dep", &[("records.read", Some(1))]),
        &[],
    );

    let record = resolve_import(&reg, &registry_request("root", "h-root"), None);
    assert!(!record.is_resolved());
    assert!(!record.is_pure());
    assert!(record.transitive_requirements.is_empty());
    assert_eq!(
        record.outcome,
        ResolutionOutcome::Refused(ResolutionRefusal::PinConflict {
            name: String::from("records.read"),
            pins: vec![1, 3],
        })
    );
}

#[test]
fn dependency_cycle_and_unknown_manifest_refuse_auditably() {
    let mut reg = InMemoryRegistry::default();
    reg.insert(make_manifest("a", "h-a", &[]), &["h-b"]);
    reg.insert(make_manifest("b", "h-b", &[]), &["h-a"]);

    let cycle_record = resolve_import(&reg, &registry_request("a", "h-a"), None);
    assert!(!cycle_record.is_resolved());
    assert!(cycle_record.transitive_requirements.is_empty());
    assert_eq!(
        cycle_record.refusal(),
        Some(&ResolutionRefusal::Cycle {
            cycle: vec![
                String::from("a (h-a)"),
                String::from("b (h-b)"),
                String::from("a (h-a)"),
            ],
        })
    );

    let missing_record = resolve_import(&reg, &registry_request("ghost", "h-missing"), None);
    assert_eq!(
        missing_record.refusal(),
        Some(&ResolutionRefusal::UnknownManifest {
            hash: String::from("h-missing"),
        })
    );
}

#[test]
fn url_import_pin_verification_guards_declared_only_transition() {
    let payload = b"roc library artifact bytes 0325z";
    let pin_hash = format!("blake3:{}", blake3::hash(payload).to_hex());

    let mut reg = InMemoryRegistry::default();
    reg.insert(
        make_manifest("remote-lib", &pin_hash, &[("time.now", Some(1))]),
        &[],
    );

    let url_req = ImportRequest {
        importing_world: String::from("world:core-test"),
        library_name: String::from("remote-lib"),
        library_version: String::from("0.1.0"),
        manifest_hash: pin_hash.clone(),
        source: ImportSource::Url {
            url: String::from("https://example.invalid/remote-lib.tar"),
        },
    };

    let unverified = resolve_import(&reg, &url_req, None);
    assert!(unverified.is_resolved());
    assert!(unverified.declared_only);

    assert_eq!(
        resolve_import_with_url_bytes(
            &reg,
            &registry_request("remote-lib", &pin_hash),
            None,
            payload
        ),
        Err(UrlPinError::NotUrlImport)
    );

    let mut bad_pin_req = url_req.clone();
    bad_pin_req.manifest_hash = String::from("sha256:not-blake3");
    assert_eq!(
        resolve_import_with_url_bytes(&reg, &bad_pin_req, None, payload),
        Err(UrlPinError::InvalidPin)
    );

    assert_eq!(
        resolve_import_with_url_bytes(&reg, &url_req, None, b"tampered bytes"),
        Err(UrlPinError::DigestMismatch)
    );

    let verified = resolve_import_with_url_bytes(&reg, &url_req, None, payload);
    assert!(verified.is_ok());
    if let Ok(record) = verified {
        assert!(record.is_resolved());
        assert!(!record.declared_only);
        assert!(record.requires("time.now"));
        assert_eq!(record.pinned_version("time.now"), Some(1));
    }
}
