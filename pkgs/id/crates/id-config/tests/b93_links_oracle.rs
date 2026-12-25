#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::links::{
    ADVERTISED_LINK_ADAPTERS, DEFAULT_LINK_ADAPTER, DEFAULT_LINK_RETENTION_CLASS, Links, QueryLink,
    ResolvedLinks, SyncLink,
};
use id_config::{CONFIG_SCHEMA_VERSION, ConfigDocument, ConfigError, SyncScope};

#[test]
fn default_links_resolve_to_disabled_iroh_defaults() {
    assert!(ADVERTISED_LINK_ADAPTERS.contains(&DEFAULT_LINK_ADAPTER));
    let resolved = Links::default().resolved();
    assert!(resolved.is_default());
    assert_eq!(resolved, ResolvedLinks::default());
    assert!(!resolved.sync.enabled);
    assert!(!resolved.query.enabled);
    assert!(!resolved.send_only.enabled);
    assert_eq!(resolved.sync.adapter, DEFAULT_LINK_ADAPTER);
    assert_eq!(resolved.sync.retention_class, DEFAULT_LINK_RETENTION_CLASS);
}

#[test]
fn explicit_sync_and_query_links_override_defaults() {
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
        send_only: None,
        control: None,
    };
    let resolved = links.resolved();
    assert!(!resolved.is_default());
    assert!(resolved.sync.enabled);
    assert_eq!(resolved.sync.sync_scope, Some(SyncScope::Full));
    assert_eq!(resolved.sync.retention_class, "warm");
    assert!(resolved.query.enabled);
    assert_eq!(resolved.query.timeout_ms, Some(1_500));
}

#[test]
fn unadvertised_link_adapter_is_rejected_on_config_resolve() {
    let raw = format!(
        r#"{{
  "schema_version": {CONFIG_SCHEMA_VERSION},
  "config_id": "cfg-bad-link",
  "revision": 1,
  "mode": "single-node",
  "protocol_versions": ["id/1.0"],
  "ceilings": {{ "max_hops": 4, "max_bytes": 1024, "max_time_ms": 1000, "max_fan_out": 2 }},
  "links": {{ "sync": {{ "enabled": true, "adapter": "carrier-pigeon" }} }}
}}"#
    );
    let doc = ConfigDocument::parse(&raw).unwrap();
    assert!(matches!(
        doc.resolve(),
        Err(ConfigError::UnadvertisedLinkAdapter { .. })
    ));
}
