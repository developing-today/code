//! Contract tests for `WANTS_PROTOCOL.md` Section 4 (Production Catalog,
//! `PlatformModule` slice placement, sensor ceiling partition, and
//! `CLIENT_CATALOG_ENTRIES` response bounds).

use id_caps::world_caps::{
    CATALOG, CATALOG_ENTRIES, CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_MANIFEST,
    CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_MANIFEST, CLIENT_NOTIFY_NAME, CLIENT_PROVIDER_NAMESPACE,
    DefaultCeiling, MAX_CLIENT_FILE_READ_BYTES, MAX_CLIENT_NOTIFY_RESPONSE_BYTES,
    PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY, ProviderBound, ProviderKind, ProviderSide,
    RequiredScope, is_sensor_cap,
};

#[test]
fn section4_production_catalog_platform_module_slice_and_kind_partition() {
    assert_eq!(PRODUCTION_CATALOG_ENTRIES.len(), 110);
    assert_eq!(CATALOG.len(), 110);

    for (entry, &legacy_name) in PRODUCTION_CATALOG_ENTRIES.iter().zip(CATALOG.iter()) {
        assert_eq!(entry.name, legacy_name);
        assert_eq!(entry.side, ProviderSide::Host);
    }

    assert_eq!(PRODUCTION_CATALOG_ENTRIES[27].name, "speech.synthesize");
    assert_eq!(PRODUCTION_CATALOG_ENTRIES[41].name, "layout.self");

    let expected_platform_modules: [(&str, DefaultCeiling); 13] = [
        ("AudioOut", DefaultCeiling::Excluded),
        ("Key", DefaultCeiling::Included),
        ("Screen", DefaultCeiling::Included),
        ("RocJson", DefaultCeiling::Included),
        ("RocGrid", DefaultCeiling::Included),
        ("RocCap", DefaultCeiling::Included),
        ("RocText", DefaultCeiling::Included),
        ("Term", DefaultCeiling::Included),
        ("Ui", DefaultCeiling::Included),
        ("Line", DefaultCeiling::Included),
        ("LayoutPure", DefaultCeiling::Included),
        ("Qr", DefaultCeiling::Included),
        ("Pdf", DefaultCeiling::Included),
    ];

    let platform_slice = &PRODUCTION_CATALOG_ENTRIES[28..=40];
    assert_eq!(platform_slice.len(), expected_platform_modules.len());
    for (entry, (expected_name, expected_ceiling)) in
        platform_slice.iter().zip(expected_platform_modules.iter())
    {
        assert_eq!(entry.name, *expected_name);
        assert_eq!(entry.kind, ProviderKind::PlatformModule);
        assert_eq!(entry.default_ceiling, *expected_ceiling);
    }

    let mut request_count: usize = 0;
    let mut subscription_names: Vec<&str> = Vec::new();
    let mut event_names: Vec<&str> = Vec::new();
    let mut platform_count: usize = 0;

    for entry in PRODUCTION_CATALOG_ENTRIES {
        match entry.kind {
            ProviderKind::Request => request_count += 1,
            ProviderKind::Subscription => subscription_names.push(entry.name),
            ProviderKind::Event => event_names.push(entry.name),
            ProviderKind::PlatformModule => platform_count += 1,
        }
    }

    assert_eq!(platform_count, 13);
    assert_eq!(
        request_count + subscription_names.len() + event_names.len(),
        97
    );
    assert_eq!(
        subscription_names,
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
            "notes"
        ]
    );
    assert_eq!(event_names, vec!["form.result"]);
}

#[test]
fn section4_sensor_partition_and_default_ceiling_alignment() {
    let expected_sensors: [&str; 5] = [
        "loc.position",
        "loc.watch",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
    ];

    let mut observed_sensors: Vec<&str> = Vec::new();
    for entry in PRODUCTION_CATALOG_ENTRIES
        .iter()
        .chain(CLIENT_CATALOG_ENTRIES.iter())
    {
        if is_sensor_cap(entry.name) {
            observed_sensors.push(entry.name);
            assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
        }
    }
    assert_eq!(observed_sensors, expected_sensors);

    let default_names = PROVIDER_REGISTRY.default_ceiling_names();
    for entry in PROVIDER_REGISTRY.entries() {
        let in_default = default_names.contains(entry.name);
        match entry.default_ceiling {
            DefaultCeiling::Included => {
                assert!(in_default);
                assert!(!is_sensor_cap(entry.name));
                assert_eq!(entry.side, ProviderSide::Host);
            }
            DefaultCeiling::Excluded => {
                assert!(!in_default);
            }
        }
    }
}

#[test]
fn section4_client_catalog_segment_registry_lookup_and_response_bounds() {
    assert_eq!(CLIENT_PROVIDER_NAMESPACE, "client.");
    assert_eq!(CLIENT_CATALOG_ENTRIES.len(), 2);
    assert_eq!(CLIENT_FILE_READ_NAME, "client.file.read");
    assert_eq!(CLIENT_NOTIFY_NAME, "client.notify");
    assert_eq!(MAX_CLIENT_FILE_READ_BYTES, 32_768);
    assert_eq!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES, 1024);

    assert!(
        CATALOG_ENTRIES.len() >= PRODUCTION_CATALOG_ENTRIES.len() + CLIENT_CATALOG_ENTRIES.len()
    );

    let client_segment = &CATALOG_ENTRIES[PRODUCTION_CATALOG_ENTRIES.len()
        ..PRODUCTION_CATALOG_ENTRIES.len() + CLIENT_CATALOG_ENTRIES.len()];
    assert_eq!(client_segment.len(), 2);
    assert_eq!(client_segment[0].name, CLIENT_FILE_READ_NAME);
    assert_eq!(client_segment[1].name, CLIENT_NOTIFY_NAME);

    for entry in CLIENT_CATALOG_ENTRIES {
        assert!(entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE));
        assert!(!CATALOG.contains(&entry.name));
        assert_eq!(entry.side, ProviderSide::Client);
        assert_eq!(entry.kind, ProviderKind::Request);
        assert_eq!(entry.required_scope, RequiredScope::Join);
        assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);

        let looked_up = PROVIDER_REGISTRY.get(entry.name);
        assert!(looked_up.is_some());
        if let Some(found) = looked_up {
            assert_eq!(found.name, entry.name);
            assert_eq!(found.side, ProviderSide::Client);
            assert_eq!(found.default_ceiling, DefaultCeiling::Excluded);
        }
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
