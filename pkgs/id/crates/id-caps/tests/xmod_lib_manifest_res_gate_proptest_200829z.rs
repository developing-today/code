//! Cross-module property-based tests for the `library_manifest` x `library_resolution` x `library_gate` seam.
//!
//! Run telemetry:
//! - Model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): `2026-12-23T20:08:29Z`
//! - Timestamp (`America/Chicago`): `2026-12-23T14:08:29-06:00`
//! - Seed: `Gemini|2026-12-23T20:08:29Z|2026-12-23T14:08:29-06:00`

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_gate::{GateInputs, GateOutcome, check_import};
use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest};
use id_caps::library_resolution::{
    ImportRequest, ImportSource, ManifestRegistry, RegistryEntry, ResolutionOutcome,
    resolve_import,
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

fn render_manifest_kdl(name: &str, version: &str, hash: &str, reqs: &[&str]) -> String {
    let platform_block = if reqs.is_empty() {
        String::new()
    } else {
        let mut lines = String::from("    platform {\n");
        for req in reqs {
            lines.push_str(&format!("        requires \"{req}\"\n"));
        }
        lines.push_str("    }\n");
        lines
    };
    format!(
        "library \"{name}\" version=\"{version}\" {{\n\
         \x20   kind \"source-library\"\n\
         \x20   build-mode \"compile-in\"\n\
         \x20   hash \"{hash}\"\n\
         \x20   license \"MIT\"\n\
         {platform_block}}}\n"
    )
}

proptest! {
    #[test]
    fn prop_pure_library_resolves_and_passes_gate(
        lib_name in "[a-z][a-z0-9-]{1,12}",
        major in 0_u32..=9_u32,
        minor in 0_u32..=20_u32,
        patch in 0_u32..=20_u32,
        hash_suffix in "[0-9a-f]{4,12}",
    ) {
        let version = format!("{major}.{minor}.{patch}");
        let hash = format!("blake3:{hash_suffix}");
        let kdl = render_manifest_kdl(&lib_name, &version, &hash, &[]);

        let Ok(manifest) = LibraryManifest::parse(&kdl) else {
            prop_assert!(false, "valid pure KDL manifest should parse");
            return Ok(());
        };
        prop_assert!(manifest.is_pure());
        prop_assert!(manifest.is_structurally_pure(&PROVIDER_REGISTRY));
        prop_assert_eq!(manifest.kind, LibraryKind::SourceLibrary);
        prop_assert_eq!(manifest.build_mode, BuildMode::CompileIn);

        let mut entries = BTreeMap::new();
        entries.insert(hash.clone(), (manifest, Vec::new()));
        let registry = MapRegistry { entries };

        let req = ImportRequest {
            importing_world: "host-world".to_owned(),
            library_name: lib_name,
            library_version: version,
            manifest_hash: hash,
            source: ImportSource::Registry,
        };
        let record = resolve_import(&registry, &req, None);
        prop_assert_eq!(&record.outcome, &ResolutionOutcome::Resolved);
        prop_assert!(record.transitive_requirements.is_empty());

        let inputs = GateInputs {
            platform_surface: BTreeSet::new(),
            world_requested: BTreeSet::new(),
            discovered_used: BTreeSet::new(),
            discovered_used_certified: true,
            require_checked: true,
        };
        let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
        prop_assert_eq!(verdict.outcome, GateOutcome::Accepted);
    }

    #[test]
    fn prop_missing_registry_entry_refuses_resolution_and_gate(
        lib_name in "[a-z][a-z0-9-]{1,12}",
        hash_suffix in "[0-9a-f]{4,12}",
    ) {
        let registry = MapRegistry {
            entries: BTreeMap::new(),
        };
        let req = ImportRequest {
            importing_world: "host-world".to_owned(),
            library_name: lib_name,
            library_version: "1.0.0".to_owned(),
            manifest_hash: format!("blake3:{hash_suffix}"),
            source: ImportSource::Registry,
        };
        let record = resolve_import(&registry, &req, None);
        prop_assert!(matches!(record.outcome, ResolutionOutcome::Refused(_)));

        let inputs = GateInputs {
            platform_surface: BTreeSet::new(),
            world_requested: BTreeSet::new(),
            discovered_used: BTreeSet::new(),
            discovered_used_certified: true,
            require_checked: true,
        };
        let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
        prop_assert!(matches!(verdict.outcome, GateOutcome::ResolutionRefused(_)));
    }

    #[test]
    fn prop_uncertified_discovery_fails_closed_at_gate(
        lib_name in "[a-z][a-z0-9-]{1,12}",
        hash_suffix in "[0-9a-f]{4,12}",
    ) {
        let hash = format!("blake3:{hash_suffix}");
        let kdl = render_manifest_kdl(&lib_name, "1.0.0", &hash, &[]);
        let Ok(manifest) = LibraryManifest::parse(&kdl) else {
            prop_assert!(false, "valid KDL manifest should parse");
            return Ok(());
        };
        let mut entries = BTreeMap::new();
        entries.insert(hash.clone(), (manifest, Vec::new()));
        let registry = MapRegistry { entries };

        let req = ImportRequest {
            importing_world: "host-world".to_owned(),
            library_name: lib_name,
            library_version: "1.0.0".to_owned(),
            manifest_hash: hash,
            source: ImportSource::Registry,
        };
        let record = resolve_import(&registry, &req, None);
        prop_assert_eq!(&record.outcome, &ResolutionOutcome::Resolved);

        let inputs = GateInputs {
            platform_surface: BTreeSet::new(),
            world_requested: BTreeSet::new(),
            discovered_used: BTreeSet::new(),
            discovered_used_certified: false,
            require_checked: true,
        };
        let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
        prop_assert!(matches!(verdict.outcome, GateOutcome::Refused(_)));
    }

    #[test]
    fn prop_registry_entry_debug_and_equality_roundtrip(
        lib_name in "[a-z][a-z0-9-]{1,12}",
        hash_suffix in "[0-9a-f]{4,12}",
    ) {
        let hash = format!("blake3:{hash_suffix}");
        let kdl = render_manifest_kdl(&lib_name, "1.0.0", &hash, &[]);
        let Ok(manifest) = LibraryManifest::parse(&kdl) else {
            prop_assert!(false, "valid KDL manifest should parse");
            return Ok(());
        };
        let deps = vec![format!("blake3:dep{hash_suffix}")];
        let entry = RegistryEntry {
            manifest: &manifest,
            dependencies: deps.as_slice(),
        };
        let copied = entry;
        prop_assert_eq!(entry, copied);
        let debug_text = format!("{entry:?}");
        prop_assert!(debug_text.contains(&lib_name));
    }
}
