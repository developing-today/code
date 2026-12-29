#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::{
    CONFIG_SCHEMA_VERSION, CeilingOverride, Ceilings, ConfigDocument, DEADLINE_MS_LIMIT,
    FIXED_GATE_IDS, FieldClass, MAX_HOPS_LIMIT, Mode, PEER_BREADTH_LIMIT,
    PER_PEER_TIMEOUT_MS_LIMIT, SyncScope, Tier, field_class,
};

fn minimal_doc_json() -> &'static str {
    r#"{
        "schema_version": 1,
        "config_id": "cfg-b82-core",
        "revision": 1,
        "mode": "hosted-tenant",
        "protocol_versions": ["id/2", "id/1"],
        "ceilings": {
            "max_hops": 4,
            "max_bytes": 65536,
            "max_time_ms": 5000,
            "max_fan_out": 8
        }
    }"#
}

#[test]
fn constants_and_field_classes_match_contract() {
    assert_eq!(CONFIG_SCHEMA_VERSION, 1);
    assert_eq!(MAX_HOPS_LIMIT, 8);
    assert_eq!(DEADLINE_MS_LIMIT, 60_000);
    assert_eq!(PER_PEER_TIMEOUT_MS_LIMIT, 30_000);
    assert_eq!(PEER_BREADTH_LIMIT, 16);
    assert_eq!(FIXED_GATE_IDS.len(), 5);

    assert_eq!(field_class("schema_version"), Some(FieldClass::Mechanism));
    assert_eq!(
        field_class("ceilings.max_hops"),
        Some(FieldClass::Mechanism)
    );
    assert_eq!(field_class("gates"), Some(FieldClass::Mechanism));
    assert_eq!(field_class("mode"), Some(FieldClass::Behavior));
    assert_eq!(field_class("peers.0.class"), Some(FieldClass::Behavior));
    assert_eq!(field_class("unknown_section"), None);
}

#[test]
fn mode_defaults_and_strings_are_distinct() {
    let single = Mode::SingleNode.defaults();
    let hosted = Mode::HostedTenant.defaults();
    let relay = Mode::FederatedRelay.defaults();

    assert_eq!(Mode::SingleNode.as_str(), "single-node");
    assert_eq!(Mode::HostedTenant.as_str(), "hosted-tenant");
    assert_eq!(Mode::FederatedRelay.as_str(), "federated-relay");

    assert_eq!(single.max_hops, 1);
    assert_eq!(single.sync_scope, SyncScope::Metadata);
    assert_eq!(single.tier, Tier::Cold);
    assert_eq!(hosted.max_hops, 3);
    assert_eq!(hosted.sync_scope, SyncScope::Full);
    assert_eq!(hosted.tier, Tier::Warm);
    assert_eq!(relay.max_hops, 5);
    assert_eq!(relay.tier, Tier::Hot);
}

#[test]
fn ceilings_narrowing_takes_per_field_minimum() {
    let base = Ceilings {
        max_hops: 6,
        max_bytes: 100_000,
        max_time_ms: 10_000,
        max_fan_out: 12,
    };
    let narrow = CeilingOverride {
        max_hops: Some(2),
        max_bytes: None,
        max_time_ms: Some(4_000),
        max_fan_out: Some(12),
    };
    let effective = base.narrowed_by(&narrow);
    assert_eq!(effective.max_hops, 2);
    assert_eq!(effective.max_bytes, 100_000);
    assert_eq!(effective.max_time_ms, 4_000);
    assert_eq!(effective.max_fan_out, 12);
}

#[test]
fn parse_validate_resolve_and_canonical_json_round_trip() {
    let doc = ConfigDocument::parse(minimal_doc_json()).unwrap();
    doc.validate().unwrap();
    let resolved = doc.resolve().unwrap();
    let json_a = resolved.canonical_json().unwrap();
    let json_b = resolved.canonical_json().unwrap();
    assert_eq!(json_a, json_b);
    assert!(json_a.contains("cfg-b82-core"));
}
