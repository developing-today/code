#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::SyncScope;
use id_config::links::{
    ADVERTISED_LINK_ADAPTERS, ControlLink, DEFAULT_LINK_ADAPTER, DEFAULT_LINK_RETENTION_CLASS,
    Links, QueryLink, SendOnlyLink, SyncLink,
};

#[test]
fn link_defaults_and_advertised_adapters() {
    assert_eq!(ADVERTISED_LINK_ADAPTERS, &["iroh"]);
    assert_eq!(DEFAULT_LINK_ADAPTER, "iroh");
    assert_eq!(DEFAULT_LINK_RETENTION_CLASS, "default");

    let resolved = Links::default().resolved();
    assert!(resolved.is_default());
    assert!(!resolved.sync.enabled);
    assert!(!resolved.query.enabled);
    assert!(!resolved.send_only.enabled);
    assert_eq!(resolved.sync.adapter, DEFAULT_LINK_ADAPTER);
    assert_eq!(resolved.sync.retention_class, DEFAULT_LINK_RETENTION_CLASS);
}

#[test]
fn links_resolved_preserves_explicit_overrides() {
    let links = Links {
        sync: Some(SyncLink {
            enabled: Some(true),
            adapter: Some("iroh".to_owned()),
            sync_scope: Some(SyncScope::Metadata),
            retention_class: Some("archive".to_owned()),
        }),
        query: Some(QueryLink {
            enabled: Some(true),
            timeout_ms: Some(1_500),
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
    assert_eq!(resolved.sync.sync_scope, Some(SyncScope::Metadata));
    assert_eq!(resolved.sync.retention_class, "archive");
    assert!(resolved.query.enabled);
    assert_eq!(resolved.query.timeout_ms, Some(1_500));
    assert!(resolved.send_only.enabled);
    assert_eq!(resolved.send_only.retention_class, "ephemeral");
}

#[test]
fn control_link_rejects_unknown_fields_in_json() {
    let ok: ControlLink = serde_json::from_str("{}").unwrap();
    assert_eq!(ok, ControlLink {});
    let bad: Result<ControlLink, _> = serde_json::from_str(r#"{"enabled":false}"#);
    assert!(bad.is_err());
}
