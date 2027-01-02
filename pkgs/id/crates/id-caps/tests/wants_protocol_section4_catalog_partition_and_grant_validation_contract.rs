//! Contract tests for `WANTS_PROTOCOL.md` §4 (Production Catalog — §4.1, §4.2 & §4.3):
//! - `PRODUCTION_CATALOG_ENTRIES` 97-entry partition: 84 runtime providers + 13 `PlatformModule`s
//!   at slice indices `28..=40` between `speech.synthesize` and `layout.self`
//! - `AudioOut` as the sole `DefaultCeiling::Excluded` `PlatformModule`
//! - `CLIENT_CATALOG_ENTRIES` 2 `ProviderSide::Client` providers under `CLIENT_PROVIDER_NAMESPACE`
//!   with `RequiredScope::Join` and `DefaultCeiling::Excluded`
//! - Sensor capabilities exclusion from `default_ceiling_names()` and `validate_grant_names()`
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{
    CATALOG_ENTRIES, CLIENT_CATALOG_ENTRIES, CLIENT_PROVIDER_NAMESPACE, DefaultCeiling,
    PRODUCTION_CATALOG_ENTRIES, ProviderKind, ProviderSide, RequiredScope, default_ceiling_names,
    is_known, is_sensor_cap, validate_grant_names,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn production_catalog_partitions_77_runtime_and_13_platform_modules_at_exact_indices() {
    assert_eq!(PRODUCTION_CATALOG_ENTRIES.len(), 110);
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
    let slice = &PRODUCTION_CATALOG_ENTRIES[28..=40];
    assert_eq!(slice.len(), expected_modules.len());
    for (entry, (name, ceiling)) in slice.iter().zip(expected_modules) {
        assert_eq!(entry.name, name);
        assert_eq!(entry.kind, ProviderKind::PlatformModule);
        assert_eq!(entry.default_ceiling, ceiling);
    }

    let platform_count = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .filter(|e| e.kind == ProviderKind::PlatformModule)
        .count();
    let runtime_count = PRODUCTION_CATALOG_ENTRIES.len() - platform_count;
    assert_eq!(platform_count, 13);
    assert_eq!(runtime_count, 97);
}

#[test]
fn client_catalog_entries_follow_production_and_enforce_client_namespace_and_defaults() {
    assert_eq!(CLIENT_PROVIDER_NAMESPACE, "client.");
    assert_eq!(CLIENT_CATALOG_ENTRIES.len(), 2);

    let names: Vec<&str> = CLIENT_CATALOG_ENTRIES.iter().map(|e| e.name).collect();
    assert_eq!(names, vec!["client.file.read", "client.notify"]);

    for entry in CLIENT_CATALOG_ENTRIES {
        assert!(entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE));
        assert_eq!(entry.side, ProviderSide::Client);
        assert_eq!(entry.kind, ProviderKind::Request);
        assert_eq!(entry.required_scope, RequiredScope::Join);
        assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
        assert!(is_known(entry.name));
    }

    // CLIENT_CATALOG_ENTRIES are assembled immediately after PRODUCTION_CATALOG_ENTRIES.
    assert!(
        CATALOG_ENTRIES.len() >= PRODUCTION_CATALOG_ENTRIES.len() + CLIENT_CATALOG_ENTRIES.len()
    );
    let assembled_client = &CATALOG_ENTRIES[110..112];
    assert_eq!(assembled_client[0].name, "client.file.read");
    assert_eq!(assembled_client[1].name, "client.notify");
}

#[test]
fn sensor_caps_are_excluded_from_default_ceiling_and_validate_grant_names_enforces_catalog()
-> TestResult {
    let defaults = default_ceiling_names();
    let expected_sensors = [
        "loc.position",
        "loc.watch",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
    ];
    let mut catalog_sensors: Vec<&str> = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .filter(|e| is_sensor_cap(e.name))
        .map(|e| e.name)
        .collect();
    catalog_sensors.sort_unstable();
    let mut expected_sorted = expected_sensors.to_vec();
    expected_sorted.sort_unstable();
    assert_eq!(catalog_sensors, expected_sorted);

    for sensor in expected_sensors {
        assert!(!defaults.contains(sensor));
    }
    assert!(!defaults.contains("http.fetch"));
    assert!(!defaults.contains("notify"));
    assert!(!defaults.contains("client.file.read"));
    assert!(!defaults.contains("client.notify"));
    assert!(defaults.contains("time.now"));
    assert!(defaults.contains("Key"));

    validate_grant_names(&[
        "*".to_owned(),
        "time.now".to_owned(),
        "client.file.read".to_owned(),
    ])?;
    let Err(err) = validate_grant_names(&["not.a.known.cap".to_owned()]) else {
        return Err("expected unknown capability name to fail validate_grant_names".into());
    };
    assert!(err.to_string().contains("not.a.known.cap"));
    Ok(())
}
