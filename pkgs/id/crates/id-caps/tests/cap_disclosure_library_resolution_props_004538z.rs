//! Property-based tests for `cap_disclosure` and `library_resolution` (Run 004538z).
//!
//! Static-audit verified; covers `CapabilityDisclosure::from_scan` unknown-state
//! invariants, `ReleaseCapabilityDisclosure::from_bound_scan` hex-digest and
//! target-mismatch refusal, and `resolve_import` missing/acyclic/cycle behavior.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_disclosure::{
    BoundCapabilityScan, CapabilityDisclosure, ReleaseAuditTarget, ReleaseCapabilityDisclosure,
    ReleaseDisclosureError,
};
use id_caps::library_manifest::LibraryManifest;
use id_caps::library_resolution::{
    ImportRequest, ImportSource, ManifestRegistry, RegistryEntry, ResolutionRefusal,
    resolve_import,
};
use id_caps::used_caps::UsedCaps;
use proptest::prelude::*;

struct MapRegistry {
    entries: BTreeMap<String, (LibraryManifest, Vec<String>)>,
}

impl ManifestRegistry for MapRegistry {
    fn entry(&self, manifest_hash: &str) -> Option<RegistryEntry<'_>> {
        self.entries.get(manifest_hash).map(|(manifest, deps)| RegistryEntry {
            manifest,
            dependencies: deps.as_slice(),
        })
    }
}

fn parse_lib(name: &str, hash: &str, req: Option<&str>) -> Result<LibraryManifest, String> {
    let platform = match req {
        Some(cap) => format!("    platform {{\n        requires \"{cap}\"\n    }}\n"),
        None => String::new(),
    };
    let kdl = format!(
        "library \"{name}\" version=\"1.0.0\" {{\n    kind \"source-library\"\n    build-mode \"compile-in\"\n    hash \"{hash}\"\n    license \"MIT\"\n{platform}}}\n"
    );
    LibraryManifest::parse(&kdl).map_err(|e| format!("kdl parse failed: {e}"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn cap_disclosure_unknown_and_target_mismatch_invariants(
        rel_byte in any::<u8>(),
        prog_byte in any::<u8>(),
        other_byte in any::<u8>(),
        caps in prop::collection::btree_set("[a-z]{2,5}\\.[a-z]{2,5}", 0..5),
    ) {
        match CapabilityDisclosure::from_scan(caps.clone(), None) {
            Ok(disc) => {
                prop_assert!(disc.is_unknown());
                prop_assert!(!disc.is_certified());
                prop_assert!(disc.certified_used().is_none());
                prop_assert_eq!(disc.requested_caps(), &caps);
                prop_assert!(!disc.state_name().is_empty());
            }
            Err(err) => {
                prop_assert!(false, "expected unknown disclosure, got: {}", err.code());
            }
        }

        let target = ReleaseAuditTarget {
            release: [rel_byte; 32],
            program: [prog_byte; 32],
        };
        match ReleaseCapabilityDisclosure::from_bound_scan(target, caps.clone(), None) {
            Ok(rel_disc) => {
                prop_assert_eq!(rel_disc.release_blake3().len(), 64);
                prop_assert_eq!(rel_disc.program_blake3().len(), 64);
                prop_assert!(rel_disc.analyzer_blake3().is_none());
                prop_assert!(!rel_disc.format_name().is_empty());
                prop_assert!(rel_disc.disclosure().is_unknown());
            }
            Err(err) => {
                prop_assert!(false, "expected release disclosure, got: {}", err.code());
            }
        }

        if other_byte != rel_byte {
            let wrong_target = ReleaseAuditTarget {
                release: [other_byte; 32],
                program: [prog_byte; 32],
            };
            let used = UsedCaps::certified(BTreeSet::new());
            let bound = BoundCapabilityScan {
                target: wrong_target,
                analyzer: [9u8; 32],
                used: &used,
            };
            let res = ReleaseCapabilityDisclosure::from_bound_scan(target, caps, Some(bound));
            prop_assert_eq!(res, Err(ReleaseDisclosureError::TargetMismatch));
        }
    }

    #[test]
    fn library_resolution_missing_acyclic_and_cycle_invariants(
        root_name in "[a-z][a-z0-9]{2,8}",
        leaf_name in "[a-z][a-z0-9]{2,8}",
        leaf_has_req in any::<bool>(),
    ) {
        let root_hash = format!("blake3:root-{root_name}");
        let leaf_hash = format!("blake3:leaf-{leaf_name}");

        let empty_reg = MapRegistry {
            entries: BTreeMap::new(),
        };
        let req = ImportRequest {
            importing_world: String::from("world.prop"),
            library_name: root_name.clone(),
            library_version: String::from("1.0.0"),
            manifest_hash: root_hash.clone(),
            source: ImportSource::Registry,
        };
        let missing = resolve_import(&empty_reg, &req, None);
        prop_assert!(!missing.is_resolved());
        prop_assert!(missing.refusal().is_some());

        let root_m = match parse_lib(&root_name, &root_hash, None) {
            Ok(m) => m,
            Err(msg) => {
                prop_assert!(false, "{}", msg);
                return Ok(());
            }
        };
        let leaf_m = match parse_lib(
            &leaf_name,
            &leaf_hash,
            if leaf_has_req { Some("time.now") } else { None },
        ) {
            Ok(m) => m,
            Err(msg) => {
                prop_assert!(false, "{}", msg);
                return Ok(());
            }
        };

        let mut acyclic_entries = BTreeMap::new();
        acyclic_entries.insert(root_hash.clone(), (root_m.clone(), vec![leaf_hash.clone()]));
        acyclic_entries.insert(leaf_hash.clone(), (leaf_m.clone(), Vec::new()));
        let acyclic_reg = MapRegistry {
            entries: acyclic_entries,
        };

        let resolved = resolve_import(&acyclic_reg, &req, None);
        prop_assert!(resolved.is_resolved());
        prop_assert_eq!(resolved.closure_len(), 2);
        prop_assert_eq!(resolved.is_pure(), !leaf_has_req);
        prop_assert_eq!(resolved.requires("time.now"), leaf_has_req);

        // Cycle root -> leaf -> root must be refused with Cycle.
        let mut cycle_entries = BTreeMap::new();
        cycle_entries.insert(root_hash.clone(), (root_m, vec![leaf_hash.clone()]));
        cycle_entries.insert(leaf_hash, (leaf_m, vec![root_hash]));
        let cycle_reg = MapRegistry {
            entries: cycle_entries,
        };

        let cyclic = resolve_import(&cycle_reg, &req, None);
        prop_assert!(!cyclic.is_resolved());
        prop_assert!(matches!(cyclic.refusal(), Some(ResolutionRefusal::Cycle { .. })));
    }
}
