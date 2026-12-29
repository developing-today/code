//! Versioned configuration schema invariants, mechanism vs behavior field
//! classification, and non-overridable fixed-gate validation tests for
//! `id-config` (Refs #9111, Refs #10178).

use std::error::Error;

use id_config::{
    CONFIG_SCHEMA_VERSION, ConfigDocument, ConfigError, DEADLINE_MS_LIMIT, FIXED_GATE_IDS,
    FieldClass, FixedGates, MAX_HOPS_LIMIT, PEER_BREADTH_LIMIT, PER_PEER_TIMEOUT_MS_LIMIT,
    field_class,
};

fn valid_client_config() -> Result<ConfigDocument, Box<dyn Error>> {
    let doc = ConfigDocument::parse(
        r#"{
            "schema_version": 1,
            "config_id": "android-client-cfg-1324z",
            "revision": 1,
            "mode": "single-node",
            "protocol_versions": ["id/2"],
            "ceilings": {
                "max_hops": 4,
                "max_bytes": 4096,
                "max_time_ms": 5000,
                "max_fan_out": 4
            }
        }"#,
    )?;
    Ok(doc)
}

#[test]
fn config_constants_and_field_class_boundaries_remain_stable() {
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
    assert_eq!(
        field_class("gates.authorization"),
        Some(FieldClass::Mechanism)
    );
    assert_eq!(field_class("mode"), Some(FieldClass::Behavior));
    assert_eq!(field_class("storage"), Some(FieldClass::Behavior));
    assert_eq!(field_class("nonexistent.field"), None);
}

#[test]
fn config_document_rejects_unsupported_version_empty_id_and_disabled_gates()
-> Result<(), Box<dyn Error>> {
    let base = valid_client_config()?;
    assert!(base.validate().is_ok());

    let mut bad_ver = base.clone();
    bad_ver.schema_version = 99;
    assert!(matches!(
        bad_ver.validate(),
        Err(ConfigError::UnsupportedSchemaVersion {
            found: 99,
            supported: CONFIG_SCHEMA_VERSION,
        })
    ));

    let mut empty_id = base.clone();
    empty_id.config_id = "  ".to_owned();
    assert!(matches!(
        empty_id.validate(),
        Err(ConfigError::EmptyConfigId)
    ));

    let mut empty_proto = base.clone();
    empty_proto.protocol_versions.clear();
    assert!(matches!(
        empty_proto.validate(),
        Err(ConfigError::EmptyProtocolAllowlist)
    ));

    let mut disabled_sig = base;
    disabled_sig.gates = FixedGates {
        signature_verification: false,
        ..FixedGates::default()
    };
    assert!(disabled_sig.validate().is_err());
    Ok(())
}
