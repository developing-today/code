#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_config::storage` (Refs #10192).

use id_config::storage::{
    ADVERTISED_STORE_ADAPTERS, DEFAULT_DURABILITY, DEFAULT_STORE_ADAPTER, ResolvedStorage, Storage,
    SyncParticipation,
};
use id_config::{ConfigDocument, ConfigError};

#[test]
fn default_storage_binds_redb_fsync_with_expected_sync_participation() {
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
    assert_eq!(SyncParticipation::Full.as_str(), "full");
    assert_eq!(SyncParticipation::None.as_str(), "none");
}

#[test]
fn document_rejects_unadvertised_storage_adapter() {
    let raw = r#"{
        "schema_version": 1,
        "config_id": "bad-store",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/1"],
        "ceilings": {"max_hops": 2, "max_bytes": 1024, "max_time_ms": 1000, "max_fan_out": 2},
        "storage": {"local_store": {"adapter": "sqlite-unlisted"}}
    }"#;
    let err = ConfigDocument::parse(raw)
        .expect("parses")
        .validate()
        .unwrap_err();
    assert!(matches!(
        err,
        ConfigError::UnadvertisedStorageAdapter {
            store: "local_store",
            ..
        }
    ));
}

#[test]
fn document_rejects_unadvertised_durability() {
    let raw = r#"{
        "schema_version": 1,
        "config_id": "bad-durability",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/1"],
        "ceilings": {"max_hops": 2, "max_bytes": 1024, "max_time_ms": 1000, "max_fan_out": 2},
        "storage": {"event_log": {"adapter": "redb", "durability": "none"}}
    }"#;
    let err = ConfigDocument::parse(raw)
        .expect("parses")
        .validate()
        .unwrap_err();
    assert!(matches!(
        err,
        ConfigError::UnadvertisedDurability {
            store: "event_log",
            ..
        }
    ));
}
