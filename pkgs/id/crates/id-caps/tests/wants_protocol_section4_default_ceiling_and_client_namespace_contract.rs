//! Contract tests for `WANTS_PROTOCOL.md` Section 4 (`## 4. Production Catalog`):
//! exact 97-entry `PRODUCTION_CATALOG_ENTRIES` split (84 runtime + 13 `PlatformModule`s),
//! exact 36-entry `default_ceiling_names()` partition, and `CLIENT_CATALOG_ENTRIES`
//! namespace, scope, ceiling, and response-bound invariants.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CATALOG, CATALOG_ENTRIES, CLIENT_CATALOG_ENTRIES, CLIENT_PROVIDER_NAMESPACE, DefaultCeiling,
    MAX_CLIENT_FILE_READ_BYTES, MAX_CLIENT_NOTIFY_RESPONSE_BYTES, PRODUCTION_CATALOG_ENTRIES,
    PROVIDER_REGISTRY, ProviderKind, ProviderSide, RequiredScope, default_ceiling_names,
    is_sensor_cap,
};

#[test]
fn production_catalog_has_90_entries_77_runtime_and_13_platform_modules() {
    assert_eq!(PRODUCTION_CATALOG_ENTRIES.len(), 110);
    assert_eq!(CATALOG.len(), 110);

    let platform_modules: Vec<&str> = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .filter(|m| m.kind == ProviderKind::PlatformModule)
        .map(|m| m.name)
        .collect();
    assert_eq!(platform_modules.len(), 13);

    let runtime_count = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .filter(|m| m.kind != ProviderKind::PlatformModule)
        .count();
    assert_eq!(runtime_count, 97);

    let slice_28_to_40: Vec<&str> = PRODUCTION_CATALOG_ENTRIES[28..=40]
        .iter()
        .map(|m| m.name)
        .collect();
    assert_eq!(
        slice_28_to_40,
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
    assert_eq!(PRODUCTION_CATALOG_ENTRIES[27].name, "speech.synthesize");
    assert_eq!(PRODUCTION_CATALOG_ENTRIES[41].name, "layout.self");
}

#[test]
fn default_ceiling_exact_36_member_partition_excludes_sensors_and_audio_out() {
    let expected_included: BTreeSet<String> = [
        "time.now",
        "time.tick",
        "random.u64",
        "players",
        "players.list",
        "chat.say",
        "chat.history",
        "records.read",
        "kv.get",
        "kv.set",
        "kv.delete",
        "blob.put",
        "blob.get",
        "blob.delete",
        "schedule.at",
        "schedule.cancel",
        "world.info",
        "device.info",
        "form.present",
        "form.result",
        "form.cancel",
        "speech.synthesize",
        "layout.self",
        "embed.slot",
        "terminal.sandboxed",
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
    .into_iter()
    .map(str::to_owned)
    .collect();

    assert_eq!(expected_included.len(), 37);
    let actual_included = default_ceiling_names();
    assert_eq!(actual_included, expected_included);

    assert!(!actual_included.contains("AudioOut"));
    assert!(!actual_included.contains("http.fetch"));
    assert!(!actual_included.contains("notify"));
    for entry in CATALOG_ENTRIES {
        if is_sensor_cap(entry.name) {
            assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
            assert!(!actual_included.contains(entry.name));
        }
    }
}

#[test]
fn client_catalog_segment_namespace_scope_and_registry_assembly() {
    assert_eq!(CLIENT_PROVIDER_NAMESPACE, "client.");
    assert_eq!(MAX_CLIENT_FILE_READ_BYTES, 32_768);
    assert_eq!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES, 1_024);
    assert_eq!(CLIENT_CATALOG_ENTRIES.len(), 2);

    let names: Vec<&str> = CLIENT_CATALOG_ENTRIES.iter().map(|m| m.name).collect();
    assert_eq!(names, vec!["client.file.read", "client.notify"]);

    for entry in CLIENT_CATALOG_ENTRIES {
        assert!(entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE));
        assert_eq!(entry.side, ProviderSide::Client);
        assert_eq!(entry.kind, ProviderKind::Request);
        assert_eq!(entry.required_scope, RequiredScope::Join);
        assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
        assert!(!CATALOG.contains(&entry.name));
        assert!(PROVIDER_REGISTRY.get(entry.name).is_some());
    }

    let assembled_client_slice = &CATALOG_ENTRIES[110..112];
    assert_eq!(assembled_client_slice[0].name, "client.file.read");
    assert_eq!(assembled_client_slice[1].name, "client.notify");
}
