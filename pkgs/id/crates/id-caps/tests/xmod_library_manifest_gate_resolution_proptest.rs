#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Cross-module property-based invariants across `library_manifest`,
//! `library_gate`, and `library_resolution`.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_gate::{
    GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_manifest::{
    BuildMode, LibraryKind, LibraryManifest, PlatformRequirement,
};
use id_caps::library_resolution::{
    CheckedSurface, ImportRequest, ImportSource, ManifestRegistry, RegistryEntry,
    ResolutionOutcome, ResolutionRefusal, UrlPinError, resolve_import,
    resolve_import_with_url_bytes,
};
use id_caps::world_caps::{PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY};
use proptest::prelude::*;

struct MapRegistry {
    entries: BTreeMap<String, (LibraryManifest, Vec<String>)>,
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

fn make_manifest(name: &str, hash: &str, reqs: Vec<PlatformRequirement>) -> LibraryManifest {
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

proptest! {
    #[test]
    fn proptest_library_resolution_dag_transitive_union_and_cycle_refusal(
        root_idx in 0usize..PRODUCTION_CATALOG_ENTRIES.len(),
        leaf_idx in 0usize..PRODUCTION_CATALOG_ENTRIES.len(),
        inject_cycle in any::<bool>(),
    ) {
        let e1 = &PRODUCTION_CATALOG_ENTRIES[root_idx];
        let e2 = &PRODUCTION_CATALOG_ENTRIES[leaf_idx];

        let root_m = make_manifest(
            "root-lib",
            "h-root",
            vec![PlatformRequirement {
                name: e1.name.to_owned(),
                version_pin: Some(e1.version),
            }],
        );
        let leaf_m = make_manifest(
            "leaf-lib",
            "h-leaf",
            vec![PlatformRequirement {
                name: e2.name.to_owned(),
                version_pin: Some(e2.version),
            }],
        );

        let mut entries = BTreeMap::new();
        entries.insert("h-root".to_owned(), (root_m, vec!["h-leaf".to_owned()]));
        let leaf_deps = if inject_cycle {
            vec!["h-root".to_owned()]
        } else {
            Vec::new()
        };
        entries.insert("h-leaf".to_owned(), (leaf_m, leaf_deps));
        let reg = MapRegistry { entries };

        let req = ImportRequest {
            importing_world: "world-x".to_owned(),
            library_name: "root-lib".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: "h-root".to_owned(),
            source: ImportSource::Registry,
        };
        let surface = Some(CheckedSurface {
            platform: "roc-world".to_owned(),
            catalog_version: "1".to_owned(),
        });

        let record = resolve_import(&reg, &req, surface);
        if inject_cycle {
            match &record.outcome {
                ResolutionOutcome::Refused(ResolutionRefusal::Cycle { cycle }) => {
                    prop_assert!(cycle.len() >= 2);
                    prop_assert_eq!(cycle.first(), cycle.last());
                }
                other => prop_assert!(false, "expected Cycle refusal, got {other:?}"),
            }
            prop_assert!(record.transitive_requirements.is_empty());

            let inputs = GateInputs {
                platform_surface: BTreeSet::new(),
                world_requested: BTreeSet::new(),
                discovered_used: BTreeSet::new(),
                discovered_used_certified: true,
                require_checked: false,
            };
            let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
            prop_assert!(matches!(
                verdict.outcome,
                GateOutcome::ResolutionRefused(ResolutionRefusal::Cycle { .. })
            ), "expected Cycle");
            prop_assert!(verdict.diagnostic.is_none());
        } else {
            prop_assert_eq!(record.outcome, ResolutionOutcome::Resolved);
            let names: BTreeSet<&str> = record
                .transitive_requirements
                .iter()
                .map(|r| r.name.as_str())
                .collect();
            let expected: BTreeSet<&str> = BTreeSet::from([e1.name, e2.name]);
            prop_assert_eq!(names, expected);
            prop_assert!(
                record
                    .transitive_requirements
                    .windows(2)
                    .all(|w| w[0].name <= w[1].name)
            );
        }
    }

    #[test]
    fn proptest_library_resolution_pin_conflict_and_url_blake3_verification(
        entry_idx in 0usize..PRODUCTION_CATALOG_ENTRIES.len(),
        v1 in 1u32..=10u32,
        v2 in 1u32..=10u32,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(v1 != v2);
        let entry = &PRODUCTION_CATALOG_ENTRIES[entry_idx];

        let m1 = make_manifest(
            "a-lib",
            "h-a",
            vec![PlatformRequirement {
                name: entry.name.to_owned(),
                version_pin: Some(v1),
            }],
        );
        let m2 = make_manifest(
            "b-lib",
            "h-b",
            vec![PlatformRequirement {
                name: entry.name.to_owned(),
                version_pin: Some(v2),
            }],
        );
        let mut entries = BTreeMap::new();
        entries.insert("h-a".to_owned(), (m1, vec!["h-b".to_owned()]));
        entries.insert("h-b".to_owned(), (m2, Vec::new()));
        let reg = MapRegistry { entries };

        let conflict_req = ImportRequest {
            importing_world: "world-x".to_owned(),
            library_name: "a-lib".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: "h-a".to_owned(),
            source: ImportSource::Registry,
        };
        let conflict_rec = resolve_import(&reg, &conflict_req, None);
        let expected_pins = if v1 < v2 { vec![v1, v2] } else { vec![v2, v1] };
        prop_assert_eq!(
            conflict_rec.outcome,
            ResolutionOutcome::Refused(ResolutionRefusal::PinConflict {
                name: entry.name.to_owned(),
                pins: expected_pins,
            })
        );

        // URL BLAKE3 byte verification.
        let digest = blake3::hash(&payload).to_hex().to_string();
        let pin_hash = format!("blake3:{digest}");
        let mut url_entries = BTreeMap::new();
        url_entries.insert(
            pin_hash.clone(),
            (make_manifest("url-lib", &pin_hash, Vec::new()), Vec::new()),
        );
        let url_reg = MapRegistry { entries: url_entries };
        let url_req = ImportRequest {
            importing_world: "world-x".to_owned(),
            library_name: "url-lib".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: pin_hash,
            source: ImportSource::Url {
                url: "https://example.invalid/lib.kdl".to_owned(),
            },
        };

        let verified = resolve_import_with_url_bytes(&url_reg, &url_req, None, &payload).unwrap();
        prop_assert!(!verified.declared_only);
        prop_assert_eq!(verified.outcome, ResolutionOutcome::Resolved);

        let mut tampered = payload;
        tampered[0] ^= 0xFF;
        prop_assert_eq!(
            resolve_import_with_url_bytes(&url_reg, &url_req, None, &tampered),
            Err(UrlPinError::DigestMismatch)
        );
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &conflict_req, None, &tampered),
            Err(UrlPinError::NotUrlImport)
        );
    }

