#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_config` root `ConfigDocument` invariants (Refs #10192).

use id_config::{
    CONFIG_SCHEMA_VERSION, ConfigDocument, ConfigError, FIXED_GATE_IDS, FieldClass, MAX_HOPS_LIMIT,
    Mode, SyncScope, Tier, field_class,
};

fn minimal_valid_json() -> &'static str {
    r#"{
        "schema_version": 1,
        "config_id": "prod-node-1",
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
fn document_resolve_sorts_protocol_versions_and_tracks_mode_provenance() {
    let doc = ConfigDocument::parse(minimal_valid_json()).expect("valid document parses");
    assert_eq!(doc.schema_version, CONFIG_SCHEMA_VERSION);
    let resolved = doc.resolve().expect("valid document resolves");
    assert_eq!(resolved.protocol_versions, vec!["id/1", "id/2"]);
    assert_eq!(resolved.mode, Mode::HostedTenant);
    assert_eq!(resolved.behavior.max_hops, 3);
    assert_eq!(resolved.behavior.sync_scope, SyncScope::Full);
    assert_eq!(resolved.behavior.tier, Tier::Warm);
    assert_eq!(
        resolved.provenance.get("max_hops").map(String::as_str),
        Some("mode:hosted-tenant")
    );
    assert_eq!(FIXED_GATE_IDS.len(), 5);
}

#[test]
fn document_rejects_disabled_fixed_gate_and_excessive_max_hops() {
    let disabled_gate = r#"{
        "schema_version": 1,
        "config_id": "bad-gate",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/1"],
        "ceilings": {"max_hops": 2, "max_bytes": 1024, "max_time_ms": 1000, "max_fan_out": 2},
        "gates": {"replay_protection": false}
    }"#;
    let err = ConfigDocument::parse(disabled_gate)
        .expect("json parses")
        .validate()
        .unwrap_err();
    assert!(matches!(
        err,
        ConfigError::FixedGateDisabled("replay-protection")
    ));

    let mut over_hops = ConfigDocument::parse(minimal_valid_json()).expect("parses");
    over_hops.ceilings.max_hops = MAX_HOPS_LIMIT + 1;
    let hop_err = over_hops.validate().unwrap_err();
    assert!(matches!(
        hop_err,
        ConfigError::OutOfRange {
            field: "ceilings.max_hops",
            ..
        }
    ));
}

#[test]
fn field_class_distinguishes_mechanism_behavior_and_unknown() {
    assert_eq!(
        field_class("ceilings.max_hops"),
        Some(FieldClass::Mechanism)
    );
    assert_eq!(
        field_class("gates.authorization"),
        Some(FieldClass::Mechanism)
    );
    assert_eq!(field_class("mode"), Some(FieldClass::Behavior));
    assert_eq!(field_class("tiers.hot"), Some(FieldClass::Behavior));
    assert_eq!(field_class("nonexistent.path"), None);
}
