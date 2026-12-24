#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_config::{ConfigDocument, ConfigError, ObjectStoreBinding, StoreBinding, SyncParticipation};

fn base_doc() -> ConfigDocument {
    ConfigDocument::parse(
        r#"{
            "schema_version": 1,
            "config_id": "cfg-storage-rej",
            "revision": 1,
            "mode": "single-node",
            "protocol_versions": ["id/2"],
            "ceilings": {"max_hops": 2, "max_bytes": 512, "max_time_ms": 1000, "max_fan_out": 2}
        }"#,
    )
    .unwrap()
}

#[test]
fn unadvertised_adapters_durabilities_and_empty_retention_reject() {
    let mut doc = base_doc();
    doc.storage.local_store = Some(StoreBinding {
        adapter: Some("sqlite".to_owned()),
        ..StoreBinding::default()
    });
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::UnadvertisedStorageAdapter {
            store: "local_store",
            ..
        })
    ));

    let mut doc = base_doc();
    doc.storage.event_log = Some(StoreBinding {
        durability: Some("async".to_owned()),
        ..StoreBinding::default()
    });
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::UnadvertisedDurability {
            store: "event_log",
            ..
        })
    ));

    let mut doc = base_doc();
    doc.storage.object_store = Some(ObjectStoreBinding {
        adapter: "s3".to_owned(),
        retention_class: Some("  ".to_owned()),
    });
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::EmptyRetentionClass)
    ));

    let mut doc = base_doc();
    doc.storage.object_store = Some(ObjectStoreBinding {
        adapter: "s3".to_owned(),
        retention_class: None,
    });
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::UnadvertisedStorageAdapter {
            store: "object_store",
            ..
        })
    ));
}

#[test]
fn non_default_sync_participation_resolves_and_serializes() {
    let mut doc = base_doc();
    doc.storage.local_store = Some(StoreBinding {
        sync_participation: Some(SyncParticipation::None),
        ..StoreBinding::default()
    });
    let resolved = doc.resolve().unwrap();
    assert!(!resolved.storage.is_default());
    assert_eq!(
        resolved.storage.local_store.sync_participation,
        SyncParticipation::None
    );
    assert!(resolved.canonical_json().unwrap().contains("\"storage\""));
}
