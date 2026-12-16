#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::links::{
    ADVERTISED_LINK_ADAPTERS, DEFAULT_LINK_ADAPTER, DEFAULT_LINK_RETENTION_CLASS, Links, QueryLink,
    ResolvedLinks, SendOnlyLink, SyncLink,
};
use id_config::{ConfigDocument, SyncScope};

#[test]
fn default_links_resolve_disabled_with_builtin_defaults() {
    let resolved = Links::default().resolved();
    assert!(resolved.is_default());
    assert_eq!(resolved, ResolvedLinks::default());
    assert!(!resolved.sync.enabled);
    assert_eq!(resolved.sync.adapter, DEFAULT_LINK_ADAPTER);
    assert_eq!(resolved.sync.retention_class, DEFAULT_LINK_RETENTION_CLASS);
    assert!(!resolved.query.enabled);
    assert!(!resolved.send_only.enabled);
    assert!(ADVERTISED_LINK_ADAPTERS.contains(&DEFAULT_LINK_ADAPTER));
}

#[test]
fn explicit_links_override_defaults_and_clear_is_default() {
    let links = Links {
        sync: Some(SyncLink {
            enabled: Some(true),
            adapter: Some("iroh".to_owned()),
            sync_scope: Some(SyncScope::Full),
            retention_class: Some("warm".to_owned()),
        }),
        query: Some(QueryLink {
            enabled: Some(true),
            timeout_ms: Some(1_500),
        }),
        send_only: Some(SendOnlyLink {
            enabled: Some(true),
            adapter: Some("iroh".to_owned()),
            retention_class: Some("short".to_owned()),
        }),
        control: None,
    };
    let resolved = links.resolved();
    assert!(!resolved.is_default());
    assert!(resolved.sync.enabled);
    assert_eq!(resolved.sync.sync_scope, Some(SyncScope::Full));
    assert_eq!(resolved.sync.retention_class, "warm");
    assert_eq!(resolved.query.timeout_ms, Some(1_500));
    assert!(resolved.send_only.enabled);
}

#[test]
fn unadvertised_link_adapter_rejects_document_resolution() {
    let raw = r#"{
        "schema_version": 1,
        "config_id": "cfg-links-b91",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 2, "max_bytes": 4096, "max_time_ms": 2000, "max_fan_out": 4},
        "links": {
            "sync": {"enabled": true, "adapter": "carrier-pigeon"}
        }
    }"#;
    let doc: ConfigDocument = serde_json::from_str(raw).expect("valid JSON");
    assert!(doc.resolve().is_err());
}
