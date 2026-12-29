//! Cross-module property-based tests for `library_manifest` and `pinned_deps`
//! (#4403, #25105).
//!
//! Covers:
//! - `LibraryManifest::parse` purity vs. requirement sets and version pins
//! - `LibraryManifest::parse` fail-closed rejection of unknown capability names
//! - `PinnedDeps::from_toml` and `PinnedDeps::verify` closure-key determinism,
//!   missing/mismatch rejection, and `DepRead` lookup isolation
//! - `UrlImport` lifecycle (`DeclaredNotChecked` -> verified digest match / mismatch)
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest};
use id_caps::pinned_deps::{PinnedDepError, PinnedDeps, RequirementStatus, UrlImport};
use id_caps::world_caps::{PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use proptest::prelude::*;

fn content_id(bytes: &[u8]) -> ContentId {
    ContentId::of_bytes(HashProfile::RawBlake3_256, bytes).unwrap()
}

proptest! {
    #[test]
    fn prop_library_manifest_purity_and_version_pin(
        lib_name in "[a-z][a-z0-9_-]{1,12}",
        require_time in any::<bool>(),
        require_records in any::<bool>(),
        pin_ver in 1u32..=9u32,
        is_dll in any::<bool>(),
    ) {
        let (kind_str, mode_str, expected_kind, expected_mode) = if is_dll {
            ("dll-library", "dll", LibraryKind::DllLibrary, BuildMode::Dll)
        } else {
            ("source-library", "compile-in", LibraryKind::SourceLibrary, BuildMode::CompileIn)
        };

        let mut req_lines = String::new();
        let mut expected_names: BTreeSet<&str> = BTreeSet::new();
        if require_time {
            req_lines.push_str(&format!("        requires \"time.now\" version={pin_ver}\n"));
            expected_names.insert("time.now");
        }
        if require_records {
            req_lines.push_str("        requires \"records.read\"\n");
            expected_names.insert("records.read");
        }

        let platform_block = if req_lines.is_empty() {
            String::new()
        } else {
            format!("    platform {{\n{req_lines}    }}\n")
        };

        let kdl = format!(
            "library \"{lib_name}\" version=\"1.0.0\" {{\n    kind \"{kind_str}\"\n    build-mode \"{mode_str}\"\n    hash \"blake3:abc123\"\n    license \"MIT\"\n{platform_block}}}\n"
        );

        // Current contract (library_manifest.rs `parse_platform_block`):
        // a version pin must equal the compiling catalog's version for
        // that entry or parse fails closed naming the mismatch
        // (production test `version_pin_mismatch_is_named`).
        let catalog_time_ver = PRODUCTION_CATALOG_ENTRIES
            .iter()
            .find(|entry| entry.name == "time.now")
            .map(|entry| entry.version);
        let manifest = match LibraryManifest::parse(&kdl) {
            Ok(manifest) => {
                prop_assert!(!require_time || Some(pin_ver) == catalog_time_ver);
                manifest
            }
            Err(err) => {
                prop_assert!(require_time && Some(pin_ver) != catalog_time_ver);
                prop_assert!(err.to_string().contains("pins catalog version"));
                return Ok(());
            }
        };
        prop_assert_eq!(manifest.name.as_str(), lib_name.as_str());
        prop_assert_eq!(manifest.kind, expected_kind);
        prop_assert_eq!(manifest.build_mode, expected_mode);
        prop_assert_eq!(manifest.requirement_names(), expected_names);
        prop_assert_eq!(manifest.is_pure(), !require_time && !require_records);
        prop_assert_eq!(manifest.requires("time.now"), require_time);
        prop_assert_eq!(manifest.requires("records.read"), require_records);
        prop_assert_eq!(
            manifest.pinned_version("time.now"),
            if require_time { Some(pin_ver) } else { None }
        );
        if manifest.is_pure() {
            prop_assert!(manifest.is_structurally_pure(&PROVIDER_REGISTRY));
        }
    }

    #[test]
    fn prop_library_manifest_rejects_unknown_requirement(
        bad_cap in "[a-z]{3,8}\\.[a-z]{3,8}",
    ) {
        prop_assume!(!id_caps::world_caps::is_known(&bad_cap));
        let kdl = format!(
            "library \"bad-lib\" version=\"0.1.0\" {{\n    kind \"source-library\"\n    build-mode \"compile-in\"\n    hash \"blake3:dead\"\n    license \"MIT\"\n    platform {{\n        requires \"{bad_cap}\"\n    }}\n}}\n"
        );
        prop_assert!(LibraryManifest::parse(&kdl).is_err());
    }

    #[test]
    fn prop_pinned_deps_closure_key_and_mismatch_rejection(
        prog_a in prop::collection::vec(any::<u8>(), 1..32),
        prog_b in prop::collection::vec(any::<u8>(), 1..32),
        dep_bytes in prop::collection::vec(any::<u8>(), 1..48),
        wrong_bytes in prop::collection::vec(any::<u8>(), 1..48),
    ) {
        let dep_id = content_id(&dep_bytes);
        let toml = format!("[dependencies.pinned]\ncorelib = \"{dep_id}\"\n");
        let deps = PinnedDeps::from_toml(&toml).unwrap();
        prop_assert_eq!(deps.pins().len(), 1);

        let dispatch = ProfileDispatch::default();
        let pid_a = content_id(&prog_a);
        let closure_a1 = deps
            .verify(&pid_a, &dispatch, |d| (*d == dep_id).then(|| dep_bytes.clone()))
            .unwrap();
        let closure_a2 = deps
            .verify(&pid_a, &dispatch, |d| (*d == dep_id).then(|| dep_bytes.clone()))
            .unwrap();
        prop_assert_eq!(closure_a1.closure_key(), closure_a2.closure_key());

        let reader = closure_a1.dep_read();
        prop_assert_eq!(reader.by_name("corelib"), Some(dep_bytes.as_slice()));
        prop_assert_eq!(reader.by_digest(&dep_id), Some(dep_bytes.as_slice()));
        prop_assert_eq!(reader.by_name("absent"), None);

        // Missing bytes -> Missing error.
        let missing = deps.verify(&pid_a, &dispatch, |_| None);
        prop_assert_eq!(
            missing.unwrap_err(),
            PinnedDepError::Missing {
                name: "corelib".to_owned(),
            }
        );

        // Tampered bytes -> Mismatch error.
        if wrong_bytes != dep_bytes {
            let mismatch = deps.verify(&pid_a, &dispatch, |_| Some(wrong_bytes.clone()));
            prop_assert_eq!(
                mismatch.unwrap_err(),
                PinnedDepError::Mismatch {
                    name: "corelib".to_owned(),
                }
            );
        }

        // Different program digest -> different closure key.
        let pid_b = content_id(&prog_b);
        if pid_a != pid_b {
            let closure_b = deps
                .verify(&pid_b, &dispatch, |d| (*d == dep_id).then(|| dep_bytes.clone()))
                .unwrap();
            prop_assert_ne!(closure_a1.closure_key(), closure_b.closure_key());
        }
    }

    #[test]
    fn prop_url_import_status_and_verification(
        payload in prop::collection::vec(any::<u8>(), 1..64),
        tampered in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let pin = content_id(&payload);
        let url = "https://packages.example.org/lib/v1.roc";
        let mut import = UrlImport::new(url, &pin.to_string()).unwrap();
        prop_assert_eq!(import.url(), url);
        prop_assert_eq!(import.status(), RequirementStatus::DeclaredNotChecked);

        let dispatch = ProfileDispatch::default();
        if tampered != payload {
            let err = import.verify(&dispatch, &tampered).unwrap_err();
            prop_assert_eq!(
                err,
                PinnedDepError::Mismatch {
                    name: url.to_owned(),
                }
            );
            prop_assert_eq!(import.status(), RequirementStatus::DeclaredNotChecked);
        }

        import.verify(&dispatch, &payload).unwrap();
        prop_assert_eq!(import.status(), RequirementStatus::Verified);
    }
}