    #[test]
    fn proptest_library_gate_monotone_subset_and_uncertified_fail_closed(
        entry_idx in 0usize..PRODUCTION_CATALOG_ENTRIES.len(),
        certified in any::<bool>(),
        require_checked in any::<bool>(),
        is_url in any::<bool>(),
        include_in_surface in any::<bool>(),
        include_in_requested in any::<bool>(),
    ) {
        let entry = &PRODUCTION_CATALOG_ENTRIES[entry_idx];
        let m = make_manifest(
            "gated-lib",
            "h-gated",
            vec![PlatformRequirement {
                name: entry.name.to_owned(),
                version_pin: Some(entry.version),
            }],
        );
        prop_assert!(!m.is_pure());

        let mut entries = BTreeMap::new();
        entries.insert("h-gated".to_owned(), (m, Vec::new()));
        let reg = MapRegistry { entries };

        let req = ImportRequest {
            importing_world: "world-gate".to_owned(),
            library_name: "gated-lib".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: "h-gated".to_owned(),
            source: if is_url {
                ImportSource::Url {
                    url: "https://example.invalid/gated.kdl".to_owned(),
                }
            } else {
                ImportSource::Registry
            },
        };
        let record = resolve_import(&reg, &req, None);
        prop_assert_eq!(record.declared_only, is_url);

        let mut platform_surface = BTreeSet::new();
        if include_in_surface {
            platform_surface.insert(entry.name.to_owned());
        }
        let mut world_requested = BTreeSet::new();
        if include_in_requested {
            world_requested.insert(entry.name.to_owned());
        }
        let inputs = GateInputs {
            platform_surface,
            world_requested,
            discovered_used: BTreeSet::from([entry.name.to_owned()]),
            discovered_used_certified: certified,
            require_checked,
        };

        let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
        let should_accept = certified
            && (!is_url || !require_checked)
            && include_in_surface
            && include_in_requested;

        if should_accept {
            prop_assert_eq!(verdict.outcome, GateOutcome::Accepted);
            prop_assert!(verdict.diagnostic.is_none());
        } else {
            let GateOutcome::Refused(failures) = &verdict.outcome else {
                prop_assert!(false, "expected GateOutcome::Refused, got {:?}", verdict.outcome);
                unreachable!();
            };
            let diag = verdict.diagnostic.as_ref().unwrap();
            prop_assert_eq!(diag.code, IMPORT_REQUIREMENT_UNMET);
            if !certified {
                prop_assert!(failures.iter().any(|f| f.subreason == GateSubreason::UncertifiedUsedSet));
            }
            if is_url && require_checked {
                prop_assert!(failures.iter().any(|f| f.subreason == GateSubreason::UnverifiedProvenance));
            }
            if !include_in_surface {
                prop_assert!(failures.iter().any(|f| f.subreason == GateSubreason::NotOnPlatform));
            }
            if !include_in_requested {
                prop_assert!(failures.iter().any(|f| f.subreason == GateSubreason::NotRequested));
            }
        }
    }
}
