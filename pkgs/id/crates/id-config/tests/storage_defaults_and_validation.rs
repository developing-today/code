#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_config::{
    ADVERTISED_OBJECT_STORE_ADAPTERS, ADVERTISED_STORE_ADAPTERS, ConfigDocument, ResolvedStorage,
    Storage, SyncParticipation, resolved_digest,
};

#[test]
fn storage_constants_and_defaults_match_contract() {
    assert_eq!(ADVERTISED_STORE_ADAPTERS.len(), 1);
    assert_eq!(ADVERTISED_STORE_ADAPTERS[0].name, "redb");
    assert_eq!(ADVERTISED_STORE_ADAPTERS[0].durabilities, &["fsync"]);
    assert!(ADVERTISED_OBJECT_STORE_ADAPTERS.is_empty());

    assert_eq!(SyncParticipation::Full.as_str(), "full");
    assert_eq!(SyncParticipation::None.as_str(), "none");

    let resolved = Storage::default().resolved();
    assert!(resolved.is_default());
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
    assert!(resolved.object_store.is_none());
}

#[test]
fn explicit_nulls_and_default_storage_preserve_resolved_digest() {
    let absent = r#"{
        "schema_version": 1,
        "config_id": "cfg-storage-def",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 2, "max_bytes": 512, "max_time_ms": 1000, "max_fan_out": 2}
    }"#;
    let with_nulls = absent.replace(
        "\"revision\": 1,",
        r#""revision": 1, "storage": {"local_store": {"adapter": null, "durability": null, "sync_participation": null}, "event_log": null, "object_store": null},"#,
    );

    let res_a = ConfigDocument::parse(absent).unwrap().resolve().unwrap();
    let res_b = ConfigDocument::parse(&with_nulls)
        .unwrap()
        .resolve()
        .unwrap();
    assert_eq!(res_a, res_b);
    assert_eq!(
        resolved_digest(&res_a).unwrap(),
        resolved_digest(&res_b).unwrap()
    );
    assert!(!res_a.canonical_json().unwrap().contains("\"storage\""));
}
