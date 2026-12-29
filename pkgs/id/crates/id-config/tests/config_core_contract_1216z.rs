//! Fail-closed parsing, fixed-gate enforcement, ceiling narrowing, and
//! deterministic resolution tests for `id_config` (Refs #10178).

use id_config::{CONFIG_SCHEMA_VERSION, ConfigDocument, ConfigError, Mode, SyncScope, Tier};

fn base_config_json(mode: &str, overrides_json: &str, gates_json: &str) -> String {
    format!(
        r#"{{
  "schema_version": {CONFIG_SCHEMA_VERSION},
  "config_id": "cfg-lane-a-1216z",
  "revision": 1,
  "mode": "{mode}",
  "protocol_versions": ["v2", "v1"],
  "ceilings": {{
    "max_hops": 6,
    "max_bytes": 1048576,
    "max_time_ms": 10000,
    "max_fan_out": 8
  }},
  "gates": {gates_json},
  "overrides": {overrides_json}
}}"#
    )
}

#[test]
fn deterministic_resolution_sorts_protocol_versions_and_applies_mode_defaults() -> Result<(), String>
{
    let raw = base_config_json("hosted-tenant", "[]", "{}");
    let doc = ConfigDocument::parse(&raw).map_err(|err| format!("parse failed: {err}"))?;
    let resolved = doc
        .resolve()
        .map_err(|err| format!("resolve failed: {err}"))?;

    if resolved.mode != Mode::HostedTenant || resolved.mode.as_str() != "hosted-tenant" {
        return Err("mode resolution mismatch".to_owned());
    }
    if resolved.protocol_versions != vec!["v1".to_owned(), "v2".to_owned()] {
        return Err(format!(
            "protocol_versions must be canonically sorted, got {:?}",
            resolved.protocol_versions
        ));
    }
    if resolved.behavior.max_hops != 3
        || resolved.behavior.sync_scope != SyncScope::Full
        || resolved.behavior.tier != Tier::Warm
    {
        return Err(format!(
            "hosted-tenant mode defaults mismatch: {:?}",
            resolved.behavior
        ));
    }

    let canon1 = resolved
        .canonical_json()
        .map_err(|err| format!("canonical_json 1: {err}"))?;
    let canon2 = doc
        .resolve()
        .map_err(|err| format!("resolve 2: {err}"))?
        .canonical_json()
        .map_err(|err| format!("canonical_json 2: {err}"))?;
    if canon1 != canon2 {
        return Err("canonical_json must be strictly deterministic".to_owned());
    }
    Ok(())
}

#[test]
fn scoped_overrides_may_narrow_ceilings_but_never_widen_them() -> Result<(), String> {
    let narrow_raw = base_config_json(
        "single-node",
        r#"[{"scope":"tenant:alpha","ceilings":{"max_hops":2,"max_fan_out":4}}]"#,
        "{}",
    );
    let narrowed = ConfigDocument::parse(&narrow_raw)
        .map_err(|err| format!("parse narrow: {err}"))?
        .resolve()
        .map_err(|err| format!("resolve narrow: {err}"))?;
    if narrowed.ceilings.max_hops != 2 || narrowed.ceilings.max_fan_out != 4 {
        return Err(format!(
            "expected narrowed ceilings (2, 4), got ({}, {})",
            narrowed.ceilings.max_hops, narrowed.ceilings.max_fan_out
        ));
    }

    let widen_raw = base_config_json(
        "single-node",
        r#"[{"scope":"tenant:beta","ceilings":{"max_hops":7}}]"#,
        "{}",
    );
    let widen_doc =
        ConfigDocument::parse(&widen_raw).map_err(|err| format!("parse widen: {err}"))?;
    if !matches!(
        widen_doc.validate(),
        Err(ConfigError::CeilingWidened {
            field: "max_hops",
            ..
        })
    ) {
        return Err(
            "attempting to widen ceiling in scoped override must fail with CeilingWidened"
                .to_owned(),
        );
    }
    Ok(())
}

#[test]
fn fixed_gates_unknown_fields_and_bad_schema_version_fail_closed() -> Result<(), String> {
    let disabled_gate_raw =
        base_config_json("single-node", "[]", r#"{"signature_verification":false}"#);
    let disabled_doc = ConfigDocument::parse(&disabled_gate_raw)
        .map_err(|err| format!("parse disabled gate: {err}"))?;
    if !matches!(
        disabled_doc.validate(),
        Err(ConfigError::FixedGateDisabled(_))
    ) {
        return Err("disabling a fixed admission gate must fail with FixedGateDisabled".to_owned());
    }

    let unknown_field_raw = format!(
        r#"{{
  "schema_version": {CONFIG_SCHEMA_VERSION},
  "config_id": "cfg-unknown",
  "revision": 1,
  "mode": "single-node",
  "protocol_versions": ["v1"],
  "ceilings": {{"max_hops": 2, "max_bytes": 1024, "max_time_ms": 1000, "max_fan_out": 2}},
  "unexpected_knob": true
}}"#
    );
    if !matches!(
        ConfigDocument::parse(&unknown_field_raw),
        Err(ConfigError::Parse(_))
    ) {
        return Err("unknown top-level field must be rejected fail-closed".to_owned());
    }

    let bad_ver_raw = format!(
        r#"{{
  "schema_version": {},
  "config_id": "cfg-bad-ver",
  "revision": 1,
  "mode": "single-node",
  "protocol_versions": ["v1"],
  "ceilings": {{"max_hops": 2, "max_bytes": 1024, "max_time_ms": 1000, "max_fan_out": 2}}
}}"#,
        CONFIG_SCHEMA_VERSION + 99
    );
    let bad_ver_doc =
        ConfigDocument::parse(&bad_ver_raw).map_err(|err| format!("parse bad version: {err}"))?;
    if !matches!(
        bad_ver_doc.validate(),
        Err(ConfigError::UnsupportedSchemaVersion { .. })
    ) {
        return Err(
            "unsupported schema_version must fail with UnsupportedSchemaVersion".to_owned(),
        );
    }
    Ok(())
}
