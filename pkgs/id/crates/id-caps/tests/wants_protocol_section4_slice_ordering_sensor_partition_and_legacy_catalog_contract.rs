//! Contract tests locking `WANTS_PROTOCOL.md` Section 4
//! (`## 4. Production Catalog`, subsections `4.1`, `4.2`, and `4.3`) against
//! `PRODUCTION_CATALOG_ENTRIES`, `CLIENT_CATALOG_ENTRIES`, `CATALOG_ENTRIES`,
//! legacy host `CATALOG`, and `is_sensor_cap` in `id_caps::world_caps`.

use id_caps::world_caps::{
    CATALOG, CATALOG_ENTRIES, CLIENT_CATALOG_ENTRIES, CLIENT_PROVIDER_NAMESPACE, DefaultCeiling,
    PRODUCTION_CATALOG_ENTRIES, ProviderKind, ProviderSide, RequiredScope, is_sensor_cap,
};

#[test]
fn section4_production_catalog_exact_counts_and_platform_module_slice_indices() {
    assert_eq!(PRODUCTION_CATALOG_ENTRIES.len(), 110);

    let mut requests = 0usize;
    let mut subscriptions = 0usize;
    let mut events = 0usize;
    let mut platform_modules = 0usize;
    let mut sub_names = Vec::new();
    let mut event_names = Vec::new();

    for entry in PRODUCTION_CATALOG_ENTRIES {
        assert_eq!(entry.side, ProviderSide::Host);
        assert_eq!(entry.side_contract_violation(), None);
        match entry.kind {
            ProviderKind::Request => requests += 1,
            ProviderKind::Subscription => {
                subscriptions += 1;
                sub_names.push(entry.name);
            }
            ProviderKind::Event => {
                events += 1;
                event_names.push(entry.name);
            }
            ProviderKind::PlatformModule => platform_modules += 1,
        }
    }

    assert_eq!(requests, 85);
    assert_eq!(subscriptions, 11);
    assert_eq!(events, 1);
    assert_eq!(platform_modules, 13);
    assert_eq!(requests + subscriptions + events, 97);
    assert_eq!(
        sub_names,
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

    // WANTS_PROTOCOL.md Section 4: the 13 PlatformModule entries occupy indices 28..=40
    // directly between `speech.synthesize` (27) and `layout.self` (41).
    assert_eq!(PRODUCTION_CATALOG_ENTRIES[27].name, "speech.synthesize");
    assert_eq!(PRODUCTION_CATALOG_ENTRIES[41].name, "layout.self");

    let expected_modules = [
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

    for (offset, (expected_name, expected_ceiling)) in expected_modules.iter().enumerate() {
        let entry = &PRODUCTION_CATALOG_ENTRIES[28 + offset];
        assert_eq!(entry.name, *expected_name);
        assert_eq!(entry.kind, ProviderKind::PlatformModule);
        assert_eq!(entry.default_ceiling, *expected_ceiling);
    }

    // No PlatformModule entries appear outside slice indices 28..=40.
    for (idx, entry) in PRODUCTION_CATALOG_ENTRIES.iter().enumerate() {
        if !(28..=40).contains(&idx) {
            assert_ne!(
                entry.kind,
                ProviderKind::PlatformModule,
                "unexpected PlatformModule at index {idx}: {}",
                entry.name
            );
        }
    }
}

#[test]
fn section4_sensor_capability_partition_is_exact_and_excluded_by_default() {
    let sensors: Vec<&str> = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .filter(|entry| is_sensor_cap(entry.name))
        .map(|entry| {
            assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
            assert_eq!(entry.side, ProviderSide::Host);
            entry.name
        })
        .collect();

    assert_eq!(
        sensors,
        vec![
            "loc.position",
            "loc.watch",
            "speech.transcribe",
            "speech.capture",
            "layout.inspect.background",
        ]
    );

    // Client-side providers are not classified as host sensor capabilities.
    for entry in CLIENT_CATALOG_ENTRIES {
        assert!(!is_sensor_cap(entry.name));
    }
}

#[test]
fn section4_3_legacy_host_catalog_and_client_segment_assembly_contract() {
    // Legacy host CATALOG preserves the 97 production host entries in exact order
    // without including CLIENT_CATALOG_ENTRIES.
    assert_eq!(CATALOG.len(), PRODUCTION_CATALOG_ENTRIES.len());
    for (name, entry) in CATALOG.iter().zip(PRODUCTION_CATALOG_ENTRIES.iter()) {
        assert_eq!(*name, entry.name);
        assert!(!name.starts_with(CLIENT_PROVIDER_NAMESPACE));
    }

    // CLIENT_CATALOG_ENTRIES registers exactly 2 client-side request providers.
    assert_eq!(CLIENT_CATALOG_ENTRIES.len(), 2);
    assert_eq!(CLIENT_CATALOG_ENTRIES[0].name, "client.file.read");
    assert_eq!(CLIENT_CATALOG_ENTRIES[1].name, "client.notify");
    for entry in CLIENT_CATALOG_ENTRIES {
        assert!(entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE));
        assert_eq!(entry.side, ProviderSide::Client);
        assert_eq!(entry.kind, ProviderKind::Request);
        assert_eq!(entry.required_scope, RequiredScope::Join);
        assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
        assert_eq!(entry.side_contract_violation(), None);
    }

    // CATALOG_ENTRIES starts with all 97 production entries followed immediately by
    // the 2 client entries (with any test-provider entry appended strictly after).
    assert!(
        CATALOG_ENTRIES.len() >= PRODUCTION_CATALOG_ENTRIES.len() + CLIENT_CATALOG_ENTRIES.len()
    );
    for (idx, entry) in PRODUCTION_CATALOG_ENTRIES.iter().enumerate() {
        assert_eq!(CATALOG_ENTRIES[idx].name, entry.name);
    }
    for (offset, entry) in CLIENT_CATALOG_ENTRIES.iter().enumerate() {
        assert_eq!(
            CATALOG_ENTRIES[PRODUCTION_CATALOG_ENTRIES.len() + offset].name,
            entry.name
        );
    }
}
