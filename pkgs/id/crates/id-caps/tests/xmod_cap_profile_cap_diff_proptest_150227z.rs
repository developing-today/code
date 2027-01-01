//! Cross-module property-based tests for `cap_profile` and `cap_diff`.
//!
//! Producer run: 2026-12-26T15:02:27Z (2026-12-26T09:02:27-06:00 America/Chicago)
//! Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! Seed: Gemini|2026-12-26T15:02:27Z|2026-12-26T09:02:27-06:00
//! Refs #4403, Refs #25105

use std::collections::BTreeSet;

use id_caps::cap_class::CLASS_UNKNOWN;
use id_caps::cap_diff::{compare, covered_by, maximal_classes, message_set, uncomputable_diff};
use id_caps::cap_profile::{CapName, CapProfileError, TypedCapProfile};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn known_cap_names() -> Vec<&'static str> {
    PROVIDER_REGISTRY
        .entries()
        .iter()
        .map(|entry| entry.name)
        .collect()
}

fn arb_known_cap() -> impl Strategy<Value = &'static str> {
    let names = known_cap_names();
    prop::sample::select(names)
}

proptest! {
    #[test]
    fn cap_name_parse_and_typed_profile_toml_roundtrip(
        caps in prop::collection::btree_set(arb_known_cap(), 1..6),
    ) {
        for &cap in &caps {
            let parsed = CapName::parse(cap);
            if cap == "RegistryProbe" {
                prop_assert_eq!(parsed, Err(CapProfileError::TestOnlyCapability));
                continue;
            }
            prop_assert!(parsed.is_ok());
            if let Ok(cn) = parsed {
                prop_assert_eq!(cn.as_str(), cap);
                prop_assert_eq!(cn.manifest().name, cap);
            }
        }

        let items: Vec<String> = caps
            .iter()
            .map(|c| format!("{{ cap = \"{c}\" }}"))
            .collect();
        let toml_text = format!(
            "schema_version = 1\nrequired = {{ op = \"all_of\", items = [{}] }}\n",
            items.join(", ")
        );
        let profile_res = TypedCapProfile::parse_toml(&toml_text);
        if caps.contains("RegistryProbe") {
            prop_assert_eq!(profile_res, Err(CapProfileError::TestOnlyCapability));
            return Ok(());
        }
        prop_assert!(profile_res.is_ok());
        if let Ok(profile) = profile_res {
            prop_assert_eq!(profile.required_names().len(), caps.len());
            prop_assert!(!profile.has_optional());
            prop_assert!(profile.is_subset_of(&profile));
            prop_assert!(profile.names_not_in(&profile).is_empty());
            prop_assert!(profile.required_names_not_in(&profile).is_empty());

            let roundtrip = TypedCapProfile::from_doc(&profile.to_doc());
            prop_assert_eq!(roundtrip, Ok(profile));
        }
    }

    #[test]
    fn cap_profile_rejects_unknown_capability_names(
        suffix in "[a-z0-9]{4,12}",
    ) {
        let bogus = format!("nonexistent.cap_{suffix}");
        let err = CapName::parse(&bogus);
        prop_assert_eq!(err, Err(CapProfileError::UnknownCapability { name: bogus }));
    }

    #[test]
    fn cap_diff_reflexive_silent_and_monotone_with_profile_growth(
        base_caps in prop::collection::btree_set(arb_known_cap(), 0..5),
        extra_caps in prop::collection::btree_set(arb_known_cap(), 0..4),
    ) {
        let base_declared: BTreeSet<String> = base_caps.iter().map(|s| (*s).to_owned()).collect();
        let mut grown_declared = base_declared.clone();
        for &c in &extra_caps {
            grown_declared.insert(c.to_owned());
        }
        let no_optional: BTreeSet<String> = BTreeSet::new();

        let base_msg = message_set(&PROVIDER_REGISTRY, &base_declared, &no_optional);
        let grown_msg = message_set(&PROVIDER_REGISTRY, &grown_declared, &no_optional);

        // Comparing any message set against itself is silent.
        let self_diff = compare(&base_msg, &base_msg);
        prop_assert!(self_diff.is_silent());
        prop_assert!(!self_diff.triggers());
        prop_assert_eq!(self_diff.len(), 0);

        // Removing capabilities (comparing subset against superset) is always silent.
        let shrink_diff = compare(&grown_msg, &base_msg);
        prop_assert!(shrink_diff.is_silent());

        // maximal_classes is idempotent and covers every original class.
        let max_once = maximal_classes(&grown_msg);
        let max_twice = maximal_classes(&max_once);
        prop_assert_eq!(&max_once, &max_twice);
        for &cls in &grown_msg {
            prop_assert!(covered_by(&max_once, cls));
        }

        // Optional capabilities never trigger a diff when excluded.
        let opt_only: BTreeSet<String> = extra_caps.iter().map(|s| (*s).to_owned()).collect();
        let with_opt_msg = message_set(&PROVIDER_REGISTRY, &grown_declared, &opt_only);
        let opt_diff = compare(&base_msg, &with_opt_msg);
        prop_assert!(opt_diff.is_silent());
    }

    #[test]
    fn uncomputable_diff_always_triggers_fail_closed_unknown(_dummy in any::<u8>()) {
        let diff = uncomputable_diff();
        prop_assert!(diff.triggers());
        prop_assert!(!diff.is_silent());
        prop_assert!(diff.has_unknown());
        prop_assert!(diff.contains(CLASS_UNKNOWN));
        prop_assert_eq!(diff.len(), 1);
    }
}
