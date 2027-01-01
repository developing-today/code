//! Property-based integration tests for [`id_caps::world_caps`] static catalog
//! (`world_caps::catalog`) and [`id_caps::world_caps::PROVIDER_REGISTRY`] invariants.
//!
//! Run 188 (`050053z`) additive audit batch (`Refs #1068, #21984, #20785, #4403, #25105, #21495`).

use std::collections::BTreeSet;

use id_caps::world_caps::{
    ArgumentSchema, CATALOG, CATALOG_ENTRIES, DefaultCeiling, PRODUCTION_CATALOG_ENTRIES,
    PROVIDER_REGISTRY, ProviderManifest, ProviderSide, catalog_names, default_ceiling_from,
    default_ceiling_names, is_known, is_sensor_cap,
};
use proptest::prelude::*;

fn arb_entry_index() -> impl Strategy<Value = usize> {
    0..CATALOG_ENTRIES.len()
}

fn arb_unknown_cap_name() -> impl Strategy<Value = String> {
    "[a-z]{3,8}\\.unregistered\\.[a-z0-9]{2,8}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_catalog_entries_unique_ordered_and_consistent_with_registry(
        idx in arb_entry_index(),
    ) {
        prop_assert!(!PRODUCTION_CATALOG_ENTRIES.is_empty());
        prop_assert_eq!(PRODUCTION_CATALOG_ENTRIES.len(), CATALOG.len());
        prop_assert!(CATALOG_ENTRIES.len() >= PRODUCTION_CATALOG_ENTRIES.len());

        // Production entries form an exact prefix of CATALOG_ENTRIES and match CATALOG order.
        for (i, prod) in PRODUCTION_CATALOG_ENTRIES.iter().enumerate() {
            prop_assert_eq!(prod.name, CATALOG[i]);
            prop_assert_eq!(prod.side, ProviderSide::Host);
            prop_assert_eq!(CATALOG_ENTRIES[i].name, prod.name);
        }

        // Every entry in CATALOG_ENTRIES has a unique non-empty name and passes side contract.
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for entry in CATALOG_ENTRIES {
            prop_assert!(!entry.name.is_empty());
            prop_assert!(entry.version >= 1);
            prop_assert!(seen.insert(entry.name));
            prop_assert_eq!(entry.side_contract_violation(), None);
        }

        let ordered = PROVIDER_REGISTRY.ordered_names();
        prop_assert_eq!(ordered.len(), CATALOG_ENTRIES.len());
        prop_assert_eq!(ordered[idx], CATALOG_ENTRIES[idx].name);

        let entry = &CATALOG_ENTRIES[idx];
        prop_assert!(is_known(entry.name));
        prop_assert!(catalog_names().contains(entry.name));
        prop_assert_eq!(PROVIDER_REGISTRY.catalog_names(), catalog_names());

        match PROVIDER_REGISTRY.get(entry.name) {
            Some(found) => {
                prop_assert_eq!(found.name, entry.name);
                prop_assert_eq!(found.version, entry.version);
                prop_assert_eq!(found.kind, entry.kind);
                prop_assert_eq!(found.side, entry.side);
                prop_assert_eq!(found.required_scope, entry.required_scope);
                prop_assert_eq!(found.default_ceiling, entry.default_ceiling);
                prop_assert_eq!(
                    PROVIDER_REGISTRY.purity_for_name(entry.name),
                    found.purity()
                );
            }
            None => prop_assert!(false, "catalog entry missing from PROVIDER_REGISTRY"),
        }
    }

    #[test]
    fn prop_unknown_and_sentinel_names_fail_closed(
        unknown in arb_unknown_cap_name(),
    ) {
        let all_known = catalog_names();
        prop_assume!(!all_known.contains(&unknown));

        for candidate in [unknown.as_str(), "", "*", "<unknown>", "RegistryProbe.fake"] {
            if !all_known.contains(candidate) {
                prop_assert!(!is_known(candidate));
                prop_assert!(PROVIDER_REGISTRY.get(candidate).is_none());
                prop_assert!(!default_ceiling_names().contains(candidate));
            }
        }
    }

    #[test]
    fn prop_default_ceiling_subset_excludes_sensors_and_matches_subset_projection(
        indices in prop::collection::vec(arb_entry_index(), 0..=24),
    ) {
        let ceiling = default_ceiling_names();
        prop_assert_eq!(&ceiling, &PROVIDER_REGISTRY.default_ceiling_names());
        prop_assert_eq!(&ceiling, &default_ceiling_from(CATALOG_ENTRIES));

        // Every default-ceiling capability must be known, explicitly Included, and non-sensor.
        for name in &ceiling {
            prop_assert!(is_known(name));
            prop_assert!(!is_sensor_cap(name));
            if let Some(manifest) = PROVIDER_REGISTRY.get(name) {
                prop_assert_eq!(manifest.default_ceiling, DefaultCeiling::Included);
            } else {
                prop_assert!(false, "default ceiling entry missing from registry");
            }
        }

        // High-risk outward capabilities must stay Excluded from default ceilings.
        for excluded_cap in ["http.fetch", "http.request", "notify"] {
            prop_assert!(!ceiling.contains(excluded_cap));
            if let Some(manifest) = PROVIDER_REGISTRY.get(excluded_cap) {
                prop_assert_eq!(manifest.default_ceiling, DefaultCeiling::Excluded);
            }
        }

        // default_ceiling_from on any arbitrary subset matches exact Included entries.
        let subset: Vec<ProviderManifest> = indices.iter().map(|&i| CATALOG_ENTRIES[i]).collect();
        let expected: BTreeSet<String> = subset
            .iter()
            .filter(|m| m.default_ceiling == DefaultCeiling::Included)
            .map(|m| m.name.to_owned())
            .collect();
        prop_assert_eq!(default_ceiling_from(&subset), expected);
    }

    #[test]
    fn prop_argument_schemas_have_unique_non_empty_names_and_host_client_sides_are_disjoint(
        idx in arb_entry_index(),
    ) {
        let entry = &CATALOG_ENTRIES[idx];
        if let ArgumentSchema::JsonObject(args) = entry.argument_schema {
            let mut arg_names: BTreeSet<&str> = BTreeSet::new();
            for arg in args {
                prop_assert!(!arg.name.is_empty());
                prop_assert!(arg_names.insert(arg.name));
            }
        }

        let host_names: BTreeSet<&str> = CATALOG_ENTRIES
            .iter()
            .filter(|e| e.side == ProviderSide::Host)
            .map(|e| e.name)
            .collect();
        let client_names: BTreeSet<&str> = CATALOG_ENTRIES
            .iter()
            .filter(|e| e.side == ProviderSide::Client)
            .map(|e| e.name)
            .collect();
        prop_assert!(host_names.is_disjoint(&client_names));
        prop_assert_eq!(host_names.len() + client_names.len(), CATALOG_ENTRIES.len());
    }
}
