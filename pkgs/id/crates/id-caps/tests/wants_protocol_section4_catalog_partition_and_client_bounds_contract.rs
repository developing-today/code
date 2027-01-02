//! Contract tests pinning `WANTS_PROTOCOL.md` Section 4
//! (`## 4. Production Catalog (PRODUCTION_CATALOG_ENTRIES: 97 entries)`):
//! exact 97-entry `ProviderKind` and `DefaultCeiling` partition (84 runtime
//! providers + 13 `PlatformModule`s at slice indices `28..=40`), §4.3
//! `CLIENT_CATALOG_ENTRIES` namespace / scope / ceiling / response bounds,
//! and sensor-cap default-ceiling exclusion.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CATALOG, CATALOG_ENTRIES, CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_MANIFEST,
    CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_MANIFEST, CLIENT_NOTIFY_NAME, CLIENT_PROVIDER_NAMESPACE,
    DefaultCeiling, MAX_CLIENT_FILE_READ_BYTES, MAX_CLIENT_NOTIFY_RESPONSE_BYTES,
    PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY, ProviderBound, ProviderKind, ProviderSide,
    RequiredScope, default_ceiling_names, is_known, is_sensor_cap,
};

#[test]
fn section_4_production_catalog_90_entries_exact_kind_and_ceiling_partition() {
    assert_eq!(PRODUCTION_CATALOG_ENTRIES.len(), 110);
    assert_eq!(CATALOG.len(), 110);

    let prod_names: Vec<&str> = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .map(|entry| entry.name)
        .collect();
    assert_eq!(prod_names, CATALOG);

    let mut request_count = 0usize;
    let mut subscriptions = Vec::new();
    let mut events = Vec::new();
    let mut platform_indices = Vec::new();
    let mut platform_names = Vec::new();

    for (idx, entry) in PRODUCTION_CATALOG_ENTRIES.iter().enumerate() {
        assert_eq!(entry.side, ProviderSide::Host);
        match entry.kind {
            ProviderKind::Request => request_count += 1,
            ProviderKind::Subscription => subscriptions.push(entry.name),
            ProviderKind::Event => events.push(entry.name),
            ProviderKind::PlatformModule => {
                platform_indices.push(idx);
                platform_names.push(entry.name);
            }
        }
    }

    assert_eq!(request_count, 85);
    assert_eq!(
        subscriptions,
        vec![
            "time.tick",
            "players",
            "loc.watch",
            "speech.capture",
            "ipc.subscribe",
            "boards",
            "chat",
            "feed",
            "issues",
            "media",
            "notes",
        ]
    );
    assert_eq!(events, vec!["form.result"]);
    assert_eq!(request_count + subscriptions.len() + events.len(), 97);
    assert_eq!(platform_indices, (28..=40).collect::<Vec<_>>());
    assert_eq!(PRODUCTION_CATALOG_ENTRIES[27].name, "speech.synthesize");
    assert_eq!(PRODUCTION_CATALOG_ENTRIES[41].name, "layout.self");
    assert_eq!(
        platform_names,
        vec![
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
        ]
    );

    for entry in &PRODUCTION_CATALOG_ENTRIES[28..=40] {
        let expected_ceiling = if entry.name == "AudioOut" {
            DefaultCeiling::Excluded
        } else {
            DefaultCeiling::Included
        };
        assert_eq!(entry.default_ceiling, expected_ceiling);
    }
}

#[test]
fn section_4_3_client_catalog_entries_namespace_scope_ceiling_and_bounds() {
    assert_eq!(CLIENT_PROVIDER_NAMESPACE, "client.");
    assert_eq!(CLIENT_FILE_READ_NAME, "client.file.read");
    assert_eq!(CLIENT_NOTIFY_NAME, "client.notify");
    assert_eq!(MAX_CLIENT_FILE_READ_BYTES, 32_768);
    assert_eq!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES, 1_024);
    assert_eq!(CLIENT_CATALOG_ENTRIES.len(), 2);

    let defaults = default_ceiling_names();
    for (offset, entry) in CLIENT_CATALOG_ENTRIES.iter().enumerate() {
        assert!(entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE));
        assert_eq!(entry.side, ProviderSide::Client);
        assert_eq!(entry.kind, ProviderKind::Request);
        assert_eq!(entry.required_scope, RequiredScope::Join);
        assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
        assert!(!CATALOG.contains(&entry.name));
        assert!(is_known(entry.name));
        assert!(!defaults.contains(entry.name));
        assert_eq!(PROVIDER_REGISTRY.get(entry.name), Some(entry));
        assert_eq!(
            CATALOG_ENTRIES[PRODUCTION_CATALOG_ENTRIES.len() + offset].name,
            entry.name
        );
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
}

#[test]
fn section_4_sensor_caps_and_default_ceiling_alignment() {
    let defaults = default_ceiling_names();
    let expected_sensors: BTreeSet<&str> = BTreeSet::from([
        "loc.position",
        "loc.watch",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
    ]);

    let actual_sensors: BTreeSet<&str> = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .filter(|entry| is_sensor_cap(entry.name))
        .map(|entry| entry.name)
        .collect();
    assert_eq!(actual_sensors, expected_sensors);

    for entry in PRODUCTION_CATALOG_ENTRIES {
        match entry.default_ceiling {
            DefaultCeiling::Included => {
                assert!(!is_sensor_cap(entry.name));
                assert!(defaults.contains(entry.name));
            }
            DefaultCeiling::Excluded => {
                assert!(!defaults.contains(entry.name));
            }
        }
    }
}
