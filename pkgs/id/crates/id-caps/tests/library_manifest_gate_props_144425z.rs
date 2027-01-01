//! Property-based tests for `library_manifest` KDL parsing/purity invariants
//! and `library_gate` import gating/refusal diagnostics (run `144425z`).
//!
//! Refs #4403, #25105.

use std::collections::BTreeSet;

use id_caps::library_gate::{
    GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest, PlatformRequirement};
use id_caps::library_resolution::{
    CheckedSurface, ImportSource, ResolutionOutcome, ResolutionRecord,
};
use id_caps::world_caps::{PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY};
use proptest::prelude::*;

fn make_record(requirements: Vec<PlatformRequirement>, declared_only: bool) -> ResolutionRecord {
    ResolutionRecord {
        importing_world: "prop-world".to_owned(),
        library_name: "prop-lib".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "blake3:abc123".to_owned(),
        source: ImportSource::Registry,
        declared_only,
        closure: Vec::new(),
        transitive_requirements: requirements,
        checked_surface: Some(CheckedSurface {
            platform: "prop-platform".to_owned(),
            catalog_version: "2026-12".to_owned(),
        }),
        outcome: ResolutionOutcome::Resolved,
    }
}

proptest! {
    #[test]
    fn pure_manifest_without_platform_block_parses_cleanly_and_is_pure(
        name in "[a-z][a-z0-9-]{1,16}",
        major in 0u32..10,
        minor in 0u32..20,
        patch in 0u32..50,
        is_dll in any::<bool>(),
    ) {
        let (kind_str, mode_str, expected_kind, expected_mode) = if is_dll {
            ("dll-library", "dll", LibraryKind::DllLibrary, BuildMode::Dll)
        } else {
            ("source-library", "compile-in", LibraryKind::SourceLibrary, BuildMode::CompileIn)
        };
        let text = format!(
            "library \"{name}\" version=\"{major}.{minor}.{patch}\" {{\n\
             \tkind \"{kind_str}\"\n\
             \tbuild-mode \"{mode_str}\"\n\
             \thash \"blake3:deadbeef\"\n\
             \tlicense \"MIT\"\n\
             }}\n"
        );
        let parsed = LibraryManifest::parse(&text);
        prop_assert!(parsed.is_ok(), "valid pure manifest must parse: {text}");
        if let Ok(m) = parsed {
            prop_assert_eq!(m.name.as_str(), name.as_str());
            prop_assert_eq!(m.kind, expected_kind);
            prop_assert_eq!(m.build_mode, expected_mode);
            prop_assert!(m.is_pure());
            prop_assert!(m.requirement_names().is_empty());
            prop_assert!(!m.has_migrations());
        }
    }

    #[test]
    fn manifest_platform_requirements_and_version_pins_roundtrip(
        req_name in prop::sample::select(vec![
            "time.now", "chat.say", "kv.get", "kv.set", "http.fetch", "records.read",
            "world.info", "device.info",
        ]),
    ) {
        // Current contract (library_manifest.rs): parse fail-closes on
        // requirement names with no catalog entry and on pins that differ
        // from the catalog version, so the property must draw a real
        // catalog entry and pin exactly its catalog version.
        let pin = PRODUCTION_CATALOG_ENTRIES
            .iter()
            .find(|e| e.name == req_name)
            .map(|e| e.version)
            .ok_or_else(|| TestCaseError::fail("selected name missing from catalog"))?;
        let text = format!(
            "library \"pinned-lib\" version=\"1.0.0\" {{\n\
             \tkind \"source-library\"\n\
             \tbuild-mode \"compile-in\"\n\
             \thash \"blake3:1234\"\n\
             \tlicense \"MIT\"\n\
             \tplatform {{\n\
             \t\trequires \"{req_name}\" version={pin}\n\
             \t}}\n\
             }}\n"
        );
        let parsed = LibraryManifest::parse(&text);
        prop_assert!(parsed.is_ok());
        if let Ok(m) = parsed {
            prop_assert!(!m.is_pure());
            prop_assert!(m.requires(req_name));
            prop_assert_eq!(m.pinned_version(req_name), Some(pin));
        }
    }

    #[test]
    fn library_gate_refuses_unverified_provenance_when_require_checked_is_true(
        require_checked in any::<bool>(),
    ) {
        let rec = make_record(Vec::new(), true);
        let inputs = GateInputs {
            platform_surface: BTreeSet::new(),
            world_requested: BTreeSet::new(),
            discovered_used: BTreeSet::new(),
            discovered_used_certified: true,
            require_checked,
        };
        let verdict = check_import(&rec, &PROVIDER_REGISTRY, &inputs);
        if require_checked {
            prop_assert!(verdict.diagnostic.is_some());
            if let GateOutcome::Refused(failures) = &verdict.outcome {
                prop_assert!(
                    failures.iter().any(|f| f.subreason == GateSubreason::UnverifiedProvenance)
                );
            } else {
                prop_assert!(false, "declared-only import must refuse when require_checked is true");
            }
        } else {
            prop_assert!(matches!(verdict.outcome, GateOutcome::Accepted), "expected GateOutcome::Accepted");
            prop_assert!(verdict.diagnostic.is_none());
        }
    }

    #[test]
    fn library_gate_refuses_when_requirement_exceeds_platform_or_world_ceiling(
        cap in "[a-z]{2,6}\\.[a-z]{2,6}",
        on_platform in any::<bool>(),
        in_world in any::<bool>(),
    ) {
        let rec = make_record(
            vec![PlatformRequirement {
                name: cap.clone(),
                version_pin: None,
            }],
            false,
        );
        let mut platform_surface = BTreeSet::new();
        let mut world_requested = BTreeSet::new();
        if on_platform {
            platform_surface.insert(cap.clone());
        }
        if in_world {
            world_requested.insert(cap.clone());
        }
        let inputs = GateInputs {
            platform_surface,
            world_requested,
            discovered_used: BTreeSet::from([cap]),
            discovered_used_certified: true,
            require_checked: false,
        };
        let verdict = check_import(&rec, &PROVIDER_REGISTRY, &inputs);
        if !on_platform || !in_world {
            prop_assert!(matches!(verdict.outcome, GateOutcome::Refused(_)), "expected GateOutcome::Refused");
            if let Some(diag) = &verdict.diagnostic {
                prop_assert_eq!(diag.code, IMPORT_REQUIREMENT_UNMET);
                prop_assert!(!diag.to_string().is_empty());
            } else {
                prop_assert!(false, "refused gate verdict must carry an ImportDiagnostic");
            }
        }
    }
}
