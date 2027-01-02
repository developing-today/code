//! Contract tests for `WANTS_PROTOCOL.md` Section 4 ("Production Catalog")
//! covering `default_ceiling_from`, `CATALOG` vs `CATALOG_ENTRIES` assembly,
//! the 13 `PlatformModule` slice at indices `28..=40` (`AudioOut` excluded,
//! remaining 12 included), and `CLIENT_CATALOG_ENTRIES` (`ProviderSide::Client`,
//! `CLIENT_PROVIDER_NAMESPACE`, `RequiredScope::Join`, `DefaultCeiling::Excluded`).

use id_caps::world_caps::{
    CATALOG, CATALOG_ENTRIES, CLIENT_CATALOG_ENTRIES, CLIENT_PROVIDER_NAMESPACE, DefaultCeiling,
    MAX_CLIENT_FILE_READ_BYTES, MAX_CLIENT_NOTIFY_RESPONSE_BYTES, ProviderKind, ProviderSide,
    RequiredScope, default_ceiling_from, is_known,
};

#[test]
fn production_catalog_has_ninety_host_entries_and_platform_slice_at_28_through_40() {
    assert_eq!(CATALOG.len(), 110);
    assert!(CATALOG_ENTRIES.len() >= 112);

    let prod_slice = &CATALOG_ENTRIES[..110];
    for (idx, entry) in prod_slice.iter().enumerate() {
        assert_eq!(entry.name, CATALOG[idx]);
        assert_eq!(entry.side, ProviderSide::Host);
        assert!(
            !entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE),
            "host entry {} must not use client namespace",
            entry.name
        );
    }

    let expected_platform = [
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

    assert_eq!(prod_slice[27].name, "speech.synthesize");
    assert_eq!(prod_slice[41].name, "layout.self");

    let platform_slice = &prod_slice[28..=40];
    assert_eq!(platform_slice.len(), expected_platform.len());
    for (entry, (name, ceiling)) in platform_slice.iter().zip(expected_platform.iter()) {
        assert_eq!(entry.name, *name);
        assert_eq!(entry.kind, ProviderKind::PlatformModule);
        assert_eq!(entry.default_ceiling, *ceiling);
    }

    let runtime_count = prod_slice
        .iter()
        .filter(|e| e.kind != ProviderKind::PlatformModule)
        .count();
    let platform_count = prod_slice
        .iter()
        .filter(|e| e.kind == ProviderKind::PlatformModule)
        .count();
    assert_eq!(runtime_count, 97);
    assert_eq!(platform_count, 13);
}

#[test]
fn default_ceiling_from_excludes_client_entries_and_sensor_providers() {
    assert_eq!(CLIENT_PROVIDER_NAMESPACE, "client.");
    assert_eq!(CLIENT_CATALOG_ENTRIES.len(), 2);
    assert_eq!(MAX_CLIENT_FILE_READ_BYTES, 32_768);
    assert_eq!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES, 1_024);

    let client_ceiling = default_ceiling_from(CLIENT_CATALOG_ENTRIES);
    assert!(client_ceiling.is_empty());

    let expected_client_names = ["client.file.read", "client.notify"];
    for (entry, expected_name) in CLIENT_CATALOG_ENTRIES
        .iter()
        .zip(expected_client_names.iter())
    {
        assert_eq!(entry.name, *expected_name);
        assert!(entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE));
        assert_eq!(entry.kind, ProviderKind::Request);
        assert_eq!(entry.side, ProviderSide::Client);
        assert_eq!(entry.required_scope, RequiredScope::Join);
        assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
        assert!(!CATALOG.contains(&entry.name));
        assert!(is_known(entry.name));
    }

    assert_eq!(CATALOG_ENTRIES[110].name, "client.file.read");
    assert_eq!(CATALOG_ENTRIES[111].name, "client.notify");

    let full_ceiling = default_ceiling_from(CATALOG_ENTRIES);
    for excluded in [
        "client.file.read",
        "client.notify",
        "AudioOut",
        "loc.position",
        "loc.watch",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
        "http.fetch",
        "notify",
    ] {
        assert!(
            !full_ceiling.contains(excluded),
            "expected {excluded} to be excluded from default_ceiling_from(CATALOG_ENTRIES)"
        );
    }

    for included in [
        "time.now",
        "time.tick",
        "players",
        "chat.say",
        "speech.synthesize",
        "layout.self",
        "Key",
        "Pdf",
    ] {
        assert!(
            full_ceiling.contains(included),
            "expected {included} to be included in default_ceiling_from(CATALOG_ENTRIES)"
        );
    }
}
