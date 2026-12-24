//! Cross-module property-based tests for `library_attach`, `library_gate`,
//! and `library_resolution` invariants in `id-caps`.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::LibraryVersion;
use id_caps::library_gate::{GateInputs, GateOutcome, GateSubreason, check_import};
use id_caps::library_manifest::LibraryManifest;
use id_caps::library_resolution::{
    CheckedSurface, ImportRequest, ImportSource, ManifestRegistry, RegistryEntry,
    ResolutionOutcome, ResolutionRefusal, resolve_import,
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
            .map(|(manifest, dependencies)| RegistryEntry {
                manifest,
                dependencies: dependencies.as_slice(),
            })
    }
}

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,16}".prop_map(String::from)
}

proptest! {
    #[test]
    fn library_version_parse_display_roundtrip_and_ordering(
        a_maj in 0u64..=100,
        a_min in 0u64..=100,
        a_pat in 0u64..=100,
        b_maj in 0u64..=100,
        b_min in 0u64..=100,
        b_pat in 0u64..=100,
    ) {
        let va = LibraryVersion {
            major: a_maj,
            minor: a_min,
            patch: a_pat,
        };
        let vb = LibraryVersion {
            major: b_maj,
            minor: b_min,
            patch: b_pat,
        };
        let s = va.to_string();
        prop_assert_eq!(LibraryVersion::parse(&s), Ok(va));
        prop_assert_eq!(va.cmp(&vb), (a_maj, a_min, a_pat).cmp(&(b_maj, b_min, b_pat)));

        // Malformed versions fail closed.
        prop_assert!(LibraryVersion::parse("").is_err());
        prop_assert!(LibraryVersion::parse("1.2.3.4").is_err());
        prop_assert!(LibraryVersion::parse("1.two.3").is_err());
    }

    #[test]
    fn library_resolution_and_gate_accept_cycle_and_uncertified_boundaries(
        lib_name in ident_strategy(),
        world_name in ident_strategy(),
        hash_hex in "[0-9a-f]{8,20}",
        certified in any::<bool>(),
    ) {
        let manifest_hash = format!("blake3:{hash_hex}");
        let kdl = format!(
            "library \"{lib_name}\" version=\"1.0.0\" {{\n    kind \"source-library\"\n    build-mode \"compile-in\"\n    hash \"{manifest_hash}\"\n    license \"MIT\"\n}}\n"
        );
        let parsed = LibraryManifest::parse(&kdl);
        prop_assert!(parsed.is_ok());
        if let Ok(manifest) = parsed {
            let mut entries = BTreeMap::new();
            entries.insert(manifest_hash.clone(), (manifest.clone(), Vec::new()));
            let reg = MapRegistry { entries };

            let req = ImportRequest {
                importing_world: world_name.clone(),
                library_name: lib_name.clone(),
                library_version: "1.0.0".to_owned(),
                manifest_hash: manifest_hash.clone(),
                source: ImportSource::Registry,
            };
            let surface = Some(CheckedSurface {
                platform: "roc-world".to_owned(),
                catalog_version: "1".to_owned(),
            });

            let record = resolve_import(&reg, &req, surface.clone());
            prop_assert!(matches!(record.outcome, ResolutionOutcome::Resolved { .. }), "expected Resolved");

            let inputs = GateInputs {
                platform_surface: BTreeSet::new(),
                world_requested: BTreeSet::new(),
                discovered_used: BTreeSet::new(),
                discovered_used_certified: certified,
                require_checked: true,
            };
            let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
            if certified {
                prop_assert_eq!(verdict.outcome, GateOutcome::Accepted);
            } else {
                let has_uncertified = match &verdict.outcome {
                    GateOutcome::Refused(failures) => failures
                        .iter()
                        .any(|f| f.subreason == GateSubreason::UncertifiedUsedSet),
                    _ => false,
                };
                prop_assert!(has_uncertified);
            }

            // Self-cycle is refused by resolver and propagated by gate as ResolutionRefused.
            let mut cycle_entries = BTreeMap::new();
            cycle_entries.insert(manifest_hash.clone(), (manifest, vec![manifest_hash]));
            let cycle_reg = MapRegistry { entries: cycle_entries };
            let cycle_record = resolve_import(&cycle_reg, &req, surface);
            prop_assert!(matches!(
                cycle_record.outcome,
                ResolutionOutcome::Refused(ResolutionRefusal::Cycle { .. })
            ), "expected Cycle");
            let cycle_verdict = check_import(&cycle_record, &PROVIDER_REGISTRY, &inputs);
            prop_assert!(matches!(
                cycle_verdict.outcome,
                GateOutcome::ResolutionRefused(ResolutionRefusal::Cycle { .. })
            ), "expected Cycle");
        }
    }
}
