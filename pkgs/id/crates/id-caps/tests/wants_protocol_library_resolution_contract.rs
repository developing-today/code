//! Contract tests pinning `id_caps::library_resolution` against the
//! `WANTS_PROTOCOL.md` transitive library-import resolution specification.
//!
//! `WANTS_PROTOCOL.md` currently has zero references to `library_resolution`
//! (`ImportSource`, `ImportRequest`, `CheckedSurface`, `RegistryEntry`,
//! `ManifestRegistry`, `ResolutionRefusal`, `ResolutionOutcome`,
//! `ClosureEntry`, `ResolutionRecord`, `UrlPinError`, `resolve_import`, and
//! `resolve_import_with_url_bytes`). These tests lock the existing diamond
//! closure deduplication, cycle naming, pin-conflict refusal, pure-closure
//! predicate, and BLAKE3 URL-byte verification invariants until
//! `WANTS_PROTOCOL.md` documents the library-resolution contract.

use std::collections::HashMap;

use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest, PlatformRequirement};
use id_caps::library_resolution::{
    CheckedSurface, ImportRequest, ImportSource, ManifestRegistry, RegistryEntry,
    ResolutionOutcome, ResolutionRecord, ResolutionRefusal, UrlPinError, resolve_import,
    resolve_import_with_url_bytes,
};
use proptest::prelude::*;

fn sample_manifest(name: &str, hash: &str, reqs: &[(&str, Option<u32>)]) -> LibraryManifest {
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
struct MemoryRegistry {
    manifests: HashMap<String, LibraryManifest>,
    deps: HashMap<String, Vec<String>>,
}

impl MemoryRegistry {
    fn insert(&mut self, manifest: LibraryManifest, dependencies: &[&str]) {
        self.deps.insert(
            manifest.hash.clone(),
            dependencies
                .iter()
                .copied()
                .map(ToOwned::to_owned)
                .collect(),
        );
        self.manifests.insert(manifest.hash.clone(), manifest);
    }
}

impl ManifestRegistry for MemoryRegistry {
    fn entry(&self, manifest_hash: &str) -> Option<RegistryEntry<'_>> {
        let manifest = self.manifests.get(manifest_hash)?;
        let dependencies = self.deps.get(manifest_hash).map_or(&[][..], Vec::as_slice);
        Some(RegistryEntry {
            manifest,
            dependencies,
        })
    }
}

fn registry_request(hash: &str) -> ImportRequest {
    ImportRequest {
        importing_world: "world:alpha".to_owned(),
        library_name: "root".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: hash.to_owned(),
        source: ImportSource::Registry,
    }
}

fn req_names(record: &ResolutionRecord) -> Vec<&str> {
    record
        .transitive_requirements
        .iter()
        .map(|req| req.name.as_str())
        .collect()
}

#[test]
fn diamond_closure_deduplicates_visits_sorts_requirements_and_merges_pins() {
    let mut reg = MemoryRegistry::default();
    reg.insert(
        sample_manifest("root", "h-root", &[("time.now", None), ("RocCap", None)]),
        &["h-left", "h-right"],
    );
    reg.insert(
        sample_manifest("left", "h-left", &[("records.read", None)]),
        &["h-base"],
    );
    reg.insert(
        sample_manifest("right", "h-right", &[("time.now", Some(3))]),
        &["h-base"],
    );
    reg.insert(
        sample_manifest("base", "h-base", &[("chat.say", None)]),
        &[],
    );

    let surface = CheckedSurface {
        platform: "roc-world/extended".to_owned(),
        catalog_version: "3".to_owned(),
    };
    let record = resolve_import(&reg, &registry_request("h-root"), Some(surface.clone()));

    assert!(record.is_resolved());
    assert!(record.refusal().is_none());
    assert!(!record.is_pure());
    assert!(!record.declared_only);
    assert_eq!(record.checked_surface, Some(surface));
    assert_eq!(record.closure_len(), 4);
    assert_eq!(record.closure[0].name, "root");
    assert_eq!(record.closure[0].hash, "h-root");
    assert_eq!(
        req_names(&record),
        ["RocCap", "chat.say", "records.read", "time.now"]
    );
    assert!(record.requires("time.now"));
    assert!(!record.requires("net.connect"));
    assert_eq!(record.pinned_version("time.now"), Some(3));
    assert_eq!(record.pinned_version("chat.say"), None);
}

#[test]
fn cycle_and_self_cycle_refusals_name_cycle_and_clear_requirements() -> Result<(), String> {
    let mut reg = MemoryRegistry::default();
    reg.insert(
        sample_manifest("entry", "h-entry", &[("RocCap", None)]),
        &["h-a"],
    );
    reg.insert(sample_manifest("a", "h-a", &[]), &["h-b"]);
    reg.insert(sample_manifest("b", "h-b", &[]), &["h-a"]);
    reg.insert(sample_manifest("self", "h-self", &[]), &["h-self"]);

    let cyclic = resolve_import(&reg, &registry_request("h-entry"), None);
    assert!(!cyclic.is_resolved());
    assert!(!cyclic.is_pure());
    assert!(cyclic.transitive_requirements.is_empty());
    let cycle = match cyclic.refusal() {
        Some(ResolutionRefusal::Cycle { cycle }) => cycle,
        other => return Err(format!("expected Cycle refusal, got {other:?}")),
    };
    assert_eq!(
        cycle,
        &vec![
            "a (h-a)".to_owned(),
            "b (h-b)".to_owned(),
            "a (h-a)".to_owned()
        ]
    );

    let self_cycle = resolve_import(&reg, &registry_request("h-self"), None);
    assert_eq!(
        self_cycle.outcome,
        ResolutionOutcome::Refused(ResolutionRefusal::Cycle {
            cycle: vec!["self (h-self)".to_owned(), "self (h-self)".to_owned()],
        })
    );
    Ok(())
}

