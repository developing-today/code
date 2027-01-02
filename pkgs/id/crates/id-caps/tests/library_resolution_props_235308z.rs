//! Property-based tests for `id_caps::library_resolution` (run `235308z`).
//!
//! Covers `resolve_import` cycle refusal, unknown-manifest refusal,
//! transitive requirement merging and `PinConflict` detection,
//! `declared_only` semantics, and `resolve_import_with_url_bytes`
//! BLAKE3 pin verification and error paths.

use std::collections::BTreeMap;

use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest, PlatformRequirement};
use id_caps::library_resolution::{
    ImportRequest, ImportSource, ManifestRegistry, RegistryEntry, ResolutionOutcome,
    ResolutionRefusal, UrlPinError, resolve_import, resolve_import_with_url_bytes,
};
use proptest::prelude::*;

struct MapRegistry(BTreeMap<String, (LibraryManifest, Vec<String>)>);

impl ManifestRegistry for MapRegistry {
    fn entry(&self, manifest_hash: &str) -> Option<RegistryEntry<'_>> {
        self.0
            .get(manifest_hash)
            .map(|(manifest, deps)| RegistryEntry {
                manifest,
                dependencies: deps.as_slice(),
            })
    }
}

fn make_manifest(
    name: &str,
    hash: &str,
    requirements: Vec<PlatformRequirement>,
) -> LibraryManifest {
    LibraryManifest {
        name: String::from(name),
        version: String::from("1.0.0"),
        kind: LibraryKind::SourceLibrary,
        build_mode: BuildMode::CompileIn,
        hash: String::from(hash),
        license: String::from("MIT"),
        requirements,
        subtypes: Vec::new(),
        attachments: Vec::new(),
        migrations: Vec::new(),
        source_url: None,
    }
}

proptest! {
    #[test]
    fn unknown_manifest_is_always_refused(hash in "[a-f0-9]{8,16}") {
        let reg = MapRegistry(BTreeMap::new());
        let req = ImportRequest {
            importing_world: String::from("world"),
            library_name: String::from("lib"),
            library_version: String::from("1.0.0"),
            manifest_hash: hash.clone(),
            source: ImportSource::Registry,
        };
        let rec = resolve_import(&reg, &req, None);
        prop_assert!(!rec.is_resolved());
        prop_assert!(!rec.is_pure());
        prop_assert_eq!(rec.transitive_requirements.len(), 0);
        prop_assert_eq!(
            rec.refusal(),
            Some(&ResolutionRefusal::UnknownManifest { hash })
        );
    }

    #[test]
    fn self_cycle_is_refused_and_names_the_manifest(name in "[a-z]{1,10}", hash in "[a-f0-9]{8,12}") {
        let mut map = BTreeMap::new();
        map.insert(
            hash.clone(),
            (make_manifest(&name, &hash, Vec::new()), vec![hash.clone()]),
        );
        let reg = MapRegistry(map);
        let req = ImportRequest {
            importing_world: String::from("world"),
            library_name: name.clone(),
            library_version: String::from("1.0.0"),
            manifest_hash: hash.clone(),
            source: ImportSource::Registry,
        };
        let rec = resolve_import(&reg, &req, None);
        prop_assert!(!rec.is_resolved());
        prop_assert_eq!(rec.closure_len(), 1);
        let expected_label = format!("{name} ({hash})");
        prop_assert_eq!(
            rec.refusal(),
            Some(&ResolutionRefusal::Cycle {
                cycle: vec![expected_label.clone(), expected_label],
            })
        );
    }

    #[test]
    fn pin_merging_and_conflict_detection(
        cap_name in "[a-z_]{1,10}",
        v1 in 1u32..=20,
        v2 in 1u32..=20,
    ) {
        let mut map = BTreeMap::new();
        let dep_hash = String::from("dep00001");
        let root_hash = String::from("root0001");
        map.insert(
            dep_hash.clone(),
            (
                make_manifest(
                    "dep",
                    &dep_hash,
                    vec![PlatformRequirement {
                        name: cap_name.clone(),
                        version_pin: Some(v2),
                    }],
                ),
                Vec::new(),
            ),
        );
        map.insert(
            root_hash.clone(),
            (
                make_manifest(
                    "root",
                    &root_hash,
                    vec![PlatformRequirement {
                        name: cap_name.clone(),
                        version_pin: Some(v1),
                    }],
                ),
                vec![dep_hash],
            ),
        );
        let reg = MapRegistry(map);
        let req = ImportRequest {
            importing_world: String::from("world"),
            library_name: String::from("root"),
            library_version: String::from("1.0.0"),
            manifest_hash: root_hash,
            source: ImportSource::Registry,
        };
        let rec = resolve_import(&reg, &req, None);
        if v1 == v2 {
            prop_assert!(rec.is_resolved());
            prop_assert!(rec.requires(&cap_name));
            prop_assert_eq!(rec.pinned_version(&cap_name), Some(v1));
            prop_assert_eq!(rec.closure_len(), 2);
            prop_assert!(!rec.declared_only);
        } else {
            prop_assert!(!rec.is_resolved());
            let mut pins = vec![v1, v2];
            pins.sort_unstable();
            prop_assert_eq!(
                rec.outcome,
                ResolutionOutcome::Refused(ResolutionRefusal::PinConflict {
                    name: cap_name,
                    pins,
                })
            );
        }
    }

    #[test]
    fn url_bytes_verification_enforces_exact_blake3_pin(
        payload in prop::collection::vec(any::<u8>(), 0..=128),
        extra in any::<u8>(),
    ) {
        let digest = blake3::hash(&payload);
        let pin = format!("blake3:{}", digest.to_hex());
        let mut map = BTreeMap::new();
        map.insert(pin.clone(), (make_manifest("url_lib", &pin, Vec::new()), Vec::new()));
        let reg = MapRegistry(map);

        let url_req = ImportRequest {
            importing_world: String::from("world"),
            library_name: String::from("url_lib"),
            library_version: String::from("1.0.0"),
            manifest_hash: pin,
            source: ImportSource::Url {
                url: String::from("https://example.invalid/lib.wasm"),
            },
        };

        let ok = resolve_import_with_url_bytes(&reg, &url_req, None, &payload);
        prop_assert!(ok.is_ok());
        if let Ok(rec) = ok {
            prop_assert!(rec.is_resolved());
            prop_assert!(rec.is_pure());
            prop_assert!(!rec.declared_only);
        }

        let mut tampered = payload;
        tampered.push(extra);
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &url_req, None, &tampered),
            Err(UrlPinError::DigestMismatch)
        );

        let non_url_req = ImportRequest {
            source: ImportSource::Registry,
            ..url_req
        };
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &non_url_req, None, &[]),
            Err(UrlPinError::NotUrlImport)
        );
    }
}
