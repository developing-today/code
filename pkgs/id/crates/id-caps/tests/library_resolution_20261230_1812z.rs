//! Integration tests for `id_caps::library_resolution` covering transitive
//! closure union, diamond deduplication, pin merging vs. `PinConflict`,
//! `UnknownManifest` and `Cycle` refusals, and BLAKE3-pinned URL resolution.
//!
//! Refs #5956, Refs #5969, Refs #10027.

use std::collections::HashMap;

use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest, PlatformRequirement};
use id_caps::library_resolution::{
    CheckedSurface, ClosureEntry, ImportRequest, ImportSource, ManifestRegistry, RegistryEntry,
    ResolutionOutcome, ResolutionRefusal, UrlPinError, resolve_import,
    resolve_import_with_url_bytes,
};

struct MapRegistry {
    entries: HashMap<String, (LibraryManifest, Vec<String>)>,
}

impl MapRegistry {
    fn new() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }

    fn insert(
        &mut self,
        hash: &str,
        name: &str,
        requirements: Vec<PlatformRequirement>,
        deps: &[&str],
    ) {
        let manifest = LibraryManifest {
            name: name.to_owned(),
            version: "1.0.0".to_owned(),
            kind: LibraryKind::SourceLibrary,
            build_mode: BuildMode::CompileIn,
            hash: hash.to_owned(),
            license: "MIT".to_owned(),
            requirements,
            subtypes: Vec::new(),
            attachments: Vec::new(),
            migrations: Vec::new(),
            source_url: None,
        };
        self.entries.insert(
            hash.to_owned(),
            (manifest, deps.iter().map(|s| (*s).to_owned()).collect()),
        );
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

fn req(name: &str, pin: Option<u32>) -> PlatformRequirement {
    PlatformRequirement {
        name: name.to_owned(),
        version_pin: pin,
    }
}

fn surface() -> CheckedSurface {
    CheckedSurface {
        platform: "id-roc-platform".to_owned(),
        catalog_version: "2026.1".to_owned(),
    }
}

#[test]
fn diamond_closure_merges_unpinned_into_pinned_and_sorts_requirements() {
    let mut reg = MapRegistry::new();
    // root -> (left, right) -> leaf
    reg.insert("h-leaf", "leaf", vec![req("records.read", Some(2))], &[]);
    reg.insert(
        "h-left",
        "left",
        vec![req("records.read", None), req("net.fetch", Some(1))],
        &["h-leaf"],
    );
    reg.insert(
        "h-right",
        "right",
        vec![req("clock.now", None)],
        &["h-leaf"],
    );
    reg.insert("h-root", "root", Vec::new(), &["h-left", "h-right"]);

    let request = ImportRequest {
        importing_world: "world-app".to_owned(),
        library_name: "root".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "h-root".to_owned(),
        source: ImportSource::Registry,
    };

    let rec = resolve_import(&reg, &request, Some(surface()));
    assert!(rec.is_resolved());
    assert!(rec.refusal().is_none());
    assert!(!rec.declared_only);
    assert!(!rec.is_pure());
    assert_eq!(rec.closure_len(), 4);
    assert_eq!(
        rec.closure,
        vec![
            ClosureEntry {
                name: "root".to_owned(),
                hash: "h-root".to_owned()
            },
            ClosureEntry {
                name: "left".to_owned(),
                hash: "h-left".to_owned()
            },
            ClosureEntry {
                name: "leaf".to_owned(),
                hash: "h-leaf".to_owned()
            },
            ClosureEntry {
                name: "right".to_owned(),
                hash: "h-right".to_owned()
            },
        ]
    );
    assert!(rec.requires("clock.now"));
    assert!(rec.requires("net.fetch"));
    assert!(rec.requires("records.read"));
    assert_eq!(rec.pinned_version("clock.now"), None);
    assert_eq!(rec.pinned_version("net.fetch"), Some(1));
    assert_eq!(rec.pinned_version("records.read"), Some(2));
}

#[test]
fn refusals_cover_unknown_manifest_cycle_and_pin_conflict() {
    let mut reg = MapRegistry::new();
    reg.insert("h-a", "lib-a", vec![req("records.read", Some(1))], &["h-b"]);
    reg.insert("h-b", "lib-b", vec![req("records.read", Some(2))], &[]);
    reg.insert("h-c1", "cyc-1", Vec::new(), &["h-c2"]);
    reg.insert("h-c2", "cyc-2", Vec::new(), &["h-c1"]);

    // Unknown manifest.
    let unknown_req = ImportRequest {
        importing_world: "w".to_owned(),
        library_name: "missing".to_owned(),
        library_version: "0.1.0".to_owned(),
        manifest_hash: "h-missing".to_owned(),
        source: ImportSource::Upload,
    };
    let unknown_rec = resolve_import(&reg, &unknown_req, None);
    assert!(!unknown_rec.is_resolved());
    assert_eq!(
        unknown_rec.refusal(),
        Some(&ResolutionRefusal::UnknownManifest {
            hash: "h-missing".to_owned()
        })
    );
    assert!(unknown_rec.transitive_requirements.is_empty());

    // Pin conflict between lib-a (v1) and lib-b (v2).
    let pin_req = ImportRequest {
        importing_world: "w".to_owned(),
        library_name: "lib-a".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "h-a".to_owned(),
        source: ImportSource::Registry,
    };
    let pin_rec = resolve_import(&reg, &pin_req, None);
    assert_eq!(
        pin_rec.outcome,
        ResolutionOutcome::Refused(ResolutionRefusal::PinConflict {
            name: "records.read".to_owned(),
            pins: vec![1, 2],
        })
    );

    // Cycle refusal names the closed cycle path.
    let cyc_req = ImportRequest {
        importing_world: "w".to_owned(),
        library_name: "cyc-1".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "h-c1".to_owned(),
        source: ImportSource::Registry,
    };
    let cyc_rec = resolve_import(&reg, &cyc_req, None);
    assert_eq!(
        cyc_rec.refusal(),
        Some(&ResolutionRefusal::Cycle {
            cycle: vec![
                "cyc-1 (h-c1)".to_owned(),
                "cyc-2 (h-c2)".to_owned(),
                "cyc-1 (h-c1)".to_owned(),
            ]
        })
    );
}

#[test]
fn url_import_pin_verification_and_declared_only_flag() -> Result<(), UrlPinError> {
    let payload = b"roc pure library bytes";
    let digest = format!("blake3:{}", blake3::hash(payload).to_hex());

    let mut reg = MapRegistry::new();
    reg.insert(&digest, "pure-url-lib", Vec::new(), &[]);

    let url_req = ImportRequest {
        importing_world: "w".to_owned(),
        library_name: "pure-url-lib".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: digest,
        source: ImportSource::Url {
            url: "https://example.invalid/pure-url-lib.tar.gz".to_owned(),
        },
    };

    // Unverified URL resolution marks declared_only = true.
    let unverified = resolve_import(&reg, &url_req, None);
    assert!(unverified.is_pure());
    assert!(unverified.declared_only);

    // Verified bytes clear declared_only.
    let verified = resolve_import_with_url_bytes(&reg, &url_req, Some(surface()), payload)?;
    assert!(verified.is_pure());
    assert!(!verified.declared_only);

    // Wrong bytes -> DigestMismatch.
    assert_eq!(
        resolve_import_with_url_bytes(&reg, &url_req, None, b"tampered"),
        Err(UrlPinError::DigestMismatch)
    );

    // Malformed pin -> InvalidPin.
    let mut bad_pin = url_req.clone();
    bad_pin.manifest_hash = "sha256:1234".to_owned();
    assert_eq!(
        resolve_import_with_url_bytes(&reg, &bad_pin, None, payload),
        Err(UrlPinError::InvalidPin)
    );

    // Non-URL import -> NotUrlImport.
    let mut non_url = url_req;
    non_url.source = ImportSource::Registry;
    assert_eq!(
        resolve_import_with_url_bytes(&reg, &non_url, None, payload),
        Err(UrlPinError::NotUrlImport)
    );
    Ok(())
}
