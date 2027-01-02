//! Contract tests for `WANTS_PROTOCOL.md` Section 4 (Production Catalog):
//! verifies `PRODUCTION_CATALOG_ENTRIES` length (97 = 84 runtime providers + 13
//! `PlatformModule`s at slice indices `28..=40`), `CATALOG` legacy host view alignment,
//! `CLIENT_CATALOG_ENTRIES` (2 `ProviderSide::Client` entries with `RequiredScope::Join`
//! and `DefaultCeiling::Excluded`), `default_ceiling_names()` consistency, and sensor-cap
//! exclusion invariants.
//!
//! Refs #31813

use id_caps::world_caps::{
    CATALOG, CATALOG_ENTRIES, CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_NAME,
    CLIENT_PROVIDER_NAMESPACE, DefaultCeiling, MAX_CLIENT_FILE_READ_BYTES,
    MAX_CLIENT_NOTIFY_RESPONSE_BYTES, PRODUCTION_CATALOG_ENTRIES, ProviderKind, ProviderSide,
    PurityLevel, RequiredScope, default_ceiling_names, is_known, is_sensor_cap,
    min_purity_level_for_known_provider,
};
use std::collections::BTreeSet;

const EXPECTED_PLATFORM_MODULES: [&str; 13] = [
    "AudioOut",
    "Key",
    "Screen",
    "RocJson",
    "RocGrid",
    "RocCap",
    "RocText",
    "Term",
    "Ui",
    "Line",
    "LayoutPure",
    "Qr",
    "Pdf",
];

#[test]
fn production_catalog_has_ninety_entries_and_platform_modules_at_slice_28_to_40() {
    assert_eq!(PRODUCTION_CATALOG_ENTRIES.len(), 110);
    assert_eq!(CATALOG.len(), 110);

    let mut runtime_count = 0usize;
    let mut platform_indices = Vec::new();
    let mut seen_names = BTreeSet::new();

    for (idx, entry) in PRODUCTION_CATALOG_ENTRIES.iter().enumerate() {
        assert_eq!(CATALOG[idx], entry.name);
        assert!(seen_names.insert(entry.name));
        assert_eq!(entry.side, ProviderSide::Host);
        assert!(is_known(entry.name));

        if entry.kind == ProviderKind::PlatformModule {
            platform_indices.push(idx);
        } else {
            runtime_count += 1;
        }
    }

    assert_eq!(runtime_count, 97);
    assert_eq!(platform_indices.len(), 13);
    let expected_indices: Vec<usize> = (28..=40).collect();
    assert_eq!(platform_indices, expected_indices);

    assert_eq!(PRODUCTION_CATALOG_ENTRIES[27].name, "speech.synthesize");
    assert_eq!(PRODUCTION_CATALOG_ENTRIES[41].name, "layout.self");

    let actual_platform_names: Vec<&str> = PRODUCTION_CATALOG_ENTRIES[28..=40]
        .iter()
        .map(|entry| entry.name)
        .collect();
    assert_eq!(actual_platform_names.as_slice(), &EXPECTED_PLATFORM_MODULES);

    for entry in &PRODUCTION_CATALOG_ENTRIES[28..=40] {
        let expected_ceiling = if entry.name == "AudioOut" {
            DefaultCeiling::Excluded
        } else {
            DefaultCeiling::Included
        };
        assert_eq!(entry.default_ceiling, expected_ceiling);
    }

    assert_eq!(
        min_purity_level_for_known_provider("Key"),
        PurityLevel::L1Pure
    );
    assert_eq!(
        min_purity_level_for_known_provider("loc.position"),
        PurityLevel::UnscopedImpure
    );
}

#[test]
fn default_ceiling_names_match_included_entries_and_exclude_all_sensor_caps() {
    let ceiling = default_ceiling_names();

    for entry in PRODUCTION_CATALOG_ENTRIES {
        let in_ceiling = ceiling.contains(entry.name);
        match entry.default_ceiling {
            DefaultCeiling::Included => {
                assert!(in_ceiling);
                assert!(!is_sensor_cap(entry.name));
            }
            DefaultCeiling::Excluded => {
                assert!(!in_ceiling);
            }
        }
    }

    for sensor in [
        "loc.position",
        "loc.watch",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
    ] {
        assert!(is_sensor_cap(sensor));
        assert!(!ceiling.contains(sensor));
    }
}

#[test]
fn client_catalog_entries_match_section_4_3_contract() {
    assert_eq!(CLIENT_PROVIDER_NAMESPACE, "client.");
    assert_eq!(CLIENT_CATALOG_ENTRIES.len(), 2);
    assert_eq!(MAX_CLIENT_FILE_READ_BYTES, 32_768);
    assert_eq!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES, 1_024);

    let names: Vec<&str> = CLIENT_CATALOG_ENTRIES.iter().map(|e| e.name).collect();
    assert_eq!(
        names.as_slice(),
        &[CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_NAME]
    );
    assert_eq!(CLIENT_FILE_READ_NAME, "client.file.read");
    assert_eq!(CLIENT_NOTIFY_NAME, "client.notify");

    for entry in CLIENT_CATALOG_ENTRIES {
        assert!(entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE));
        assert_eq!(entry.side, ProviderSide::Client);
        assert_eq!(entry.kind, ProviderKind::Request);
        assert_eq!(entry.required_scope, RequiredScope::Join);
        assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
        assert!(is_known(entry.name));
        assert!(!CATALOG.contains(&entry.name));
        assert!(CATALOG_ENTRIES.iter().any(|c| c.name == entry.name));
    }
}