#[test]
fn unknown_manifest_and_pin_conflict_refusals_name_exact_subject() {
    let mut reg = MemoryRegistry::default();
    reg.insert(sample_manifest("root", "h-root", &[]), &["h-missing"]);
    let missing_dep = resolve_import(&reg, &registry_request("h-root"), None);
    assert_eq!(
        missing_dep.outcome,
        ResolutionOutcome::Refused(ResolutionRefusal::UnknownManifest {
            hash: "h-missing".to_owned(),
        })
    );
    assert!(missing_dep.transitive_requirements.is_empty());

    let missing_root = resolve_import(&reg, &registry_request("h-never"), None);
    assert_eq!(
        missing_root.outcome,
        ResolutionOutcome::Refused(ResolutionRefusal::UnknownManifest {
            hash: "h-never".to_owned(),
        })
    );

    let mut conflict_reg = MemoryRegistry::default();
    conflict_reg.insert(sample_manifest("root", "h-root", &[]), &["h-x", "h-y"]);
    conflict_reg.insert(sample_manifest("x", "h-x", &[("time.now", Some(4))]), &[]);
    conflict_reg.insert(sample_manifest("y", "h-y", &[("time.now", Some(2))]), &[]);
    let conflict = resolve_import(&conflict_reg, &registry_request("h-root"), None);
    assert_eq!(
        conflict.outcome,
        ResolutionOutcome::Refused(ResolutionRefusal::PinConflict {
            name: "time.now".to_owned(),
            pins: vec![2, 4],
        })
    );
    assert!(conflict.transitive_requirements.is_empty());
}

#[test]
fn pure_closure_and_upload_source_resolve_cleanly_without_declared_only() {
    let mut reg = MemoryRegistry::default();
    reg.insert(sample_manifest("root", "h-pure", &[]), &["h-leaf"]);
    reg.insert(sample_manifest("leaf", "h-leaf", &[]), &[]);

    let mut req = registry_request("h-pure");
    req.source = ImportSource::Upload;
    let record = resolve_import(&reg, &req, None);
    assert!(record.is_resolved());
    assert!(record.is_pure());
    assert!(!record.declared_only);
    assert_eq!(record.closure_len(), 2);
    assert!(record.transitive_requirements.is_empty());
}

#[test]
fn url_imports_mark_declared_only_until_verified_with_exact_blake3_bytes() -> Result<(), String> {
    let payload = b"pinned url library payload";
    let digest = blake3::hash(payload).to_hex();
    let hash = format!("blake3:{digest}");

    let mut reg = MemoryRegistry::default();
    reg.insert(sample_manifest("url-lib", &hash, &[("RocCap", None)]), &[]);

    let mut url_req = registry_request(&hash);
    url_req.source = ImportSource::Url {
        url: "https://example.invalid/url-lib.kdl".to_owned(),
    };

    let unverified = resolve_import(&reg, &url_req, None);
    assert!(unverified.is_resolved());
    assert!(unverified.declared_only);

    let verified = resolve_import_with_url_bytes(&reg, &url_req, None, payload)
        .map_err(|err| format!("matching bytes should verify: {err:?}"))?;
    assert!(verified.is_resolved());
    assert!(!verified.declared_only);
    assert_eq!(verified.manifest_hash, hash);

    assert_eq!(
        resolve_import_with_url_bytes(&reg, &url_req, None, b"tampered"),
        Err(UrlPinError::DigestMismatch)
    );
    assert_eq!(
        resolve_import_with_url_bytes(&reg, &registry_request(&hash), None, payload),
        Err(UrlPinError::NotUrlImport)
    );

    // Malformed pins: short hex, missing prefix, uppercase hex.
    for bad_pin in [
        "blake3:abcd".to_owned(),
        format!("sha256:{digest}"),
        format!("blake3:{}", digest.as_str().to_ascii_uppercase()),
    ] {
        let mut bad_req = url_req.clone();
        bad_req.manifest_hash = bad_pin;
        assert_eq!(
            resolve_import_with_url_bytes(&reg, &bad_req, None, payload),
            Err(UrlPinError::InvalidPin)
        );
    }
    Ok(())
}

proptest! {
    #[test]
    fn pin_merge_succeeds_iff_at_most_one_distinct_pin_exists(
        pin_a in prop::option::of(1u32..16),
        pin_b in prop::option::of(1u32..16),
    ) {
        let mut reg = MemoryRegistry::default();
        reg.insert(sample_manifest("root", "h-root", &[("time.now", pin_a)]), &["h-dep"]);
        reg.insert(sample_manifest("dep", "h-dep", &[("time.now", pin_b)]), &[]);

        let record = resolve_import(&reg, &registry_request("h-root"), None);
        match (pin_a, pin_b) {
            (Some(a), Some(b)) if a != b => {
                let mut expected = vec![a, b];
                expected.sort_unstable();
                prop_assert_eq!(
                    record.outcome,
                    ResolutionOutcome::Refused(ResolutionRefusal::PinConflict {
                        name: "time.now".to_owned(),
                        pins: expected,
                    })
                );
            }
            _ => {
                prop_assert!(record.is_resolved());
                prop_assert_eq!(record.pinned_version("time.now"), pin_a.or(pin_b));
            }
        }
    }
}
