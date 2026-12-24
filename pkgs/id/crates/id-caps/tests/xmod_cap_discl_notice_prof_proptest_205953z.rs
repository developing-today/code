//! Cross-module property-based tests for the `cap_disclosure` x `cap_notice` x `cap_profile` seam.
//!
//! Run telemetry:
//! - Model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): `2026-12-23T20:59:53Z`
//! - Timestamp (`America/Chicago`): `2026-12-23T14:59:53-06:00`
//! - Seed: `Gemini|2026-12-23T20:59:53Z|2026-12-23T14:59:53-06:00`

use std::collections::BTreeSet;

use id_caps::cap_diff::CapDiff;
use id_caps::cap_disclosure::{CapabilityDisclosure, DisclosureError};
use id_caps::cap_notice::{
    GRANT_ON_USE_HONESTY_LINE, honesty_line_for_policy, notice_for_diff, uncomputable_notice,
};
use id_caps::cap_profile::{CapName, TypedCapProfile};
use id_caps::world_caps::{PROVIDER_REGISTRY, catalog_names};
use proptest::prelude::*;

fn known_cap_subset_strategy() -> impl Strategy<Value = BTreeSet<String>> {
    let all: Vec<String> = catalog_names().iter().map(|s| (*s).to_owned()).collect();
    let count = all.len().max(1);
    prop::collection::vec(0..count, 0..=5).prop_map(move |indices| {
        let mut set = BTreeSet::new();
        for idx in indices {
            if let Some(name) = all.get(idx) {
                set.insert(name.clone());
            }
        }
        set
    })
}

proptest! {
    #[test]
    fn prop_cap_name_and_typed_cap_profile_roundtrip(
        idx in 0..catalog_names().len().max(1),
    ) {
        let names: Vec<String> = catalog_names().into_iter().collect();
        let Some(name) = names.get(idx) else {
            return Ok(());
        };
        let toml_src = format!("schema_version = 1\nrequired = {{ cap = \"{name}\" }}\n");
        if name == "RegistryProbe" {
            prop_assert!(CapName::parse(name).is_err());
            prop_assert!(TypedCapProfile::parse_toml(&toml_src).is_err());
            return Ok(());
        }
        let parsed = CapName::parse(name)
            .map_err(|err| TestCaseError::fail(format!("catalog capability {name}: {err:?}")))?;
        prop_assert_eq!(parsed.as_str(), name.as_str());
        let profile = TypedCapProfile::parse_toml(&toml_src)
            .map_err(|err| TestCaseError::fail(format!("single-cap profile for {name}: {err:?}")))?;
        let doc = profile.to_doc();
        let Ok(roundtrip) = TypedCapProfile::from_doc(&doc) else {
            prop_assert!(false, "from_doc should round-trip to_doc");
            return Ok(());
        };
        prop_assert_eq!(profile.names(), roundtrip.names());
        prop_assert!(roundtrip.names().contains(&parsed));
    }

    #[test]
    fn prop_capability_disclosure_from_scan_unknown_rejected(
        known_subset in known_cap_subset_strategy(),
        unknown_suffix in "[a-z0-9]{4,12}",
    ) {
        let ok_res = CapabilityDisclosure::from_scan(known_subset.clone(), None);
        prop_assert!(ok_res.is_ok());

        let mut with_unknown = known_subset;
        let bogus = format!("unknown.nonexistent.{unknown_suffix}");
        with_unknown.insert(bogus.clone());
        let err_res = CapabilityDisclosure::from_scan(with_unknown, None);
        prop_assert!(matches!(err_res, Err(DisclosureError::UnknownRequested(set)) if set.contains(&bogus)));
    }

    #[test]
    fn prop_cap_notice_empty_diff_silent_while_uncomputable_prompts(
        world_name in "[a-z][a-z0-9-]{1,12}",
        declared in known_cap_subset_strategy(),
        grant_on_use in any::<bool>(),
    ) {
        let policy = if grant_on_use { "grant-on-use" } else { "upfront" };
        let empty_diff = CapDiff {
            new_classes: Vec::new(),
        };
        let silent = notice_for_diff(
            &world_name,
            &PROVIDER_REGISTRY,
            &declared,
            &BTreeSet::new(),
            &BTreeSet::new(),
            &empty_diff,
            &[],
            policy,
        );
        prop_assert!(!silent.should_prompt());

        let uncomp = uncomputable_notice(&world_name, policy);
        prop_assert!(uncomp.should_prompt());
        prop_assert!(!uncomp.client_side.is_empty());
    }

    #[test]
    fn prop_honesty_line_matches_grant_on_use_only(
        other_policy in "[a-z]{1,10}",
    ) {
        prop_assert_eq!(
            honesty_line_for_policy("grant-on-use"),
            Some(GRANT_ON_USE_HONESTY_LINE)
        );
        prop_assert_eq!(honesty_line_for_policy(&other_policy), None);
    }
}
