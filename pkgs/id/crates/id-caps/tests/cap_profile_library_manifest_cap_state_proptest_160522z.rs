//! Property-based tests for `cap_profile`, `library_manifest`, and `cap_state`.
//!
//! Producer batch `20261223-160522z` (Refs #4403, Refs #25105).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_expr::{CapExpr, CapRequirementsDoc};
use id_caps::cap_profile::{CapName, TypedCapProfile};
use id_caps::cap_state::{
    CAP_STATE_KIND, CAP_STATE_VERSION, CapStateError, CapStateEvent, CapStateOptional,
};
use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn cap_profile_registry_membership_and_doc_round_trip(
        include_time in any::<bool>(),
        include_rand in any::<bool>(),
        unknown_suffix in "[a-z0-9]{1,12}",
    ) {
        let bogus = format!("bogus.cap.{unknown_suffix}");
        prop_assert!(CapName::parse(&bogus).is_err());

        let mut atoms = Vec::new();
        if include_time {
            atoms.push("time.now");
        }
        if include_rand {
            atoms.push("random.u64");
        }

        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(atoms.iter().map(|a| CapExpr::atom(*a)).collect()),
            optional: vec![],
        };
        let parsed = TypedCapProfile::from_doc(&doc);
        prop_assert!(parsed.is_ok());
        if let Ok(profile) = parsed {
            let names: BTreeSet<&str> = profile.names().into_iter().map(CapName::as_str).collect();
            let expected: BTreeSet<&str> = atoms.iter().copied().collect();
            prop_assert_eq!(names, expected);
            let round_tripped = profile.to_doc();
            let reparsed = TypedCapProfile::from_doc(&round_tripped);
            prop_assert_eq!(reparsed.ok(), Some(profile));
        }

        let bad_doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom(&bogus),
            optional: vec![],
        };
        prop_assert!(TypedCapProfile::from_doc(&bad_doc).is_err());
    }

    #[test]
    fn library_manifest_pure_vs_impure_and_fail_closed_wildcards(
        lib_name in "[a-z][a-z0-9-]{1,16}",
        include_time in any::<bool>(),
        use_dll in any::<bool>(),
        bogus_suffix in "[a-z]{2,8}",
    ) {
        let (kind_str, mode_str, expected_kind, expected_mode) = if use_dll {
            ("dll-library", "dll", LibraryKind::DllLibrary, BuildMode::Dll)
        } else {
            (
                "source-library",
                "compile-in",
                LibraryKind::SourceLibrary,
                BuildMode::CompileIn,
            )
        };
        let platform_block = if include_time {
            "    platform {\n        requires \"time.now\" version=1\n    }\n"
        } else {
            ""
        };
        let manifest_text = format!(
            "library \"{lib_name}\" version=\"1.0.0\" {{\n    kind \"{kind_str}\"\n    build-mode \"{mode_str}\"\n    hash \"blake3:abc123\"\n    license \"MIT\"\n{platform_block}}}\n"
        );
        let parsed = LibraryManifest::parse(&manifest_text);
        prop_assert!(parsed.is_ok());
        if let Ok(m) = parsed {
            prop_assert_eq!(m.name.as_str(), lib_name.as_str());
            prop_assert_eq!(m.kind, expected_kind);
            prop_assert_eq!(m.build_mode, expected_mode);
            prop_assert_eq!(m.is_pure(), !include_time);
            prop_assert_eq!(m.is_structurally_pure(&PROVIDER_REGISTRY), !include_time);
        }

        let wildcard_text = format!(
            "library \"{lib_name}\" version=\"1.0.0\" {{\n    kind \"{kind_str}\"\n    build-mode \"{mode_str}\"\n    hash \"blake3:abc123\"\n    license \"MIT\"\n    platform {{\n        requires \"{bogus_suffix}.*\"\n    }}\n}}\n"
        );
        prop_assert!(LibraryManifest::parse(&wildcard_text).is_err());

        let unknown_text = format!(
            "library \"{lib_name}\" version=\"1.0.0\" {{\n    kind \"{kind_str}\"\n    build-mode \"{mode_str}\"\n    hash \"blake3:abc123\"\n    license \"MIT\"\n    platform {{\n        requires \"unknown.{bogus_suffix}\"\n    }}\n}}\n"
        );
        prop_assert!(LibraryManifest::parse(&unknown_text).is_err());
    }

    #[test]
    fn cap_state_event_json_round_trip_and_kind_version_validation(
        hash_hex in "[0-9a-f]{16}",
        cap_name in "[a-z]{2,8}\\.[a-z]{2,8}",
        opt_id in "[a-z]{2,8}",
        opt_granted in any::<bool>(),
        bad_version in 2u32..100u32,
    ) {
        let mut granted = BTreeMap::new();
        granted.insert(cap_name.clone(), BTreeMap::new());
        let mut optional = BTreeMap::new();
        optional.insert(
            opt_id.clone(),
            CapStateOptional {
                granted: opt_granted,
                reason: None,
                degrade_note: None,
            },
        );
        let event = CapStateEvent {
            agreement_hash: hash_hex,
            granted,
            kind: CAP_STATE_KIND.to_owned(),
            optional,
            version: CAP_STATE_VERSION,
        };
        let Ok(json) = event.to_json() else {
            prop_assert!(false, "CapStateEvent must serialize to JSON");
            return Ok(());
        };
        let decoded = CapStateEvent::from_json(&json);
        prop_assert!(decoded.is_ok());
        if let Ok(ev) = decoded {
            prop_assert_eq!(&ev, &event);
            prop_assert!(ev.cap_granted(&cap_name));
            prop_assert!(!ev.cap_granted("nonexistent.cap"));
            prop_assert_eq!(ev.optional_granted(&opt_id), opt_granted);
            prop_assert!(!ev.optional_granted("missing_opt"));
        }

        let mut wrong_kind = event.clone();
        wrong_kind.kind = "other_kind".to_owned();
        if let Ok(wk_json) = wrong_kind.to_json() {
            prop_assert!(matches!(
                CapStateEvent::from_json(&wk_json),
                Err(CapStateError::WrongKind(_))
            ));
        }

        let mut wrong_ver = event;
        wrong_ver.version = bad_version;
        if let Ok(wv_json) = wrong_ver.to_json() {
            prop_assert!(matches!(
                CapStateEvent::from_json(&wv_json),
                Err(CapStateError::UnsupportedVersion(v)) if v == bad_version
            ));
        }
    }
}
