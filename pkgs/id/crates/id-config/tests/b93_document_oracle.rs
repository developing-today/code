#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::{
    CONFIG_SCHEMA_VERSION, ConfigDocument, ConfigError, FIXED_GATE_IDS, FieldClass, field_class,
};

fn minimal_valid_json() -> String {
    format!(
        r#"{{
  "schema_version": {CONFIG_SCHEMA_VERSION},
  "config_id": "cfg-b93",
  "revision": 1,
  "mode": "single-node",
  "protocol_versions": ["id/1.0"],
  "ceilings": {{
    "max_hops": 4,
    "max_bytes": 1048576,
    "max_time_ms": 5000,
    "max_fan_out": 4
  }}
}}"#
    )
}

#[test]
fn field_class_separates_mechanism_from_behavior_and_rejects_unknown() {
    assert_eq!(FIXED_GATE_IDS.len(), 5);
    assert_eq!(field_class("schema_version"), Some(FieldClass::Mechanism));
    assert_eq!(
        field_class("ceilings.max_hops"),
        Some(FieldClass::Mechanism)
    );
    assert_eq!(
        field_class("gates.authorization"),
        Some(FieldClass::Mechanism)
    );
    assert_eq!(field_class("mode"), Some(FieldClass::Behavior));
    assert_eq!(field_class("peers"), Some(FieldClass::Behavior));
    assert_eq!(field_class("not_a_real_field"), None);
}

#[test]
fn parse_and_resolve_minimal_document_is_deterministic() {
    let doc = ConfigDocument::parse(&minimal_valid_json()).unwrap();
    let resolved = doc.resolve().unwrap();
    assert_eq!(resolved.config_id, "cfg-b93");
    assert_eq!(resolved.revision, 1);
    let json1 = resolved.canonical_json().unwrap();
    let json2 = doc.resolve().unwrap().canonical_json().unwrap();
    assert_eq!(json1, json2);
}

#[test]
fn disabled_fixed_gate_and_unknown_field_are_rejected_fail_closed() {
    let disabled_gate = format!(
        r#"{{
  "schema_version": {CONFIG_SCHEMA_VERSION},
  "config_id": "cfg-bad-gate",
  "revision": 1,
  "mode": "single-node",
  "protocol_versions": ["id/1.0"],
  "ceilings": {{ "max_hops": 4, "max_bytes": 1024, "max_time_ms": 1000, "max_fan_out": 2 }},
  "gates": {{ "signature_verification": false }}
}}"#
    );
    let doc = ConfigDocument::parse(&disabled_gate).unwrap();
    assert!(matches!(
        doc.resolve(),
        Err(ConfigError::FixedGateDisabled(_))
    ));

    let unknown_field = format!(
        r#"{{
  "schema_version": {CONFIG_SCHEMA_VERSION},
  "config_id": "cfg-unknown",
  "revision": 1,
  "mode": "single-node",
  "protocol_versions": ["id/1.0"],
  "ceilings": {{ "max_hops": 4, "max_bytes": 1024, "max_time_ms": 1000, "max_fan_out": 2 }},
  "mystery_key": true
}}"#
    );
    assert!(matches!(
        ConfigDocument::parse(&unknown_field),
        Err(ConfigError::Parse(_))
    ));
}
