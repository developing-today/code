#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::storage::{
    ADVERTISED_STORE_ADAPTERS, DEFAULT_DURABILITY, DEFAULT_RETENTION_CLASS, DEFAULT_STORE_ADAPTER,
    ObjectStoreBinding, ResolvedStorage, Storage, StoreBinding, SyncParticipation,
};
use id_config::{CONFIG_SCHEMA_VERSION, ConfigDocument};

#[test]
fn default_storage_resolves_redb_fsync_with_distinct_sync_participation() {
    assert!(!ADVERTISED_STORE_ADAPTERS.is_empty());
    let resolved = Storage::default().resolved();
    assert!(resolved.is_default());
    assert_eq!(resolved, ResolvedStorage::default());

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
fn object_store_binding_fills_default_retention_class() {
    let storage = Storage {
        local_store: Some(StoreBinding {
            adapter: Some("redb".to_owned()),
            durability: Some("fsync".to_owned()),
            sync_participation: Some(SyncParticipation::Full),
        }),
        event_log: None,
        object_store: Some(ObjectStoreBinding {
            adapter: "s3".to_owned(),
            retention_class: None,
        }),
    };
    let resolved = storage.resolved();
    assert!(!resolved.is_default());
    let obj = resolved.object_store.unwrap();
    assert_eq!(obj.adapter, "s3");
    assert_eq!(obj.retention_class, DEFAULT_RETENTION_CLASS);
}

#[test]
fn unadvertised_store_adapter_or_durability_rejects_config_document() {
    let raw = format!(
        r#"{{
  "schema_version": {CONFIG_SCHEMA_VERSION},
  "config_id": "cfg-bad-store",
  "revision": 1,
  "mode": "single-node",
  "protocol_versions": ["id/1.0"],
  "ceilings": {{ "max_hops": 4, "max_bytes": 1024, "max_time_ms": 1000, "max_fan_out": 2 }},
  "storage": {{ "local_store": {{ "adapter": "unadvertised-db" }} }}
}}"#
    );
    let doc = ConfigDocument::parse(&raw).unwrap();
    assert!(doc.resolve().is_err());
}
