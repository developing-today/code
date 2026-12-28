//! Versioned configuration hard-ceiling narrowing, limit constants, fixed-gate
//! enforcement, and canonical JSON determinism tests for `id-config`
//! (slice 9111-01, Refs #10178, Refs #9111).

use std::error::Error;

use id_config::{
    CONFIG_SCHEMA_VERSION, CeilingOverride, Ceilings, ConfigDocument, ConfigError,
    DEADLINE_MS_LIMIT, FIXED_GATE_IDS, FieldClass, MAX_HOPS_LIMIT, PEER_BREADTH_LIMIT,
    PER_PEER_TIMEOUT_MS_LIMIT, field_class,
};

#[test]
fn hard_ceiling_constants_and_narrowing_never_widen() {
    assert_eq!(CONFIG_SCHEMA_VERSION, 1);
    assert_eq!(MAX_HOPS_LIMIT, 8);
    assert_eq!(DEADLINE_MS_LIMIT, 60_000);
    assert_eq!(PER_PEER_TIMEOUT_MS_LIMIT, 30_000);
    assert_eq!(PEER_BREADTH_LIMIT, 16);

    let base = Ceilings {
        max_hops: 6,
        max_bytes: 2_097_152,
        max_time_ms: 15_000,
        max_fan_out: 8,
    };
    let narrowing = CeilingOverride {
        max_hops: Some(3),
        max_bytes: Some(4_194_304),
        max_time_ms: Some(10_000),
        max_fan_out: None,
    };

    let narrowed = base.narrowed_by(&narrowing);
    assert_eq!(narrowed.max_hops, 3);
    // narrowed_by takes the per-field minimum so a wider override value cannot widen.
    assert_eq!(narrowed.max_bytes, 2_097_152);
    assert_eq!(narrowed.max_time_ms, 10_000);
    assert_eq!(narrowed.max_fan_out, 8);
}

#[test]
fn every_fixed_gate_is_mechanism_classified_and_canonical_json_is_stable()
-> Result<(), Box<dyn Error>> {
    for gate_id in FIXED_GATE_IDS {
        let path = format!("gates.{gate_id}");
        assert_eq!(field_class(&path), Some(FieldClass::Mechanism));
    }

    let doc_a = format!(
        r#"{{
  "schema_version": {CONFIG_SCHEMA_VERSION},
  "config_id": "cfg-core-0928z",
  "revision": 2,
  "mode": "single-node",
  "protocol_versions": ["id/1.0"],
  "ceilings": {{
    "max_hops": 4,
    "max_bytes": 1048576,
    "max_time_ms": 5000,
    "max_fan_out": 4
  }}
}}"#
    );
    let doc_b = format!(
        r#"{{
  "ceilings": {{
    "max_fan_out": 4,
    "max_time_ms": 5000,
    "max_bytes": 1048576,
    "max_hops": 4
  }},
  "protocol_versions": ["id/1.0"],
  "mode": "single-node",
  "revision": 2,
  "config_id": "cfg-core-0928z",
  "schema_version": {CONFIG_SCHEMA_VERSION}
}}"#
    );

    let resolved_a = ConfigDocument::parse(&doc_a)?.resolve()?;
    let resolved_b = ConfigDocument::parse(&doc_b)?.resolve()?;
    assert_eq!(resolved_a.canonical_json()?, resolved_b.canonical_json()?);
    Ok(())
}

#[test]
fn max_hops_above_hard_limit_is_rejected_on_validate() -> Result<(), Box<dyn Error>> {
    let over_limit = format!(
        r#"{{
  "schema_version": {CONFIG_SCHEMA_VERSION},
  "config_id": "cfg-over-hops",
  "revision": 1,
  "mode": "single-node",
  "protocol_versions": ["id/1.0"],
  "ceilings": {{
    "max_hops": {},
    "max_bytes": 1048576,
    "max_time_ms": 5000,
    "max_fan_out": 4
  }}
}}"#,
        MAX_HOPS_LIMIT + 1
    );
    let parsed = ConfigDocument::parse(&over_limit)?;
    let err = parsed.validate();
    assert!(matches!(err, Err(ConfigError::CeilingExceeded { .. })));
    Ok(())
}
