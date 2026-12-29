//! Cross-module property-based tests for `library_attach` and `library_resolution`.
//!
//! Run telemetry:
//! - Model: Gemini (runtime exposes only generic name `Gemini`)
//! - Timestamp: 2026-12-26T06:14:37Z (UTC) / 2026-12-26T00:14:37-06:00 (America/Chicago)
//! - Seed: `Gemini|2026-12-26T06:14:37Z|2026-12-26T00:14:37-06:00`

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;

use id_caps::library_attach::LibraryVersion;
use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest, PlatformRequirement};
use id_caps::library_resolution::{
    CheckedSurface, ImportRequest, ImportSource, ManifestRegistry, RegistryEntry,
    ResolutionRefusal, resolve_import,
};
use proptest::prelude::*;

fn make_manifest(name: &str, hash: &str, reqs: &[(&str, Option<u32>)]) -> LibraryManifest {
    LibraryManifest {
        name: name.to_owned(),
        version: "1.0.0".to_owned(),
        kind: LibraryKind::SourceLibrary,
        build_mode: BuildMode::CompileIn,
        hash: hash.to_owned(),
        license: "MIT".to_owned(),
        requirements: reqs
            .iter()
            .map(|(n, pin)| PlatformRequirement {
                name: (*n).to_owned(),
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
struct MapRegistry {
    manifests: HashMap<String, LibraryManifest>,
    deps: HashMap<String, Vec<String>>,
}

impl MapRegistry {
    fn insert(&mut self, manifest: LibraryManifest, deps: &[&str]) {
        self.deps.insert(
            manifest.hash.clone(),
            deps.iter().map(|s| (*s).to_owned()).collect(),
        );
        self.manifests.insert(manifest.hash.clone(), manifest);
    }
}

impl ManifestRegistry for MapRegistry {
    fn entry(&self, manifest_hash: &str) -> Option<RegistryEntry<'_>> {
        let manifest = self.manifests.get(manifest_hash)?;
        let dependencies = self.deps.get(manifest_hash).map_or(&[][..], Vec::as_slice);
        Some(RegistryEntry {
            manifest,
            dependencies,
        })
    }
}

fn surface() -> CheckedSurface {
    CheckedSurface {
        platform: "id-std".to_owned(),
        catalog_version: "1".to_owned(),
    }
}

fn import_req(hash: &str) -> ImportRequest {
    ImportRequest {
        importing_world: "world:alpha".to_owned(),
        library_name: "root".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: hash.to_owned(),
        source: ImportSource::Registry,
    }
}

proptest! {
    #[test]
    fn library_version_display_parse_roundtrip_and_short_forms(
        major in any::<u64>(),
        minor in any::<u64>(),
        patch in any::<u64>(),
    ) {
        let v = LibraryVersion { major, minor, patch };
        let rendered = v.to_string();
        prop_assert_eq!(LibraryVersion::parse(&rendered).unwrap(), v);

        let major_only = LibraryVersion::parse(&format!("{major}")).unwrap();
        prop_assert_eq!(major_only, LibraryVersion { major, minor: 0, patch: 0 });

        let major_minor = LibraryVersion::parse(&format!("{major}.{minor}")).unwrap();
        prop_assert_eq!(major_minor, LibraryVersion { major, minor, patch: 0 });
    }

    #[test]
    fn library_version_rejects_malformed_inputs(
        major in 0u64..10_000,
        minor in 0u64..10_000,
        patch in 0u64..10_000,
        extra in 0u64..10_000,
    ) {
        prop_assert!(LibraryVersion::parse("").is_err());
        let four_part = format!("{major}.{minor}.{patch}.{extra}");
        prop_assert!(LibraryVersion::parse(&four_part).is_err());
        let empty_segment = format!("{major}..{patch}");
        prop_assert!(LibraryVersion::parse(&empty_segment).is_err());
        let v_prefixed = format!("v{major}.{minor}.{patch}");
        prop_assert!(LibraryVersion::parse(&v_prefixed).is_err());
        let suffixed = format!("{major}.{minor}.{patch}-rc1");
        prop_assert!(LibraryVersion::parse(&suffixed).is_err());
    }

    #[test]
    fn resolve_import_succeeds_for_acyclic_dag_and_merges_compatible_pins(
        pin in 1u32..1000,
        use_pin_on_leaf in any::<bool>(),
    ) {
        let mut reg = MapRegistry::default();
        let leaf_pin = if use_pin_on_leaf { Some(pin) } else { None };
        reg.insert(make_manifest("leaf", "h-leaf", &[("time.now", leaf_pin)]), &[]);
        reg.insert(make_manifest("root", "h-root", &[("time.now", Some(pin))]), &["h-leaf"]);

        let record = resolve_import(&reg, &import_req("h-root"), Some(surface()));
        prop_assert!(record.is_resolved());
        prop_assert_eq!(record.refusal(), None);
        prop_assert_eq!(record.closure_len(), 2);
        prop_assert!(!record.is_pure());
        prop_assert!(record.requires("time.now"));
        prop_assert_eq!(record.pinned_version("time.now"), Some(pin));
    }

    #[test]
    fn resolve_import_refuses_pin_conflict_cycle_and_unknown_manifest(
        pin_a in 1u32..500,
        delta in 1u32..500,
    ) {
        let pin_b = pin_a + delta;
        let mut conflict_reg = MapRegistry::default();
        conflict_reg.insert(make_manifest("leaf", "h-leaf", &[("kv.read", Some(pin_b))]), &[]);
        conflict_reg.insert(make_manifest("root", "h-root", &[("kv.read", Some(pin_a))]), &["h-leaf"]);

        let rec = resolve_import(&conflict_reg, &import_req("h-root"), Some(surface()));
        prop_assert!(!rec.is_resolved());
        prop_assert!(
            matches!(
                rec.refusal(),
                Some(ResolutionRefusal::PinConflict { name, pins })
                    if name == "kv.read" && pins == &vec![pin_a, pin_b]
            ),
            "expected PinConflict"
        );

        let mut cycle_reg = MapRegistry::default();
        cycle_reg.insert(make_manifest("a", "h-a", &[]), &["h-b"]);
        cycle_reg.insert(make_manifest("b", "h-b", &[]), &["h-a"]);
        let cyc = resolve_import(&cycle_reg, &import_req("h-a"), Some(surface()));
        prop_assert!(
            matches!(cyc.refusal(), Some(ResolutionRefusal::Cycle { .. })),
            "expected Cycle"
        );

        let empty_reg = MapRegistry::default();
        let missing = resolve_import(&empty_reg, &import_req("h-missing"), Some(surface()));
        prop_assert_eq!(
            missing.refusal(),
            Some(&ResolutionRefusal::UnknownManifest {
                hash: "h-missing".to_owned(),
            })
        );
    }
}
