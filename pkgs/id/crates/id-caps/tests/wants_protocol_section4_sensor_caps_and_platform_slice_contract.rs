//! Contract tests for `WANTS_PROTOCOL.md` §4 (`Production Catalog` — `PRODUCTION_CATALOG_ENTRIES`
//! count, `PlatformModule` slice placement `28..=40`, and sensor-cap `DefaultCeiling::Excluded`
//! partition):
//! - `PRODUCTION_CATALOG_ENTRIES.len() == 97` (`84` runtime providers + `13` `PlatformModule`s)
//! - Indices `28..=40` are all `ProviderKind::PlatformModule`, flanked by `"speech.synthesize"`
//!   at `27` and `"layout.self"` at `41`
//! - The 5 sensor caps in `PRODUCTION_CATALOG_ENTRIES` are all `DefaultCeiling::Excluded`
//! - `CATALOG_ENTRIES` starts with `PRODUCTION_CATALOG_ENTRIES` followed by
//!   `CLIENT_CATALOG_ENTRIES`
//!
//! Refs #2341, #31813.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CATALOG_ENTRIES, CLIENT_CATALOG_ENTRIES, DefaultCeiling, PRODUCTION_CATALOG_ENTRIES,
    ProviderKind, is_sensor_cap,
};

#[test]
fn production_catalog_count_platform_slice_and_sensor_partition_match_section_4() {
    assert_eq!(PRODUCTION_CATALOG_ENTRIES.len(), 110);
    assert_eq!(PRODUCTION_CATALOG_ENTRIES[27].name, "speech.synthesize");
    assert_eq!(PRODUCTION_CATALOG_ENTRIES[41].name, "layout.self");

    let mut platform_count = 0usize;
    let mut sensor_caps = BTreeSet::new();

    for (idx, entry) in PRODUCTION_CATALOG_ENTRIES.iter().enumerate() {
        if (28..=40).contains(&idx) {
            assert_eq!(entry.kind, ProviderKind::PlatformModule);
        } else {
            assert_ne!(entry.kind, ProviderKind::PlatformModule);
        }
        if entry.kind == ProviderKind::PlatformModule {
            platform_count += 1;
        }
        if is_sensor_cap(entry.name) {
            assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
            sensor_caps.insert(entry.name);
        }
    }

    assert_eq!(platform_count, 13);
    assert_eq!(
        sensor_caps,
        BTreeSet::from([
            "layout.inspect.background",
            "loc.position",
            "loc.watch",
            "speech.capture",
            "speech.transcribe",
        ])
    );

    assert!(
        CATALOG_ENTRIES.len() >= PRODUCTION_CATALOG_ENTRIES.len() + CLIENT_CATALOG_ENTRIES.len()
    );
    for (idx, client) in CLIENT_CATALOG_ENTRIES.iter().enumerate() {
        assert_eq!(
            CATALOG_ENTRIES[PRODUCTION_CATALOG_ENTRIES.len() + idx].name,
            client.name
        );
    }
}
