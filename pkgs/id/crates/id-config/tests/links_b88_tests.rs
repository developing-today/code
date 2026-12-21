#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::SyncScope;
use id_config::links::{
    ADVERTISED_LINK_ADAPTERS, ControlLink, DEFAULT_LINK_ADAPTER, DEFAULT_LINK_RETENTION_CLASS,
    Links, QueryLink, ResolvedLinks, SendOnlyLink, SyncLink,
};

#[test]
fn default_links_resolve_to_disabled_with_advertised_defaults() {
    let links = Links::default();
    let resolved = links.resolved();

    assert!(resolved.is_default());
    assert_eq!(resolved, ResolvedLinks::default());
    assert!(!resolved.sync.enabled);
    assert_eq!(resolved.sync.adapter, DEFAULT_LINK_ADAPTER);
    assert_eq!(resolved.sync.retention_class, DEFAULT_LINK_RETENTION_CLASS);
    assert_eq!(resolved.sync.sync_scope, None);
    assert!(!resolved.query.enabled);
    assert_eq!(resolved.query.timeout_ms, None);
    assert!(!resolved.send_only.enabled);
    assert_eq!(resolved.send_only.adapter, DEFAULT_LINK_ADAPTER);
    assert!(ADVERTISED_LINK_ADAPTERS.contains(&DEFAULT_LINK_ADAPTER));
}

#[test]
fn links_overrides_propagate_into_resolved_form() {
    let links = Links {
        sync: Some(SyncLink {
            enabled: Some(true),
            adapter: Some("iroh".to_owned()),
            sync_scope: Some(SyncScope::Full),
            retention_class: Some("archive".to_owned()),
        }),
        query: Some(QueryLink {
            enabled: Some(true),
            timeout_ms: Some(1500),
        }),
        send_only: Some(SendOnlyLink {
            enabled: Some(true),
            adapter: Some("iroh".to_owned()),
            retention_class: Some("ephemeral".to_owned()),
        }),
        control: Some(ControlLink {}),
    };

    let resolved = links.resolved();
    assert!(!resolved.is_default());
    assert!(resolved.sync.enabled);
    assert_eq!(resolved.sync.sync_scope, Some(SyncScope::Full));
    assert_eq!(resolved.sync.retention_class, "archive");
    assert!(resolved.query.enabled);
    assert_eq!(resolved.query.timeout_ms, Some(1500));
    assert!(resolved.send_only.enabled);
    assert_eq!(resolved.send_only.retention_class, "ephemeral");
}

#[test]
fn control_link_rejects_unknown_fields_on_deserialize() {
    let ok: Result<ControlLink, _> = serde_json::from_str("{}");
    assert!(ok.is_ok());

    let bad: Result<ControlLink, _> = serde_json::from_str(r#"{"enabled": false}"#);
    assert!(bad.is_err());
}

#[test]
fn resolved_links_json_round_trip_preserves_values() {
    let links = Links {
        query: Some(QueryLink {
            enabled: Some(true),
            timeout_ms: Some(500),
        }),
        ..Links::default()
    };
    let resolved = links.resolved();
    let encoded = serde_json::to_string(&resolved).unwrap();
    let decoded: ResolvedLinks = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, resolved);
}
