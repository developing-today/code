#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::ConfigDocument;
use id_config::storage::{
    ADVERTISED_OBJECT_STORE_ADAPTERS, ADVERTISED_STORE_ADAPTERS, DEFAULT_DURABILITY,
    DEFAULT_STORE_ADAPTER, ResolvedStorage, Storage, StoreBinding, SyncParticipation,
};

#[test]
fn default_storage_resolves_to_advertised_redb_fsync() {
    let resolved = Storage::default().resolved();
    assert!(resolved.is_default());
    assert_eq!(resolved, ResolvedStorage::default());
    assert_eq!(resolved.local_store.adapter, DEFAULT_STORE_ADAPTER);
    assert_eq!(resolved.local_store.durability, DEFAULT_DURABILITY);
    assert_eq!(resolved.event_log.adapter, DEFAULT_STORE_ADAPTER);
    assert!(resolved.object_store.is_none());
    assert!(ADVERTISED_STORE_ADAPTERS.iter().any(|a| a.name == "redb"));
    assert!(ADVERTISED_OBJECT_STORE_ADAPTERS.is_empty());
}

#[test]
fn sync_participation_wire_names_and_partial_override() {
    assert_eq!(SyncParticipation::Full.as_str(), "full");
    assert_eq!(SyncParticipation::None.as_str(), "none");

    let storage = Storage {
        local_store: Some(StoreBinding {
            adapter: None,
            durability: None,
            sync_participation: Some(SyncParticipation::None),
        }),
        event_log: None,
        object_store: None,
    };
    let resolved = storage.resolved();
    assert_eq!(resolved.local_store.adapter, "redb");
    assert_eq!(
        resolved.local_store.sync_participation,
        SyncParticipation::None
    );
}

#[test]
fn unadvertised_store_or_object_store_adapter_is_rejected() {
    let raw = r#"{
        "schema_version": 1,
        "config_id": "cfg-storage-b91",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 2, "max_bytes": 4096, "max_time_ms": 2000, "max_fan_out": 4},
        "storage": {
            "object_store": {"adapter": "s3"}
        }
    }"#;
    let doc: ConfigDocument = serde_json::from_str(raw).expect("valid JSON");
    assert!(doc.resolve().is_err());
}
