#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CATALOG, CATALOG_ENTRIES, PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY, default_ceiling_names,
};

#[test]
fn catalog_names_are_unique_non_empty_and_present_in_registry() {
    assert!(!CATALOG.is_empty());
    let mut seen = BTreeSet::new();
    for &name in CATALOG {
        assert!(!name.is_empty());
        assert!(seen.insert(name), "duplicate catalog name: {name}");
        assert!(
            PROVIDER_REGISTRY.get(name).is_some(),
            "missing manifest for {name}"
        );
    }
    assert_eq!(PROVIDER_REGISTRY.entries().len(), CATALOG_ENTRIES.len());
    assert!(PRODUCTION_CATALOG_ENTRIES.len() <= CATALOG_ENTRIES.len());
}

#[test]
fn every_catalog_manifest_satisfies_side_contract() {
    for manifest in PROVIDER_REGISTRY.entries() {
        assert_eq!(
            manifest.side_contract_violation(),
            None,
            "side contract violation for {}",
            manifest.name
        );
    }
}

#[test]
fn default_ceiling_is_subset_of_catalog_and_excludes_test_probe() {
    let catalog_names = PROVIDER_REGISTRY.catalog_names();
    let defaults = default_ceiling_names();
    assert!(!defaults.is_empty());
    assert!(defaults.is_subset(&catalog_names));
    assert!(!defaults.contains("RegistryProbe"));
}
