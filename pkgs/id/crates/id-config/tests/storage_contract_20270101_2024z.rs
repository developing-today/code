//! Contract tests for `id_config::storage` public types, defaults, and serde rules.
//!
//! Refs #9111.

use id_config::{
    ADVERTISED_OBJECT_STORE_ADAPTERS, ADVERTISED_STORE_ADAPTERS, ObjectStoreBinding,
    ResolvedStorage, Storage, StoreBinding, SyncParticipation,
};

#[test]
fn advertised_adapters_and_defaults_are_stable() {
    assert_eq!(ADVERTISED_STORE_ADAPTERS.len(), 1);
    assert_eq!(ADVERTISED_STORE_ADAPTERS[0].name, "redb");
    assert!(ADVERTISED_STORE_ADAPTERS[0].supports_durability("fsync"));
    assert!(!ADVERTISED_STORE_ADAPTERS[0].supports_durability("none"));
    assert!(ADVERTISED_OBJECT_STORE_ADAPTERS.is_empty());

    let storage = Storage::default();
    assert!(!storage.has_overrides());

    let resolved = storage.resolved();
    assert!(resolved.is_default());
    assert!(!resolved.has_object_store());
    assert_eq!(resolved, ResolvedStorage::default());
    assert_eq!(resolved.local_store.adapter, "redb");
    assert_eq!(resolved.local_store.durability, "fsync");
    assert_eq!(
        resolved.local_store.sync_participation,
        SyncParticipation::Full
    );
    assert_eq!(resolved.event_log.adapter, "redb");
    assert_eq!(resolved.event_log.durability, "fsync");
    assert_eq!(
        resolved.event_log.sync_participation,
        SyncParticipation::None
    );
}

#[test]
fn sync_participation_wire_names_and_predicates() {
    assert_eq!(SyncParticipation::Full.as_str(), "full");
    assert!(SyncParticipation::Full.is_synced());
    assert_eq!(SyncParticipation::None.as_str(), "none");
    assert!(!SyncParticipation::None.is_synced());
}

#[test]
fn storage_overrides_and_deny_unknown_fields() {
    let storage = Storage {
        local_store: Some(StoreBinding {
            adapter: Some("redb".to_owned()),
            durability: None,
            sync_participation: Some(SyncParticipation::None),
        }),
        event_log: None,
        object_store: Some(ObjectStoreBinding {
            adapter: "r2".to_owned(),
            retention_class: None,
        }),
    };
    assert!(storage.has_overrides());
    let resolved = storage.resolved();
    assert!(!resolved.is_default());
    assert!(resolved.has_object_store());
    assert_eq!(
        resolved.local_store.sync_participation,
        SyncParticipation::None
    );
    assert_eq!(
        resolved
            .object_store
            .as_ref()
            .map(|b| b.retention_class.as_str()),
        Some("default")
    );

    let bad_storage: Result<Storage, _> = serde_json::from_str("{\"cache\": {}}");
    assert!(bad_storage.is_err());
    let bad_binding: Result<StoreBinding, _> = serde_json::from_str("{\"extra\": true}");
    assert!(bad_binding.is_err());
}
