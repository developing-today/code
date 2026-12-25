#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_config::{
    ConfigDocument, ConfigError, PER_PEER_TIMEOUT_MS_LIMIT, QueryLink, SendOnlyLink, SyncLink,
    SyncScope,
};

fn base_doc() -> ConfigDocument {
    ConfigDocument::parse(
        r#"{
            "schema_version": 1,
            "config_id": "cfg-links-val",
            "revision": 1,
            "mode": "single-node",
            "protocol_versions": ["id/2"],
            "ceilings": {"max_hops": 2, "max_bytes": 512, "max_time_ms": 1000, "max_fan_out": 2}
        }"#,
    )
    .unwrap()
}

#[test]
fn unadvertised_adapters_empty_retention_and_bad_query_timeout_reject() {
    let mut doc = base_doc();
    doc.links.sync = Some(SyncLink {
        adapter: Some("quic-raw".to_owned()),
        ..SyncLink::default()
    });
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::UnadvertisedLinkAdapter { link: "sync", .. })
    ));

    let mut doc = base_doc();
    doc.links.send_only = Some(SendOnlyLink {
        adapter: Some("udp".to_owned()),
        ..SendOnlyLink::default()
    });
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::UnadvertisedLinkAdapter {
            link: "send_only",
            ..
        })
    ));

    let mut doc = base_doc();
    doc.links.sync = Some(SyncLink {
        retention_class: Some("  ".to_owned()),
        ..SyncLink::default()
    });
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::EmptyLinkRetentionClass("sync"))
    ));

    let mut doc = base_doc();
    doc.links.send_only = Some(SendOnlyLink {
        retention_class: Some(String::new()),
        ..SendOnlyLink::default()
    });
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::EmptyLinkRetentionClass("send_only"))
    ));

    for bad in [0, PER_PEER_TIMEOUT_MS_LIMIT + 1] {
        let mut doc = base_doc();
        doc.links.query = Some(QueryLink {
            enabled: Some(true),
            timeout_ms: Some(bad),
        });
        assert!(matches!(
            doc.validate(),
            Err(ConfigError::OutOfRange {
                field: "links.query.timeout_ms",
                ..
            })
        ));
    }
}

#[test]
fn valid_non_default_link_overrides_resolve_and_serialize() {
    let mut doc = base_doc();
    doc.links.sync = Some(SyncLink {
        enabled: Some(true),
        adapter: Some("iroh".to_owned()),
        sync_scope: Some(SyncScope::Full),
        retention_class: Some("archive".to_owned()),
    });
    doc.links.query = Some(QueryLink {
        enabled: Some(true),
        timeout_ms: Some(1_250),
    });

    let resolved = doc.resolve().unwrap();
    assert!(!resolved.links.is_default());
    assert!(resolved.links.sync.enabled);
    assert_eq!(resolved.links.sync.sync_scope, Some(SyncScope::Full));
    assert_eq!(resolved.links.sync.retention_class, "archive");
    assert!(resolved.links.query.enabled);
    assert_eq!(resolved.links.query.timeout_ms, Some(1_250));
    assert!(resolved.canonical_json().unwrap().contains("\"links\""));
}
