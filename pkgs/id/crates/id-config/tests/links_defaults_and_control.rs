#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_config::{
    ADVERTISED_LINK_ADAPTERS, ConfigDocument, ConfigError, Links, ResolvedLinks, resolved_digest,
};

#[test]
fn links_defaults_and_control_empty_object_match_absent_digest() {
    assert_eq!(ADVERTISED_LINK_ADAPTERS, &["iroh"]);
    let resolved_links = Links::default().resolved();
    assert!(resolved_links.is_default());
    assert_eq!(resolved_links, ResolvedLinks::default());
    assert!(!resolved_links.sync.enabled);
    assert_eq!(resolved_links.sync.adapter, "iroh");
    assert_eq!(resolved_links.sync.sync_scope, None);
    assert_eq!(resolved_links.sync.retention_class, "default");
    assert!(!resolved_links.query.enabled);
    assert_eq!(resolved_links.query.timeout_ms, None);
    assert!(!resolved_links.send_only.enabled);
    assert_eq!(resolved_links.send_only.adapter, "iroh");
    assert_eq!(resolved_links.send_only.retention_class, "default");

    let absent = r#"{
        "schema_version": 1,
        "config_id": "cfg-links",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 2, "max_bytes": 512, "max_time_ms": 1000, "max_fan_out": 2}
    }"#;
    let with_control_empty = absent.replace(
        "\"revision\": 1,",
        r#""revision": 1, "links": {"control": {}, "sync": {"enabled": null, "adapter": null}, "query": null, "send_only": null},"#,
    );
    let res_a = ConfigDocument::parse(absent).unwrap().resolve().unwrap();
    let res_b = ConfigDocument::parse(&with_control_empty)
        .unwrap()
        .resolve()
        .unwrap();
    assert_eq!(res_a, res_b);
    assert_eq!(
        resolved_digest(&res_a).unwrap(),
        resolved_digest(&res_b).unwrap()
    );
}

#[test]
fn links_control_rejects_any_key_fail_closed() {
    let bad = r#"{
        "schema_version": 1,
        "config_id": "cfg-links-ctl",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 2, "max_bytes": 512, "max_time_ms": 1000, "max_fan_out": 2},
        "links": {"control": {"enabled": false}}
    }"#;
    let err = ConfigDocument::parse(bad).unwrap_err();
    assert!(matches!(err, ConfigError::Parse(_)));
    assert!(err.to_string().contains("unknown field"));
}
