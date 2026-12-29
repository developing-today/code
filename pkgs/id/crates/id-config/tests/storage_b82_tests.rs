#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::storage::{
    ADVERTISED_OBJECT_STORE_ADAPTERS, ADVERTISED_STORE_ADAPTERS, DEFAULT_DURABILITY,
    DEFAULT_RETENTION_CLASS, DEFAULT_STORE_ADAPTER, ObjectStoreBinding, Storage, StoreBinding,
    SyncParticipation,
};

#[test]
fn storage_constants_and_default_resolution() {
    assert!(!ADVERTISED_STORE_ADAPTERS.is_empty());
    assert!(ADVERTISED_OBJECT_STORE_ADAPTERS.is_empty());
    assert_eq!(DEFAULT_STORE_ADAPTER, "redb");
    assert_eq!(DEFAULT_DURABILITY, "fsync");
    assert_eq!(DEFAULT_RETENTION_CLASS, "default");

    let resolved = Storage::default().resolved();
    assert!(resolved.is_default());
    assert_eq!(resolved.local_store.adapter, DEFAULT_STORE_ADAPTER);
    assert_eq!(resolved.local_store.durability, DEFAULT_DURABILITY);
    assert_eq!(
        resolved.local_store.sync_participation,
        SyncParticipation::Full
    );
    assert_eq!(
        resolved.event_log.sync_participation,
        SyncParticipation::None
    );
    assert!(resolved.object_store.is_none());
}

#[test]
fn sync_participation_wire_names() {
    assert_eq!(SyncParticipation::Full.as_str(), "full");
    assert_eq!(SyncParticipation::None.as_str(), "none");
}

#[test]
fn storage_resolved_applies_custom_bindings() {
    let storage = Storage {
        local_store: Some(StoreBinding {
            adapter: Some("redb".to_owned()),
            durability: Some("fsync".to_owned()),
            sync_participation: Some(SyncParticipation::None),
        }),
        event_log: None,
        object_store: Some(ObjectStoreBinding {
            adapter: "fs".to_owned(),
            retention_class: Some("cold".to_owned()),
        }),
    };
    let resolved = storage.resolved();
    assert!(!resolved.is_default());
    assert_eq!(
        resolved.local_store.sync_participation,
        SyncParticipation::None
    );
    let obj = resolved.object_store.unwrap();
    assert_eq!(obj.adapter, "fs");
    assert_eq!(obj.retention_class, "cold");
}
