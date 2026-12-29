#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::{
    ADVERTISED_OBJECT_STORE_ADAPTERS, ADVERTISED_STORE_ADAPTERS, ConfigDocument, ConfigError,
    ObjectStoreBinding, ResolvedStorage, Storage, StoreBinding, SyncParticipation,
};

#[test]
fn advertised_adapters_and_defaults_are_consistent() {
    assert!(!ADVERTISED_STORE_ADAPTERS.is_empty());
    let redb = ADVERTISED_STORE_ADAPTERS
        .iter()
        .find(|adapter| adapter.name == "redb")
        .expect("redb adapter must be advertised");
    assert!(redb.supports_durability("fsync"));
    assert!(!redb.supports_durability("async"));
    assert!(ADVERTISED_OBJECT_STORE_ADAPTERS.is_empty());

    let default_storage = Storage::default();
    assert!(!default_storage.has_overrides());
    let resolved = default_storage.resolved();
    assert!(resolved.is_default());
    assert!(!resolved.has_object_store());
    assert_eq!(resolved, ResolvedStorage::default());
    assert_eq!(resolved.local_store.adapter, "redb");
    assert_eq!(resolved.local_store.durability, "fsync");
    assert_eq!(
        resolved.local_store.sync_participation,
        SyncParticipation::Full
    );
    assert!(resolved.local_store.sync_participation.is_synced());
    assert_eq!(resolved.local_store.sync_participation.as_str(), "full");
    assert_eq!(
        resolved.event_log.sync_participation,
        SyncParticipation::None
    );
    assert!(!resolved.event_log.sync_participation.is_synced());
    assert_eq!(resolved.event_log.sync_participation.as_str(), "none");
}

#[test]
fn explicit_overrides_preserve_defaults_for_absent_fields() {
    let storage = Storage {
        local_store: Some(StoreBinding {
            adapter: None,
            durability: None,
            sync_participation: Some(SyncParticipation::None),
        }),
        event_log: None,
        object_store: Some(ObjectStoreBinding {
            adapter: "s3".to_owned(),
            retention_class: None,
        }),
    };
    assert!(storage.has_overrides());
    let resolved = storage.resolved();
    assert!(!resolved.is_default());
    assert!(resolved.has_object_store());
    assert_eq!(resolved.local_store.adapter, "redb");
    assert_eq!(resolved.local_store.durability, "fsync");
    assert_eq!(
        resolved.local_store.sync_participation,
        SyncParticipation::None
    );
    let obj = resolved.object_store.as_ref().expect("object_store set");
    assert_eq!(obj.adapter, "s3");
    assert_eq!(obj.retention_class, "default");
}

#[test]
fn config_document_rejects_unadvertised_storage_adapter_and_durability() {
    let bad_adapter = r#"{
        "schema_version": 1,
        "config_id": "cfg-2000z",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/1.0"],
        "ceilings": { "max_hops": 4, "max_bytes": 1048576, "max_time_ms": 5000, "max_fan_out": 4 },
        "storage": {
            "local_store": { "adapter": "sqlite" }
        }
    }"#;
    let doc = ConfigDocument::parse(bad_adapter).expect("parses");
    // ConfigError carries no PartialEq: match the variant and fields.
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::UnadvertisedStorageAdapter { store: "local_store", adapter })
        if adapter == "sqlite"
    ));

    let bad_durability = r#"{
        "schema_version": 1,
        "config_id": "cfg-2000z",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/1.0"],
        "ceilings": { "max_hops": 4, "max_bytes": 1048576, "max_time_ms": 5000, "max_fan_out": 4 },
        "storage": {
            "event_log": { "adapter": "redb", "durability": "relaxed" }
        }
    }"#;
    let doc = ConfigDocument::parse(bad_durability).expect("parses");
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::UnadvertisedDurability { store: "event_log", adapter, durability })
        if adapter == "redb" && durability == "relaxed"
    ));
}

#[test]
fn config_document_rejects_empty_retention_class_and_unadvertised_object_store() {
    let empty_retention = r#"{
        "schema_version": 1,
        "config_id": "cfg-2000z",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/1.0"],
        "ceilings": { "max_hops": 4, "max_bytes": 1048576, "max_time_ms": 5000, "max_fan_out": 4 },
        "storage": {
            "object_store": { "adapter": "r2", "retention_class": "   " }
        }
    }"#;
    let doc = ConfigDocument::parse(empty_retention).expect("parses");
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::EmptyRetentionClass)
    ));

    let unadvertised_obj = r#"{
        "schema_version": 1,
        "config_id": "cfg-2000z",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/1.0"],
        "ceilings": { "max_hops": 4, "max_bytes": 1048576, "max_time_ms": 5000, "max_fan_out": 4 },
        "storage": {
            "object_store": { "adapter": "r2", "retention_class": "archive" }
        }
    }"#;
    let doc = ConfigDocument::parse(unadvertised_obj).expect("parses");
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::UnadvertisedStorageAdapter { store: "object_store", adapter })
        if adapter == "r2"
    ));
}
