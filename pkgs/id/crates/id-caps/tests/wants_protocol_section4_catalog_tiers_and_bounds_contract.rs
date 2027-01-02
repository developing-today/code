//! Contract tests locking Section 4 (`Production Catalog`, lines 252-375) of
//! `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md` against `id_caps::world_caps`:
//! - `PRODUCTION_CATALOG_ENTRIES` count (97: 84 runtime providers + 13
//!   `PlatformModule` entries at slice indices `28..=40`)
//! - `PlatformModule` default ceilings (`AudioOut` excluded; other 12 included)
//!   and sensor default ceilings (excluded)
//! - `CLIENT_CATALOG_ENTRIES` (`client.file.read`, `client.notify`) namespace,
//!   scope, ceiling, bounds, and placement in `CATALOG_ENTRIES` after
//!   `PRODUCTION_CATALOG_ENTRIES` without altering legacy `CATALOG`.

use id_caps::world_caps::{
    CATALOG, CATALOG_ENTRIES, CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_NAME,
    CLIENT_PROVIDER_NAMESPACE, DefaultCeiling, MAX_ARGS_BYTES, MAX_CLIENT_FILE_READ_BYTES,
    MAX_CLIENT_NOTIFY_RESPONSE_BYTES, PRODUCTION_CATALOG_ENTRIES, ProviderBound, ProviderKind,
    ProviderSide, RequiredScope,
};

const PLATFORM_MODULE_NAMES: [&str; 13] = [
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

const SENSOR_CAP_NAMES: [&str; 5] = [
    "loc.position",
    "loc.watch",
    "speech.transcribe",
    "speech.capture",
    "layout.inspect.background",
];

#[test]
fn section4_production_catalog_layout_and_counts_match_spec() {
    assert_eq!(PRODUCTION_CATALOG_ENTRIES.len(), 110);
    assert_eq!(CATALOG.len(), PRODUCTION_CATALOG_ENTRIES.len());

    let runtime_count = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .filter(|entry| entry.kind != ProviderKind::PlatformModule)
        .count();
    let platform_count = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .filter(|entry| entry.kind == ProviderKind::PlatformModule)
        .count();
    assert_eq!(runtime_count, 97);
    assert_eq!(platform_count, 13);

    assert_eq!(PRODUCTION_CATALOG_ENTRIES[27].name, "speech.synthesize");
    assert_eq!(PRODUCTION_CATALOG_ENTRIES[41].name, "layout.self");

    for (offset, expected_name) in PLATFORM_MODULE_NAMES.iter().enumerate() {
        let entry = &PRODUCTION_CATALOG_ENTRIES[28 + offset];
        assert_eq!(entry.name, *expected_name);
        assert_eq!(entry.kind, ProviderKind::PlatformModule);
        let expected_ceiling = if *expected_name == "AudioOut" {
            DefaultCeiling::Excluded
        } else {
            DefaultCeiling::Included
        };
        assert_eq!(entry.default_ceiling, expected_ceiling);
    }

    for (entry, legacy_name) in PRODUCTION_CATALOG_ENTRIES.iter().zip(CATALOG.iter()) {
        assert_eq!(entry.name, *legacy_name);
        assert_eq!(entry.side, ProviderSide::Host);
        assert_eq!(entry.side_contract_violation(), None);
    }
}

#[test]
fn section4_sensor_capabilities_are_excluded_from_default_ceiling() {
    for sensor_name in SENSOR_CAP_NAMES {
        let found = PRODUCTION_CATALOG_ENTRIES
            .iter()
            .find(|entry| entry.name == sensor_name);
        assert!(found.is_some(), "missing documented sensor capability");
        if let Some(entry) = found {
            assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
            assert_eq!(entry.side, ProviderSide::Host);
        }
    }
}

#[test]
fn section4_client_catalog_segment_matches_spec_and_bounds() {
    assert_eq!(CLIENT_CATALOG_ENTRIES.len(), 2);
    assert_eq!(CLIENT_CATALOG_ENTRIES[0].name, CLIENT_FILE_READ_NAME);
    assert_eq!(CLIENT_CATALOG_ENTRIES[1].name, CLIENT_NOTIFY_NAME);

    for entry in CLIENT_CATALOG_ENTRIES {
        assert!(entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE));
        assert_eq!(entry.side, ProviderSide::Client);
        assert_eq!(entry.kind, ProviderKind::Request);
        assert_eq!(entry.required_scope, RequiredScope::Join);
        assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
        assert_eq!(entry.side_contract_violation(), None);
        assert!(!CATALOG.contains(&entry.name));
    }

    assert_eq!(
        CLIENT_CATALOG_ENTRIES[0].bounds,
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::ResponseBytes(MAX_CLIENT_FILE_READ_BYTES),
        ]
    );
    assert_eq!(
        CLIENT_CATALOG_ENTRIES[1].bounds,
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::ResponseBytes(MAX_CLIENT_NOTIFY_RESPONSE_BYTES),
        ]
    );

    let prod_len = PRODUCTION_CATALOG_ENTRIES.len();
    assert!(CATALOG_ENTRIES.len() >= prod_len + CLIENT_CATALOG_ENTRIES.len());
    assert_eq!(
        CATALOG_ENTRIES[prod_len].name,
        CLIENT_CATALOG_ENTRIES[0].name
    );
    assert_eq!(
        CATALOG_ENTRIES[prod_len + 1].name,
        CLIENT_CATALOG_ENTRIES[1].name
    );
}
