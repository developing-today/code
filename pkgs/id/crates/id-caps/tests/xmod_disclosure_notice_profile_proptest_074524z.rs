//! Cross-module property-based tests for `cap_disclosure`, `cap_notice`, and
//! `cap_profile` (`20261224-074524z`).
//!
//! Verifies:
//! - `honesty_line_for_policy` exact policy matching and `uncomputable_notice`
//!   fail-closed invariants (`uncomputable`, `should_prompt`, non-empty
//!   `deniable_classes`, empty `fetch_sources`).
//! - `CapName::parse` round-trip across every registered provider in
//!   `PROVIDER_REGISTRY` and rejection of unknown names.
//! - `TypedCapProfile::from_doc` -> `to_doc` -> `from_doc` structural
//!   round-trip and `names()` agreement with `collect_referenced_caps`.

use std::collections::BTreeSet;

use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapRequirementsDoc, collect_referenced_caps,
};
use id_caps::cap_notice::{
    GRANT_ON_USE_HONESTY_LINE, honesty_line_for_policy, uncomputable_notice,
};
use id_caps::cap_profile::{CapName, CapProfileError, TypedCapProfile};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_uncomputable_notice_always_prompts_and_tracks_policy_honesty(
        world_name in "[a-zA-Z0-9 _-]{1,24}",
        policy in prop_oneof![
            Just("grant_on_use".to_owned()),
            Just("grant-on-use".to_owned()),
            Just("fixed".to_owned()),
            Just("allowlist".to_owned()),
            "[a-z_-]{1,16}",
        ],
    ) {
        let honesty = honesty_line_for_policy(&policy);
        if let Some(line) = honesty {
            prop_assert_eq!(line, GRANT_ON_USE_HONESTY_LINE);
        }

        let notice = uncomputable_notice(&world_name, &policy);
        prop_assert_eq!(notice.world_name.as_str(), world_name.as_str());
        prop_assert!(notice.uncomputable);
        prop_assert!(notice.should_prompt());
        prop_assert!(notice.fetch_sources.is_empty());
        prop_assert!(notice.fetch_source_lines().is_empty());
        prop_assert!(!notice.deniable_classes().is_empty());
        prop_assert_eq!(notice.grant_on_use, honesty.is_some());
    }

    #[test]
    fn prop_cap_name_rejects_unregistered_names(
        suffix in "[a-z0-9]{1,16}",
    ) {
        let fake = format!("unregistered.cap.{suffix}");
        prop_assert!(CapName::parse(&fake).is_err());
    }

    #[test]
    fn prop_typed_cap_profile_roundtrips_registered_atoms(
        indices in prop::collection::vec(0usize..128usize, 1..=5),
        use_any in any::<bool>(),
    ) {
        let entries = PROVIDER_REGISTRY.entries();
        prop_assert!(!entries.is_empty());

        let atoms: Vec<CapExpr> = indices
            .iter()
            .map(|idx| CapExpr::atom(entries[idx % entries.len()].name))
            .collect();
        let required = if use_any {
            CapExpr::AnyOf(atoms)
        } else {
            CapExpr::AllOf(atoms)
        };
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: required.clone(),
            optional: Vec::new(),
        };

        // --all-features adds a registry-only probe that apps cannot request.
        if collect_referenced_caps(&required).contains("RegistryProbe") {
            prop_assert_eq!(TypedCapProfile::from_doc(&doc), Err(CapProfileError::TestOnlyCapability));
            return Ok(());
        }
        let Ok(profile) = TypedCapProfile::from_doc(&doc) else {
            prop_assert!(false, "registered capability doc must convert to TypedCapProfile");
            return Ok(());
        };
        let roundtripped_doc = profile.to_doc();
        prop_assert_eq!(&roundtripped_doc, &doc);

        let Ok(profile2) = TypedCapProfile::from_doc(&roundtripped_doc) else {
            prop_assert!(false, "roundtripped doc must re-parse cleanly");
            return Ok(());
        };
        prop_assert_eq!(&profile2, &profile);

        let profile_names: BTreeSet<String> =
            profile.names().into_iter().map(|n| n.as_str().to_owned()).collect();
        let expr_names = collect_referenced_caps(&required);
        prop_assert_eq!(profile_names, expr_names);
    }
}

#[test]
fn registered_providers_parse_except_the_test_only_probe() {
    for entry in PROVIDER_REGISTRY.entries() {
        if entry.name == "RegistryProbe" {
            assert_eq!(
                CapName::parse(entry.name),
                Err(CapProfileError::TestOnlyCapability)
            );
            continue;
        }
        let Ok(parsed) = CapName::parse(entry.name) else {
            assert!(false, "registered provider must parse as CapName");
            return;
        };
        assert_eq!(parsed.as_str(), entry.name);
        assert_eq!(parsed.manifest().name, entry.name);
        assert_eq!(format!("{parsed}"), entry.name);
        assert!(!format!("{parsed:?}").is_empty());
    }
}
