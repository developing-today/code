#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::storage::{
    ADVERTISED_STORE_ADAPTERS, DEFAULT_DURABILITY, DEFAULT_RETENTION_CLASS, DEFAULT_STORE_ADAPTER,
    ObjectStoreBinding, ResolvedStorage, Storage, StoreBinding, SyncParticipation,
};

#[test]
fn default_storage_resolves_local_full_and_event_log_none() {
    let storage = Storage::default();
    let resolved = storage.resolved();

    assert!(resolved.is_default());
    assert_eq!(resolved, ResolvedStorage::default());
    assert_eq!(resolved.local_store.adapter, DEFAULT_STORE_ADAPTER);
    assert_eq!(resolved.local_store.durability, DEFAULT_DURABILITY);
    assert_eq!(
        resolved.local_store.sync_participation,
        SyncParticipation::Full
    );
    assert_eq!(resolved.event_log.adapter, DEFAULT_STORE_ADAPTER);
    assert_eq!(
        resolved.event_log.sync_participation,
        SyncParticipation::None
    );
    assert_eq!(resolved.object_store, None);
    assert!(!ADVERTISED_STORE_ADAPTERS.is_empty());
}

#[test]
fn sync_participation_as_str_and_serde_round_trip() {
    assert_eq!(SyncParticipation::Full.as_str(), "full");
    assert_eq!(SyncParticipation::None.as_str(), "none");
    let encoded = serde_json::to_string(&SyncParticipation::Full).unwrap();
    assert_eq!(encoded, "\"full\"");
    let decoded: SyncParticipation = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, SyncParticipation::Full);
}

#[test]
fn storage_overrides_propagate_including_object_store_default_retention() {
    let storage = Storage {
        local_store: Some(StoreBinding {
            adapter: Some("redb".to_owned()),
            durability: Some("fsync".to_owned()),
            sync_participation: Some(SyncParticipation::None),
        }),
        event_log: None,
        object_store: Some(ObjectStoreBinding {
            adapter: "s3".to_owned(),
            retention_class: None,
        }),
    };
    let resolved = storage.resolved();
    assert!(!resolved.is_default());
    assert_eq!(
        resolved.local_store.sync_participation,
        SyncParticipation::None
    );
    let obj = resolved.object_store.unwrap();
    assert_eq!(obj.adapter, "s3");
    assert_eq!(obj.retention_class, DEFAULT_RETENTION_CLASS);
}

#[test]
fn storage_rejects_unknown_fields() {
    let raw = r#"{"local_store":{"adapter":"redb","extra":1}}"#;
    let parsed: Result<Storage, _> = serde_json::from_str(raw);
    assert!(parsed.is_err());
}
