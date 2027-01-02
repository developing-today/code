//! Contract tests pinning `WANTS_PROTOCOL.md` §4 (`Production Catalog`):
//! - 97-entry `PRODUCTION_CATALOG_ENTRIES` partition (84 runtime providers + 13 `PlatformModule`s
//!   at slice indices `28..=40` between `speech.synthesize` and `layout.self`, with only `AudioOut`
//!   excluded from default ceiling).
//! - 2-entry `CLIENT_CATALOG_ENTRIES` assembly (`client.file.read`, `client.notify`) appended
//!   directly after `PRODUCTION_CATALOG_ENTRIES` in `CATALOG_ENTRIES` without altering legacy
//!   `CATALOG`.
//! - Sensor-cap exclusion and `default_ceiling_names()` / `PROVIDER_REGISTRY` /
//!   `default_ceiling_from` consistency.
//! - Registry lookup, `side_contract_violation()`, and `min_purity_level()` / `purity()` parity
//!   across every entry in `CATALOG_ENTRIES`.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CATALOG, CATALOG_ENTRIES, CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_MANIFEST,
    CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_MANIFEST, CLIENT_NOTIFY_NAME, CLIENT_PROVIDER_NAMESPACE,
    DefaultCeiling, MAX_CLIENT_FILE_READ_BYTES, MAX_CLIENT_NOTIFY_RESPONSE_BYTES,
    PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY, ProviderBound, ProviderKind, ProviderSide,
    RequiredScope, default_ceiling_from, default_ceiling_names, is_sensor_cap,
    min_purity_level_for_known_provider,
};

#[test]
fn production_catalog_90_partition_and_platform_module_slice_28_to_40() {
    assert_eq!(PRODUCTION_CATALOG_ENTRIES.len(), 110);
    assert_eq!(CATALOG.len(), 110);

    for (entry, legacy_name) in PRODUCTION_CATALOG_ENTRIES.iter().zip(CATALOG.iter()) {
        assert_eq!(entry.name, *legacy_name);
        assert_eq!(entry.side, ProviderSide::Host);
    }

    let runtime_count = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .filter(|entry| entry.kind != ProviderKind::PlatformModule)
        .count();
    let module_count = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .filter(|entry| entry.kind == ProviderKind::PlatformModule)
        .count();
    assert_eq!(runtime_count, 97);
    assert_eq!(module_count, 13);

    assert_eq!(
        PRODUCTION_CATALOG_ENTRIES.get(27).map(|entry| entry.name),
        Some("speech.synthesize")
    );
    assert_eq!(
        PRODUCTION_CATALOG_ENTRIES.get(41).map(|entry| entry.name),
        Some("layout.self")
    );

    let pm_slice = PRODUCTION_CATALOG_ENTRIES.get(28..=40);
    assert!(pm_slice.is_some());
    if let Some(modules) = pm_slice {
        assert_eq!(modules.len(), 13);
        let mut excluded_modules = BTreeSet::new();
        for entry in modules {
            assert_eq!(entry.kind, ProviderKind::PlatformModule);
            if entry.default_ceiling == DefaultCeiling::Excluded {
                excluded_modules.insert(entry.name);
            }
        }
        assert_eq!(excluded_modules, BTreeSet::from(["AudioOut"]));
    }
}

#[test]
fn client_catalog_segment_assembly_and_side_contract() {
    assert_eq!(CLIENT_CATALOG_ENTRIES.len(), 2);
    assert_eq!(CLIENT_FILE_READ_NAME, "client.file.read");
    assert_eq!(CLIENT_NOTIFY_NAME, "client.notify");
    assert_eq!(
        CLIENT_CATALOG_ENTRIES,
        &[CLIENT_FILE_READ_MANIFEST, CLIENT_NOTIFY_MANIFEST]
    );

    for entry in CLIENT_CATALOG_ENTRIES {
        assert_eq!(entry.side, ProviderSide::Client);
        assert_eq!(entry.kind, ProviderKind::Request);
        assert_eq!(entry.required_scope, RequiredScope::Join);
        assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
        assert!(entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE));
        assert_eq!(entry.side_contract_violation(), None);
    }

    assert!(
        CLIENT_FILE_READ_MANIFEST
            .bounds
            .contains(&ProviderBound::ResponseBytes(MAX_CLIENT_FILE_READ_BYTES))
    );
    assert!(
        CLIENT_NOTIFY_MANIFEST
            .bounds
            .contains(&ProviderBound::ResponseBytes(
                MAX_CLIENT_NOTIFY_RESPONSE_BYTES
            ))
    );

    assert_eq!(CATALOG_ENTRIES.get(..110), Some(PRODUCTION_CATALOG_ENTRIES));
    assert_eq!(CATALOG_ENTRIES.get(110..112), Some(CLIENT_CATALOG_ENTRIES));
    assert!(!CATALOG.contains(&CLIENT_FILE_READ_NAME));
    assert!(!CATALOG.contains(&CLIENT_NOTIFY_NAME));
}

#[test]
fn sensor_caps_all_excluded_and_default_ceiling_consistency() {
    let mut sensor_names = BTreeSet::new();
    for entry in PRODUCTION_CATALOG_ENTRIES {
        if is_sensor_cap(entry.name) {
            assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
            sensor_names.insert(entry.name);
        }
    }
    assert_eq!(
        sensor_names,
        BTreeSet::from([
            "layout.inspect.background",
            "loc.position",
            "loc.watch",
            "speech.capture",
            "speech.transcribe",
        ])
    );

    let defaults = default_ceiling_names();
    assert_eq!(defaults, PROVIDER_REGISTRY.default_ceiling_names());
    assert_eq!(defaults, default_ceiling_from(CATALOG_ENTRIES));

    for name in &defaults {
        assert!(!is_sensor_cap(name));
        assert!(!name.starts_with(CLIENT_PROVIDER_NAMESPACE));
    }
}

#[test]
fn catalog_purity_level_and_registry_lookup_parity() {
    for entry in CATALOG_ENTRIES {
        assert_eq!(PROVIDER_REGISTRY.get(entry.name), Some(entry));
        assert_eq!(entry.side_contract_violation(), None);
        assert_eq!(
            entry.min_purity_level(),
            min_purity_level_for_known_provider(entry.name)
        );
        // `to_legacy_class` is a documented lossy projection (purity.rs):
        // the level lattice and the legacy class map are separate maps
        // (e.g. an L3JournalPure provider may be AmbientRead, not
        // Nondeterministic), so exact kind parity does not hold. What
        // holds for every entry is pure/impure parity: pure iff L1Pure.
        assert_eq!(
            entry.min_purity_level().to_legacy_class().is_pure(),
            entry.purity().is_pure()
        );
        assert_eq!(
            entry
                .min_purity_level()
                .to_legacy_class()
                .impurity_kind()
                .is_some(),
            entry.purity().impurity_kind().is_some()
        );
    }
}
