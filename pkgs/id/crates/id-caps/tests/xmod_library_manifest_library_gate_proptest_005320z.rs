//! Cross-module property-based tests for `library_manifest` and `library_gate`.
//!
//! Run telemetry:
//! - Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): 2026-12-27T00:53:20Z
//! - Timestamp (America/Chicago): 2026-12-26T18:53:20-06:00
//! - Randomization seed: `Gemini|2026-12-27T00:53:20Z|2026-12-26T18:53:20-06:00`
//! - Refs: #4403, #25105

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_gate::{
    GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest};
use id_caps::library_resolution::{
    CheckedSurface, ImportRequest, ImportSource, ManifestRegistry, RegistryEntry, resolve_import,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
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

fn catalog_pool() -> Vec<(&'static str, u32)> {
    PROVIDER_REGISTRY
        .ordered_names()
        .into_iter()
        .take(12)
        .filter_map(|name| {
            PROVIDER_REGISTRY
                .get(name)
                .map(|entry| (name, entry.version))
        })
        .collect()
}

fn render_manifest(
    name: &str,
    version: &str,
    kind: LibraryKind,
    build_mode: BuildMode,
    hash: &str,
    reqs: &[(&str, Option<u32>)],
    source_url: Option<&str>,
) -> String {
    let mut out = format!(
        "library \"{name}\" version=\"{version}\" {{\n    kind \"{}\"\n    build-mode \"{}\"\n    hash \"{hash}\"\n    license \"MIT\"\n",
        kind.as_str(),
        build_mode.as_str(),
    );
    if let Some(url) = source_url {
        out.push_str(&format!("    source url=\"{url}\"\n"));
    }
    if !reqs.is_empty() {
        out.push_str("    platform {\n");
        for (req_name, pin) in reqs {
            if let Some(v) = pin {
                out.push_str(&format!("        requires \"{req_name}\" version={v}\n"));
            } else {
                out.push_str(&format!("        requires \"{req_name}\"\n"));
            }
        }
        out.push_str("    }\n");
    }
    out.push_str("}\n");
    out
}

fn subset_with_pins_strategy() -> impl Strategy<Value = Vec<(usize, bool)>> {
    let pool_len = catalog_pool().len();
    prop::collection::btree_map(0..pool_len, any::<bool>(), 0..=6)
        .prop_map(|m| m.into_iter().collect())
}

proptest! {
    #[test]
    fn prop_parsed_manifest_accepted_when_surface_and_world_cover_requirements(
        selected in subset_with_pins_strategy(),
        used_mask in prop::collection::vec(any::<bool>(), 6),
    ) {
        let pool = catalog_pool();
        let reqs: Vec<(&str, Option<u32>)> = selected
            .iter()
            .map(|&(idx, pinned)| {
                let (name, ver) = pool[idx];
                (name, if pinned { Some(ver) } else { None })
            })
            .collect();
        let hash = "blake3:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let text = render_manifest(
            "demo-lib",
            "1.0.0",
            LibraryKind::SourceLibrary,
            BuildMode::CompileIn,
            hash,
            &reqs,
            None,
        );

        let parsed = LibraryManifest::parse(&text);
        prop_assert!(parsed.is_ok(), "valid KDL manifest must parse: {:?}", parsed.err());
        let Ok(manifest) = parsed else {
            return Ok(());
        };

        prop_assert_eq!(manifest.is_pure(), reqs.is_empty());
        prop_assert!(!manifest.is_url_library());
        let expected_names: BTreeSet<&str> = reqs.iter().map(|(n, _)| *n).collect();
        prop_assert_eq!(manifest.requirement_names(), expected_names);
        for &(name, pin) in &reqs {
            prop_assert!(manifest.requires(name));
            prop_assert_eq!(manifest.pinned_version(name), pin);
        }

        let mut entries = BTreeMap::new();
        entries.insert(hash.to_owned(), (manifest, Vec::new()));
        let registry = MapRegistry { entries };
        let request = ImportRequest {
            importing_world: "world-alpha".to_owned(),
            library_name: "demo-lib".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: hash.to_owned(),
            source: ImportSource::Registry,
        };
        let record = resolve_import(
            &registry,
            &request,
            Some(CheckedSurface {
                platform: "web".to_owned(),
                catalog_version: "1".to_owned(),
            }),
        );
        prop_assert!(record.is_resolved());
        prop_assert_eq!(record.is_pure(), reqs.is_empty());

        let all_names: BTreeSet<String> = reqs.iter().map(|(n, _)| (*n).to_owned()).collect();
        let discovered_used: BTreeSet<String> = reqs
            .iter()
            .enumerate()
            .filter_map(|(i, (n, _))| {
                if used_mask.get(i).copied().unwrap_or(false) {
                    Some((*n).to_owned())
                } else {
                    None
                }
            })
            .collect();

        let inputs = GateInputs {
            platform_surface: all_names.clone(),
            world_requested: all_names,
            discovered_used,
            discovered_used_certified: true,
            require_checked: true,
        };
        let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
        prop_assert_eq!(verdict.outcome, GateOutcome::Accepted);
        prop_assert!(verdict.diagnostic.is_none());
    }

    #[test]
    fn prop_gate_refuses_not_on_platform_and_not_requested_exhaustively(
        selected in prop::collection::btree_map(0..12usize, any::<bool>(), 1..=6),
        drop_from_platform in any::<bool>(),
        drop_from_world in any::<bool>(),
    ) {
        prop_assume!(drop_from_platform || drop_from_world);
        let pool = catalog_pool();
        let reqs: Vec<(&str, Option<u32>)> = selected
            .into_iter()
            .filter(|&(idx, _)| idx < pool.len())
            .map(|(idx, pinned)| {
                let (name, ver) = pool[idx];
                (name, if pinned { Some(ver) } else { None })
            })
            .collect();
        prop_assume!(!reqs.is_empty());

        let hash = "blake3:fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
        let text = render_manifest(
            "gated-lib",
            "2.0.0",
            LibraryKind::DllLibrary,
            BuildMode::Dll,
            hash,
            &reqs,
            None,
        );
        let Ok(manifest) = LibraryManifest::parse(&text) else {
            prop_assert!(false, "expected valid dll-library manifest");
            return Ok(());
        };

        let mut entries = BTreeMap::new();
        entries.insert(hash.to_owned(), (manifest, Vec::new()));
        let registry = MapRegistry { entries };
        let request = ImportRequest {
            importing_world: "world-beta".to_owned(),
            library_name: "gated-lib".to_owned(),
            library_version: "2.0.0".to_owned(),
            manifest_hash: hash.to_owned(),
            source: ImportSource::Upload,
        };
        let record = resolve_import(&registry, &request, None);

        let all_names: BTreeSet<String> = reqs.iter().map(|(n, _)| (*n).to_owned()).collect();
        let platform_surface = if drop_from_platform {
            BTreeSet::new()
        } else {
            all_names.clone()
        };
        let world_requested = if drop_from_world {
            BTreeSet::new()
        } else {
            all_names.clone()
        };

        let inputs = GateInputs {
            platform_surface,
            world_requested,
            discovered_used: BTreeSet::new(),
            discovered_used_certified: true,
            require_checked: false,
        };
        let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
        let expected_sorted: Vec<String> = all_names.into_iter().collect();

        match &verdict.outcome {
            GateOutcome::Refused(failures) => {
                if drop_from_platform {
                    let found = failures
                        .iter()
                        .find(|f| f.subreason == GateSubreason::NotOnPlatform);
                    prop_assert!(found.is_some());
                    if let Some(f) = found {
                        let names: Vec<String> =
                            f.excess.iter().map(|e| e.name.clone()).collect();
                        prop_assert_eq!(names, expected_sorted.clone());
                    }
                }
                if drop_from_world {
                    let found = failures
                        .iter()
                        .find(|f| f.subreason == GateSubreason::NotRequested);
                    prop_assert!(found.is_some());
                    if let Some(f) = found {
                        let names: Vec<String> =
                            f.excess.iter().map(|e| e.name.clone()).collect();
                        prop_assert_eq!(names, expected_sorted);
                    }
                }
            }
            other => {
                prop_assert!(false, "expected GateOutcome::Refused, got {:?}", other);
            }
        }
        prop_assert!(verdict.diagnostic.is_some());
        if let Some(diag) = verdict.diagnostic {
            prop_assert_eq!(diag.code, IMPORT_REQUIREMENT_UNMET);
            prop_assert_eq!(diag.library_name, "gated-lib");
        }
    }

    #[test]
    fn prop_gate_refuses_uncertified_or_undeclared_used_capabilities(
        undeclared_idx in 0..12usize,
        certified in any::<bool>(),
        inject_undeclared in any::<bool>(),
    ) {
        prop_assume!(!certified || inject_undeclared);
        let pool = catalog_pool();
        let (extra_name, _) = pool[undeclared_idx % pool.len()];

        let hash = "blake3:1111111111111111111111111111111111111111111111111111111111111111";
        let text = render_manifest(
            "pure-lib",
            "0.1.0",
            LibraryKind::SourceLibrary,
            BuildMode::Dual,
            hash,
            &[],
            None,
        );
        let Ok(manifest) = LibraryManifest::parse(&text) else {
            prop_assert!(false, "expected valid pure manifest");
            return Ok(());
        };
        prop_assert!(manifest.is_pure());

        let mut entries = BTreeMap::new();
        entries.insert(hash.to_owned(), (manifest, Vec::new()));
        let registry = MapRegistry { entries };
        let request = ImportRequest {
            importing_world: "world-gamma".to_owned(),
            library_name: "pure-lib".to_owned(),
            library_version: "0.1.0".to_owned(),
            manifest_hash: hash.to_owned(),
            source: ImportSource::Registry,
        };
        let record = resolve_import(&registry, &request, None);

        let mut discovered_used = BTreeSet::new();
        let mut world_requested = BTreeSet::new();
        if inject_undeclared {
            discovered_used.insert(extra_name.to_owned());
            world_requested.insert(extra_name.to_owned());
        }

        let inputs = GateInputs {
            platform_surface: world_requested.clone(),
            world_requested,
            discovered_used,
            discovered_used_certified: certified,
            require_checked: false,
        };
        let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
        match verdict.outcome {
            GateOutcome::Refused(failures) => {
                let has_uncertified = failures
                    .iter()
                    .any(|f| f.subreason == GateSubreason::UncertifiedUsedSet);
                let has_mismatch = failures
                    .iter()
                    .any(|f| f.subreason == GateSubreason::DeclarationMismatch);
                prop_assert_eq!(has_uncertified, !certified);
                prop_assert_eq!(has_mismatch, inject_undeclared);
            }
            other => {
                prop_assert!(false, "expected refusal, got {:?}", other);
            }
        }
    }

    #[test]
    fn prop_url_library_declared_only_respects_require_checked(
        require_checked in any::<bool>(),
    ) {
        let hash = "blake3:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let url = "https://example.invalid/libs/url-lib-1.0.0.tar";
        let text = render_manifest(
            "url-lib",
            "1.0.0",
            LibraryKind::UrlLibrary,
            BuildMode::CompileIn,
            hash,
            &[],
            Some(url),
        );
        let Ok(manifest) = LibraryManifest::parse(&text) else {
            prop_assert!(false, "expected valid url-library manifest");
            return Ok(());
        };
        prop_assert!(manifest.is_url_library());
        prop_assert_eq!(manifest.source_url.as_deref(), Some(url));

        let mut entries = BTreeMap::new();
        entries.insert(hash.to_owned(), (manifest, Vec::new()));
        let registry = MapRegistry { entries };
        let request = ImportRequest {
            importing_world: "world-delta".to_owned(),
            library_name: "url-lib".to_owned(),
            library_version: "1.0.0".to_owned(),
            manifest_hash: hash.to_owned(),
            source: ImportSource::Url {
                url: url.to_owned(),
            },
        };
        let record = resolve_import(&registry, &request, None);
        prop_assert!(record.declared_only);

        let inputs = GateInputs {
            platform_surface: BTreeSet::new(),
            world_requested: BTreeSet::new(),
            discovered_used: BTreeSet::new(),
            discovered_used_certified: true,
            require_checked,
        };
        let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
        if require_checked {
            match verdict.outcome {
                GateOutcome::Refused(failures) => {
                    prop_assert!(failures
                        .iter()
                        .any(|f| f.subreason == GateSubreason::UnverifiedProvenance));
                }
                other => {
                    prop_assert!(false, "expected UnverifiedProvenance refusal, got {:?}", other);
                }
            }
        } else {
            prop_assert_eq!(verdict.outcome, GateOutcome::Accepted);
        }
    }
}
