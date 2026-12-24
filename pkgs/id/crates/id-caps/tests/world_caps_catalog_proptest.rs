#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CATALOG, CATALOG_ENTRIES, DefaultCeiling, PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY,
    ProviderSide,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn every_production_catalog_entry_round_trips_through_registry(
        idx in 0usize..10_000,
    ) {
        let len = PRODUCTION_CATALOG_ENTRIES.len();
        prop_assume!(len > 0);
        let i = idx % len;
        let entry = &PRODUCTION_CATALOG_ENTRIES[i];
        prop_assert_eq!(CATALOG[i], entry.name);
        prop_assert_eq!(entry.side, ProviderSide::Host);
        prop_assert!(!entry.name.is_empty());
        prop_assert!(!entry.class.is_empty());

        let looked_up = PROVIDER_REGISTRY.get(entry.name).unwrap();
        prop_assert_eq!(looked_up.name, entry.name);
        prop_assert_eq!(looked_up.version, entry.version);
        prop_assert_eq!(looked_up.kind, entry.kind);
        prop_assert_eq!(looked_up.side, entry.side);
    }

    #[test]
    fn unknown_provider_names_are_never_resolved_by_registry(
        raw in "[a-zA-Z0-9._:/-]{1,32}",
    ) {
        let known: BTreeSet<&str> = CATALOG_ENTRIES.iter().map(|e| e.name).collect();
        prop_assume!(!known.contains(raw.as_str()));
        prop_assert!(PROVIDER_REGISTRY.get(&raw).is_none());
    }

    #[test]
    fn assembled_catalog_entries_preserve_side_and_ceiling_invariants(
        idx in 0usize..10_000,
    ) {
        let len = CATALOG_ENTRIES.len();
        prop_assume!(len > 0);
        let entry = &CATALOG_ENTRIES[idx % len];
        prop_assert!(PROVIDER_REGISTRY.get(entry.name).is_some());
        if entry.side == ProviderSide::Client {
            prop_assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
            prop_assert!(entry.name.starts_with("client."));
        } else if entry.name != TEST_PROVIDER_NAME {
            prop_assert!(!entry.name.starts_with("client."));
        }
    }
}

/// The test-only provider name (production `world_caps::TEST_PROVIDER_NAME`,
/// gated behind the `test-provider` feature; value pinned by catalog.rs).
const TEST_PROVIDER_NAME: &str = "RegistryProbe";
#[test]
fn catalog_names_are_strictly_unique_and_non_empty() {
    assert_eq!(CATALOG.len(), PRODUCTION_CATALOG_ENTRIES.len());
    let mut seen = BTreeSet::new();
    for entry in CATALOG_ENTRIES {
        assert!(!entry.name.is_empty());
        assert!(!entry.class.is_empty());
        assert!(
            seen.insert(entry.name),
            "duplicate provider manifest name in CATALOG_ENTRIES: {}",
            entry.name
        );
    }
    assert_eq!(PROVIDER_REGISTRY.entries().len(), CATALOG_ENTRIES.len());
}
