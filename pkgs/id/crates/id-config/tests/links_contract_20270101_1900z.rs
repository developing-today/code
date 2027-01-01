//! Contract tests for `id_config::links` public types, defaults, and serde rules.
//!
//! Refs #9111.

use id_config::{
    ADVERTISED_LINK_ADAPTERS, ControlLink, Links, QueryLink, ResolvedLinks, ResolvedQueryLink,
    ResolvedSendOnlyLink, ResolvedSyncLink, SendOnlyLink, SyncLink,
};

#[test]
fn advertised_adapters_and_defaults_are_stable() {
    assert_eq!(ADVERTISED_LINK_ADAPTERS, &["iroh"]);

    let defaults = Links::default().resolved();
    assert!(defaults.is_default());
    assert!(!defaults.any_enabled());
    assert_eq!(defaults.enabled_count(), 0);
    assert!(defaults.enabled_kinds().is_empty());

    assert_eq!(
        defaults.sync,
        ResolvedSyncLink {
            enabled: false,
            adapter: "iroh".to_owned(),
            sync_scope: None,
            retention_class: "default".to_owned(),
        }
    );
    assert_eq!(
        defaults.query,
        ResolvedQueryLink {
            enabled: false,
            timeout_ms: None,
        }
    );
    assert_eq!(
        defaults.send_only,
        ResolvedSendOnlyLink {
            enabled: false,
            adapter: "iroh".to_owned(),
            retention_class: "default".to_owned(),
        }
    );
    assert_eq!(defaults.query.effective_timeout_ms(3_000), 3_000);
    assert_eq!(ResolvedLinks::default(), defaults);
}

#[test]
fn enabled_links_and_canonical_order() {
    let links = Links {
        sync: Some(SyncLink {
            enabled: Some(true),
            adapter: None,
            sync_scope: None,
            retention_class: Some("audit".to_owned()),
        }),
        query: Some(QueryLink {
            enabled: Some(true),
            timeout_ms: Some(900),
        }),
        send_only: Some(SendOnlyLink {
            enabled: Some(true),
            adapter: Some("iroh".to_owned()),
            retention_class: None,
        }),
        control: Some(ControlLink {}),
    };

    let resolved = links.resolved();
    assert!(!resolved.is_default());
    assert!(resolved.any_enabled());
    assert_eq!(resolved.enabled_count(), 3);
    assert_eq!(resolved.enabled_kinds(), vec!["sync", "query", "send_only"]);
    assert_eq!(resolved.sync.adapter, "iroh");
    assert_eq!(resolved.sync.retention_class, "audit");
    assert_eq!(resolved.send_only.retention_class, "default");
    assert_eq!(resolved.query.effective_timeout_ms(3_000), 900);
}

#[test]
fn control_link_and_links_deny_unknown_fields() {
    let empty_control: Result<ControlLink, _> = serde_json::from_str("{}");
    assert!(empty_control.is_ok());

    let bad_control: Result<ControlLink, _> = serde_json::from_str("{\"enabled\": false}");
    assert!(bad_control.is_err());

    let bad_links: Result<Links, _> = serde_json::from_str("{\"unknown_kind\": {}}");
    assert!(bad_links.is_err());

    let ok_links: Result<Links, _> = serde_json::from_str("{\"control\": {}}");
    assert!(ok_links.is_ok());
}
