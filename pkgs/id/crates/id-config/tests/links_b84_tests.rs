#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_config::links` (Refs #10192).

use id_config::links::{
    ADVERTISED_LINK_ADAPTERS, DEFAULT_LINK_ADAPTER, DEFAULT_LINK_RETENTION_CLASS, Links, QueryLink,
    ResolvedLinks, SendOnlyLink, SyncLink,
};
use id_config::{ConfigDocument, ConfigError, SyncScope};

#[test]
fn default_links_resolve_to_disabled_with_iroh_adapter() {
    assert!(ADVERTISED_LINK_ADAPTERS.contains(&DEFAULT_LINK_ADAPTER));
    let resolved = Links::default().resolved();
    assert!(resolved.is_default());
    assert_eq!(resolved, ResolvedLinks::default());
    assert!(!resolved.sync.enabled);
    assert_eq!(resolved.sync.adapter, DEFAULT_LINK_ADAPTER);
    assert_eq!(resolved.sync.retention_class, DEFAULT_LINK_RETENTION_CLASS);
    assert!(!resolved.query.enabled);
    assert!(!resolved.send_only.enabled);
}

#[test]
fn custom_links_preserve_enabled_flags_and_explicit_fields() {
    let links = Links {
        sync: Some(SyncLink {
            enabled: Some(true),
            adapter: Some("iroh".to_owned()),
            sync_scope: Some(SyncScope::Metadata),
            retention_class: Some("ephemeral".to_owned()),
        }),
        query: Some(QueryLink {
            enabled: Some(true),
            timeout_ms: Some(1500),
        }),
        send_only: Some(SendOnlyLink {
            enabled: Some(true),
            adapter: Some("iroh".to_owned()),
            retention_class: Some("archive".to_owned()),
        }),
        control: None,
    };
    let resolved = links.resolved();
    assert!(!resolved.is_default());
    assert!(resolved.sync.enabled);
    assert_eq!(resolved.sync.sync_scope, Some(SyncScope::Metadata));
    assert_eq!(resolved.query.timeout_ms, Some(1500));
    assert_eq!(resolved.send_only.retention_class, "archive");
}

#[test]
fn document_rejects_unadvertised_link_adapter_and_empty_retention_class() {
    let bad_adapter = r#"{
        "schema_version": 1,
        "config_id": "bad-link",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/1"],
        "ceilings": {"max_hops": 2, "max_bytes": 1024, "max_time_ms": 1000, "max_fan_out": 2},
        "links": {"sync": {"enabled": true, "adapter": "carrier-pigeon"}}
    }"#;
    let err = ConfigDocument::parse(bad_adapter)
        .expect("parses")
        .validate()
        .unwrap_err();
    assert!(matches!(
        err,
        ConfigError::UnadvertisedLinkAdapter { link: "sync", .. }
    ));

    let empty_ret = r#"{
        "schema_version": 1,
        "config_id": "empty-ret",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/1"],
        "ceilings": {"max_hops": 2, "max_bytes": 1024, "max_time_ms": 1000, "max_fan_out": 2},
        "links": {"send_only": {"enabled": true, "retention_class": ""}}
    }"#;
    let err2 = ConfigDocument::parse(empty_ret)
        .expect("parses")
        .validate()
        .unwrap_err();
    assert!(matches!(
        err2,
        ConfigError::EmptyLinkRetentionClass("send_only")
    ));
}
