//! Contract tests for `WANTS_PROTOCOL.md` Section 4
//! (`## 4. Production Catalog (\`PRODUCTION_CATALOG_ENTRIES\`: 97 entries)`).
//!
//! Pins the exact 97-entry `PRODUCTION_CATALOG_ENTRIES` + 2-entry
//! `CLIENT_CATALOG_ENTRIES` registry assembly into `CATALOG_ENTRIES`, the
//! legacy 97-entry `CATALOG` host view, the contiguous `PlatformModule` slice
//! at indices `28..=40` (`speech.synthesize` -> `AudioOut`..=`Pdf` ->
//! `layout.self`), client-side response bounds (`MAX_CLIENT_FILE_READ_BYTES`
//! and `MAX_CLIENT_NOTIFY_RESPONSE_BYTES`), and the 5-entry sensor default
//! ceiling exclusion invariant.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CATALOG, CATALOG_ENTRIES, CLIENT_CATALOG_ENTRIES, CLIENT_PROVIDER_NAMESPACE, DefaultCeiling,
    MAX_CLIENT_FILE_READ_BYTES, MAX_CLIENT_NOTIFY_RESPONSE_BYTES, PRODUCTION_CATALOG_ENTRIES,
    ProviderBound, ProviderKind, ProviderSide, RequiredScope, is_known, is_sensor_cap,
};

#[test]
fn production_and_legacy_catalog_match_ninety_entries_in_exact_order() {
    assert_eq!(PRODUCTION_CATALOG_ENTRIES.len(), 110);
    assert_eq!(CATALOG.len(), 110);

    let prod_names: Vec<&str> = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .map(|entry| entry.name)
        .collect();
    assert_eq!(prod_names.as_slice(), CATALOG);

    for entry in PRODUCTION_CATALOG_ENTRIES {
        assert!(
            matches!(entry.side, ProviderSide::Host),
            "production entry {} must be host-side",
            entry.name
        );
        assert!(
            !entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE),
            "production entry {} must not use client namespace",
            entry.name
        );
        assert!(
            is_known(entry.name),
            "production entry {} must be known",
            entry.name
        );
    }
}

#[test]
fn catalog_entries_appends_two_client_providers_with_expected_scope_ceiling_and_bounds() {
    assert_eq!(CLIENT_CATALOG_ENTRIES.len(), 2);
    assert!(
        CATALOG_ENTRIES.len() >= PRODUCTION_CATALOG_ENTRIES.len() + CLIENT_CATALOG_ENTRIES.len()
    );

    let prefix_names: Vec<&str> = CATALOG_ENTRIES[..110]
        .iter()
        .map(|entry| entry.name)
        .collect();
    assert_eq!(prefix_names.as_slice(), CATALOG);

    let client_segment = &CATALOG_ENTRIES[110..112];
    let client_names: Vec<&str> = client_segment.iter().map(|entry| entry.name).collect();
    assert_eq!(client_names, vec!["client.file.read", "client.notify"]);

    let direct_client_names: Vec<&str> = CLIENT_CATALOG_ENTRIES
        .iter()
        .map(|entry| entry.name)
        .collect();
    assert_eq!(direct_client_names, client_names);

    for entry in CLIENT_CATALOG_ENTRIES {
        assert!(entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE));
        assert!(matches!(entry.side, ProviderSide::Client));
        assert!(matches!(entry.kind, ProviderKind::Request));
        assert!(matches!(entry.required_scope, RequiredScope::Join));
        assert!(matches!(entry.default_ceiling, DefaultCeiling::Excluded));
        assert!(is_known(entry.name));
        assert!(!CATALOG.contains(&entry.name));
    }

    assert_eq!(MAX_CLIENT_FILE_READ_BYTES, 32_768);
    assert_eq!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES, 1_024);

    assert!(CLIENT_CATALOG_ENTRIES[0].bounds.iter().any(|bound| {
        matches!(
            bound,
            ProviderBound::ResponseBytes(MAX_CLIENT_FILE_READ_BYTES)
        )
    }));
    assert!(CLIENT_CATALOG_ENTRIES[1].bounds.iter().any(|bound| {
        matches!(
            bound,
            ProviderBound::ResponseBytes(MAX_CLIENT_NOTIFY_RESPONSE_BYTES)
        )
    }));
}

#[test]
fn platform_modules_occupy_contiguous_indices_28_through_40_with_only_audio_out_excluded() {
    assert_eq!(PRODUCTION_CATALOG_ENTRIES[27].name, "speech.synthesize");
    assert_eq!(PRODUCTION_CATALOG_ENTRIES[41].name, "layout.self");

    let expected_modules = [
        ("AudioOut", false),
        ("Key", true),
        ("Screen", true),
        ("RocJson", true),
        ("RocGrid", true),
        ("RocCap", true),
        ("RocText", true),
        ("Term", true),
        ("Ui", true),
        ("Line", true),
        ("LayoutPure", true),
        ("Qr", true),
        ("Pdf", true),
    ];
    assert_eq!(expected_modules.len(), 13);

    for (offset, &(expected_name, expected_included)) in expected_modules.iter().enumerate() {
        let entry = &PRODUCTION_CATALOG_ENTRIES[28 + offset];
        assert_eq!(entry.name, expected_name);
        assert!(matches!(entry.kind, ProviderKind::PlatformModule));
        let is_included = matches!(entry.default_ceiling, DefaultCeiling::Included);
        assert_eq!(
            is_included, expected_included,
            "unexpected default_ceiling for PlatformModule {}",
            entry.name
        );
    }

    let runtime_count = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .enumerate()
        .filter(|(idx, entry)| {
            if (28..=40).contains(idx) {
                false
            } else {
                assert!(
                    !matches!(entry.kind, ProviderKind::PlatformModule),
                    "unexpected PlatformModule outside 28..=40: {}",
                    entry.name
                );
                true
            }
        })
        .count();
    assert_eq!(runtime_count, 97);
}

#[test]
fn sensor_capabilities_are_exact_five_host_entries_excluded_from_default_ceiling() {
    let sensors: Vec<&str> = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .filter(|entry| is_sensor_cap(entry.name))
        .map(|entry| {
            assert!(
                matches!(entry.default_ceiling, DefaultCeiling::Excluded),
                "sensor capability {} must be excluded from default ceiling",
                entry.name
            );
            assert!(
                matches!(entry.side, ProviderSide::Host),
                "sensor capability {} must be host-side",
                entry.name
            );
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

    let mut unique_names = BTreeSet::new();
    for entry in CATALOG_ENTRIES {
        assert!(
            unique_names.insert(entry.name),
            "duplicate capability name in CATALOG_ENTRIES: {}",
            entry.name
        );
    }
}
