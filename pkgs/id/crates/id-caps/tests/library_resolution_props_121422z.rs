//! Property-based tests for `id_caps::library_resolution` transitive DAG
//! closure, cycle detection, pin-conflict refusal, missing-manifest refusal,
//! and BLAKE3 URL pin verification.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest, PlatformRequirement};
use id_caps::library_resolution::{
    CheckedSurface, ImportRequest, ImportSource, ManifestRegistry, RegistryEntry,
    ResolutionOutcome, ResolutionRefusal, UrlPinError, resolve_import,
    resolve_import_with_url_bytes,
};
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

fn make_request(hash: &str, source: ImportSource) -> ImportRequest {
    ImportRequest {
        importing_world: "world-prop".to_owned(),
        library_name: "lib-0".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: hash.to_owned(),
        source,
    }
}

fn arb_source() -> impl Strategy<Value = ImportSource> {
    prop_oneof![
        Just(ImportSource::Registry),
        Just(ImportSource::Upload),
        Just(ImportSource::Url {
            url: "https://example.invalid/lib.roc".to_owned(),
        }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_acyclic_dag_resolves_with_sorted_merged_requirements(
        node_count in 1usize..=6usize,
        edge_mask in any::<u32>(),
        pin_version in 1u32..=20u32,
        include_pin_on_leaf in any::<bool>(),
        source in arb_source(),
    ) {
        let mut entries = BTreeMap::new();
        for i in 0..node_count {
            let hash = format!("h-{i}");
            let name = format!("lib-{i}");
            let mut deps = Vec::new();
            for j in (i + 1)..node_count {
                let bit = (i * 6 + j) % 32;
                if (edge_mask & (1u32 << bit)) != 0 || j == i + 1 {
                    deps.push(format!("h-{j}"));
                }
            }
            let reqs = vec![
                PlatformRequirement {
                    name: format!("cap.node_{i}"),
                    version_pin: None,
                },
                PlatformRequirement {
                    name: "cap.shared".to_owned(),
                    version_pin: if i == node_count - 1 && include_pin_on_leaf {
                        Some(pin_version)
                    } else {
                        None
                    },
                },
            ];
            entries.insert(hash.clone(), (make_manifest(&name, &hash, reqs), deps));
        }

        let reg = MapRegistry { entries };
        let surface = Some(CheckedSurface {
            platform: "pkg/platform".to_owned(),
            catalog_version: "3".to_owned(),
        });
        let req = make_request("h-0", source.clone());
        let rec = resolve_import(&reg, &req, surface.clone());

        prop_assert_eq!(rec.outcome, ResolutionOutcome::Resolved);
        prop_assert_eq!(rec.declared_only, matches!(source, ImportSource::Url { .. }));
        prop_assert_eq!(rec.checked_surface, surface);
        prop_assert_eq!(rec.closure.len(), node_count);
        prop_assert_eq!(rec.closure[0].hash.as_str(), "h-0");

        let unique_hashes: BTreeSet<&str> = rec.closure.iter().map(|c| c.hash.as_str()).collect();
        prop_assert_eq!(unique_hashes.len(), node_count);

        for pair in rec.transitive_requirements.windows(2) {
            prop_assert!(pair[0].name < pair[1].name);
        }

        let shared = rec
            .transitive_requirements
            .iter()
            .find(|r| r.name == "cap.shared");
        prop_assert!(shared.is_some());
        if let Some(shared_req) = shared {
            let expected_pin = if include_pin_on_leaf {
                Some(pin_version)
            } else {
                None
            };
            prop_assert_eq!(shared_req.version_pin, expected_pin);
        }
    }

    #[test]
    fn prop_cycle_is_refused_with_closed_cycle_path(
        chain_len in 1usize..=5usize,
        target_idx in 0usize..5usize,
    ) {
        let back_to = target_idx % chain_len;
        let mut entries = BTreeMap::new();
        for i in 0..chain_len {
            let hash = format!("h-{i}");
            let name = format!("lib-{i}");
            let next = if i + 1 < chain_len {
                format!("h-{}", i + 1)
            } else {
                format!("h-{back_to}")
            };
            entries.insert(hash.clone(), (make_manifest(&name, &hash, Vec::new()), vec![next]));
        }
        let reg = MapRegistry { entries };
        let rec = resolve_import(&reg, &make_request("h-0", ImportSource::Registry), None);

        prop_assert!(rec.transitive_requirements.is_empty());
        match rec.outcome {
            ResolutionOutcome::Refused(ResolutionRefusal::Cycle { cycle }) => {
                prop_assert!(cycle.len() >= 2);
                prop_assert_eq!(cycle.first(), cycle.last());
                let expected_endpoint = format!("lib-{back_to} (h-{back_to})");
                prop_assert_eq!(cycle.first().map(String::as_str), Some(expected_endpoint.as_str()));
            }
            other => {
                prop_assert!(false, "expected Cycle refusal, got {other:?}");
            }
        }
    }

    #[test]
    fn prop_distinct_version_pins_refused_with_sorted_pins(
        v1 in 1u32..=1000u32,
        delta in 1u32..=1000u32,
        swap_order in any::<bool>(),
    ) {
        let v2 = v1.saturating_add(delta);
        prop_assume!(v1 != v2);
        let (root_pin, leaf_pin) = if swap_order { (v2, v1) } else { (v1, v2) };

        let mut entries = BTreeMap::new();
        entries.insert(
            "h-root".to_owned(),
            (
                make_manifest(
                    "root",
                    "h-root",
                    vec![PlatformRequirement {
                        name: "cap.conflict".to_owned(),
                        version_pin: Some(root_pin),
                    }],
                ),
                vec!["h-leaf".to_owned()],
            ),
        );
        entries.insert(
            "h-leaf".to_owned(),
            (
                make_manifest(
                    "leaf",
                    "h-leaf",
                    vec![PlatformRequirement {
                        name: "cap.conflict".to_owned(),
                        version_pin: Some(leaf_pin),
                    }],
                ),
                Vec::new(),
            ),
        );

        let reg = MapRegistry { entries };
        let rec = resolve_import(&reg, &make_request("h-root", ImportSource::Upload), None);
        prop_assert!(rec.transitive_requirements.is_empty());
        let mut expected = vec![v1, v2];
        expected.sort_unstable();
        prop_assert_eq!(
            rec.outcome,
            ResolutionOutcome::Refused(ResolutionRefusal::PinConflict {
                name: "cap.conflict".to_owned(),
                pins: expected,
            })
        );
    }

    #[test]
    fn prop_unknown_manifest_in_closure_refused(
        missing_suffix in "[a-z0-9]{4,12}",
    ) {
        let missing_hash = format!("missing-{missing_suffix}");
        let mut entries = BTreeMap::new();
        entries.insert(
            "h-root".to_owned(),
            (
                make_manifest("root", "h-root", Vec::new()),
                vec![missing_hash.clone()],
            ),
        );
        let reg = MapRegistry { entries };
        let rec = resolve_import(&reg, &make_request("h-root", ImportSource::Registry), None);

        prop_assert!(rec.transitive_requirements.is_empty());
        prop_assert_eq!(
            rec.outcome,
            ResolutionOutcome::Refused(ResolutionRefusal::UnknownManifest { hash: missing_hash })
        );
    }

    #[test]
    fn prop_resolve_import_with_url_bytes_enforces_exact_blake3_pin(
        payload in prop::collection::vec(any::<u8>(), 0..=128),
        extra_byte in any::<u8>(),
    ) {
        let hex = blake3::hash(&payload).to_hex().to_string();
        let valid_pin = format!("blake3:{hex}");

        let mut entries = BTreeMap::new();
        entries.insert(
            valid_pin.clone(),
            (make_manifest("url-lib", &valid_pin, Vec::new()), Vec::new()),
        );
        let reg = MapRegistry { entries };

        let url_req = make_request(
            &valid_pin,
            ImportSource::Url {
                url: "https://example.invalid/url-lib.roc".to_owned(),
            },
        );
        let ok_rec = resolve_import_with_url_bytes(&reg, &url_req, None, &payload);
        prop_assert!(ok_rec.is_ok());
        if let Ok(rec) = ok_rec {
            prop_assert!(!rec.declared_only);
            prop_assert_eq!(rec.outcome, ResolutionOutcome::Resolved);
        }

        let reg_req = make_request(&valid_pin, ImportSource::Registry);
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &reg_req, None, &payload),
            Err(UrlPinError::NotUrlImport)
        );

        let upper_req = make_request(
            &format!("blake3:{}", hex.to_uppercase()),
            ImportSource::Url {
                url: "https://example.invalid/url-lib.roc".to_owned(),
            },
        );
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &upper_req, None, &payload),
            Err(UrlPinError::InvalidPin)
        );

        let mut tampered = payload;
        tampered.push(extra_byte);
        prop_assert_eq!(
            resolve_import_with_url_bytes(&reg, &url_req, None, &tampered),
            Err(UrlPinError::DigestMismatch)
        );
    }
}
