//! Unified cross-platform configuration schema validation, field-class taxonomy,
//! and fixed-gate enforcement tests for `id-config` (Refs #4403, #3447).

use std::error::Error;

use id_config::{
    CONFIG_SCHEMA_VERSION, ConfigDocument, ConfigError, DEADLINE_MS_LIMIT, FIXED_GATE_IDS,
    FieldClass, FixedGates, MAX_HOPS_LIMIT, PEER_BREADTH_LIMIT, PER_PEER_TIMEOUT_MS_LIMIT,
    field_class,
};

fn base_framework_config() -> Result<ConfigDocument, Box<dyn Error>> {
    let doc = ConfigDocument::parse(
        r#"{
            "schema_version": 1,
            "config_id": "roc-framework-cfg-0205z",
            "revision": 2,
            "mode": "single-node",
            "protocol_versions": ["id/2"],
            "ceilings": {
                "max_hops": 8,
                "max_bytes": 8192,
                "max_time_ms": 10000,
                "max_fan_out": 8
            }
        }"#,
    )?;
    Ok(doc)
}

#[test]
fn mechanism_and_behavior_field_classification_and_ceiling_constants_stay_aligned() {
    assert_eq!(CONFIG_SCHEMA_VERSION, 1);
    assert_eq!(MAX_HOPS_LIMIT, 8);
    assert_eq!(DEADLINE_MS_LIMIT, 60_000);
    assert_eq!(PER_PEER_TIMEOUT_MS_LIMIT, 30_000);
    assert_eq!(PEER_BREADTH_LIMIT, 16);
    assert_eq!(FIXED_GATE_IDS.len(), 5);

    // field_class classifies by head segment on main: any ceilings.*
    // path is Mechanism, including an otherwise unknown leaf.
    for mech_field in [
        "schema_version",
        "ceilings.max_hops",
        "ceilings.nonexistent",
        "gates.authorization",
    ] {
        assert_eq!(field_class(mech_field), Some(FieldClass::Mechanism));
    }
    for behavior_field in ["mode", "storage"] {
        assert_eq!(field_class(behavior_field), Some(FieldClass::Behavior));
    }
    for unknown in ["", "unknown.key", "nonexistent.key"] {
        assert_eq!(field_class(unknown), None);
    }
}

#[test]
fn config_validation_rejects_version_zero_blank_id_empty_protocols_and_disabled_gate()
-> Result<(), Box<dyn Error>> {
    let valid = base_framework_config()?;
    assert!(valid.validate().is_ok());

    let mut ver_zero = valid.clone();
    ver_zero.schema_version = 0;
    assert!(matches!(
        ver_zero.validate(),
        Err(ConfigError::UnsupportedSchemaVersion {
            found: 0,
            supported: CONFIG_SCHEMA_VERSION,
        })
    ));

    let mut tab_id = valid.clone();
    tab_id.config_id = "\t \n".to_owned();
    assert!(matches!(tab_id.validate(), Err(ConfigError::EmptyConfigId)));

    let mut no_protos = valid.clone();
    no_protos.protocol_versions.clear();
    assert!(matches!(
        no_protos.validate(),
        Err(ConfigError::EmptyProtocolAllowlist)
    ));

    let mut disabled_sig = valid;
    disabled_sig.gates = FixedGates {
        signature_verification: false,
        ..FixedGates::default()
    };
    assert!(disabled_sig.validate().is_err());
    Ok(())
}
