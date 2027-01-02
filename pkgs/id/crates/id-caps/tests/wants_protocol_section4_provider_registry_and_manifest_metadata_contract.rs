//! Contract tests for `WANTS_PROTOCOL.md` Section 4 (`PROVIDER_REGISTRY`
//! lookup/ordering uniqueness, `ProviderManifest` version and class metadata,
//! `side_contract_violation()` cleanliness, and `ProviderSide::Client`
//! namespace + `DefaultCeiling::Excluded` invariants).

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CLIENT_PROVIDER_NAMESPACE, DefaultCeiling, PROVIDER_REGISTRY, ProviderSide,
};

#[test]
fn provider_registry_names_are_unique_non_empty_and_round_trip_via_get() {
    let entries = PROVIDER_REGISTRY.entries();
    let ordered = PROVIDER_REGISTRY.ordered_names();
    let catalog = PROVIDER_REGISTRY.catalog_names();

    assert!(!entries.is_empty());
    assert_eq!(ordered.len(), entries.len());
    assert_eq!(catalog.len(), entries.len());

    let mut seen = BTreeSet::new();
    for (entry, name) in entries.iter().zip(ordered.iter()) {
        assert!(!entry.name.is_empty());
        assert_eq!(entry.name, *name);
        assert!(seen.insert(entry.name));
        let looked_up = PROVIDER_REGISTRY.get(entry.name);
        assert!(looked_up.is_some());
        if let Some(found) = looked_up {
            assert_eq!(found.name, entry.name);
            assert_eq!(found.version, entry.version);
        }
    }
    assert!(PROVIDER_REGISTRY.get("nonexistent.provider.v1").is_none());
}

#[test]
fn every_registered_manifest_has_version_one_non_empty_class_and_clean_side_contract() {
    for entry in PROVIDER_REGISTRY.entries() {
        assert_eq!(entry.version, 1, "unexpected version for {}", entry.name);
        assert!(!entry.class.is_empty(), "empty class for {}", entry.name);
        assert!(
            entry.side_contract_violation().is_none(),
            "side contract violation for {}",
            entry.name
        );

        if entry.side == ProviderSide::Client {
            assert!(
                entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE),
                "client provider {} missing client. prefix",
                entry.name
            );
            assert_eq!(
                entry.default_ceiling,
                DefaultCeiling::Excluded,
                "client provider {} must have Excluded default ceiling",
                entry.name
            );
        } else {
            assert!(
                !entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE),
                "host provider {} must not use client. prefix",
                entry.name
            );
        }
    }
}
