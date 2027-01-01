//! Defensive offline-replay verification tests for `id_worlds::world::audit`.
//!
//! Covers `WorldAuditLog`, `replay_grants`, and `export_otlp_json` edge cases:
//! - same-record revoke-then-grant ordering and non-string parameter filtering,
//! - schema v1 JSON defaults and mixed-world replay/export behavior,
//! - slice-order replay without `correlation_id` deduplication or timestamp sorting,
//! - `SetCapsCeiling` replacement (including clearing to an empty set),
//! - empty OTLP exports and `u64::MAX` timestamp saturation,
//! - JSONL round-trip fidelity and OTLP severity / optional attribute mapping.

use std::collections::BTreeSet;

use id_worlds::world::{AuditRecord, WorldAuditLog, export_otlp_json, replay_grants};

fn make_record(
    world_id: &str,
    action: &str,
    outcome: &str,
    parameters: serde_json::Value,
    timestamp_ms: u64,
    correlation_id: &str,
) -> AuditRecord {
    AuditRecord {
        schema_version: 2,
        timestamp_ms,
        world_id: world_id.to_owned(),
        actor: "admin".to_owned(),
        action: action.to_owned(),
        parameters,
        outcome: outcome.to_owned(),
        target: world_id.to_owned(),
        correlation_id: correlation_id.to_owned(),
    }
}

#[test]
fn replay_revoke_then_grant_same_cap_and_non_string_filtering() {
    let records = vec![
        make_record(
            "world-a",
            "UpdateCaps",
            "accepted",
            serde_json::json!({
                "grant": ["kv", 42, null, true],
                "revoke": ["kv", 99, {}]
            }),
            1_700_000_000_000,
            "audit:1",
        ),
        make_record(
            "world-a",
            "SetCapsCeiling",
            "accepted",
            serde_json::json!({
                "ceiling": ["kv", 7, false]
            }),
            1_700_000_000_100,
            "audit:2",
        ),
    ];

    let state = replay_grants(&records);
    assert_eq!(state.granted, BTreeSet::from(["kv".to_owned()]));
    assert_eq!(state.ceiling, Some(BTreeSet::from(["kv".to_owned()])));
}

#[test]
fn replay_mixed_world_and_schema_v1_records_surface_current_behavior()
-> Result<(), Box<dyn std::error::Error>> {
    let v1_json = serde_json::json!({
        "schema_version": 1,
        "timestamp_ms": 1_700_000_000_000u64,
        "world_id": "world-a",
        "actor": "admin",
        "action": "UpdateCaps",
        "parameters": {"grant": ["kv"], "revoke": []},
        "outcome": "accepted"
    })
    .to_string();

    let v1_record: AuditRecord = serde_json::from_str(&v1_json)?;
    assert_eq!(v1_record.schema_version, 1);
    assert!(v1_record.target.is_empty());
    assert!(v1_record.correlation_id.is_empty());

    let foreign_record = make_record(
        "world-b",
        "UpdateCaps",
        "accepted",
        serde_json::json!({"grant": ["blob"], "revoke": []}),
        1_700_000_000_500,
        "audit:2",
    );

    let records = vec![v1_record, foreign_record];
    let state = replay_grants(&records);
    // Current contract folds every record in the slice regardless of world_id.
    assert_eq!(
        state.granted,
        BTreeSet::from(["blob".to_owned(), "kv".to_owned()])
    );

    let otlp = export_otlp_json(&records);
    assert_eq!(
        otlp["resourceLogs"][0]["resource"]["attributes"][1]["value"]["stringValue"],
        "world-a"
    );
    assert_eq!(
        otlp["resourceLogs"][0]["scopeLogs"][0]["logRecords"]
            .as_array()
            .map(Vec::len),
        Some(2)
    );
    Ok(())
}

#[test]
fn replay_duplicate_correlation_id_replays_in_slice_order() {
    let records = vec![
        make_record(
            "world-a",
            "UpdateCaps",
            "accepted",
            serde_json::json!({"grant": ["kv"], "revoke": []}),
            1_700_000_002_000,
            "audit:dup",
        ),
        make_record(
            "world-a",
            "UpdateCaps",
            "accepted",
            serde_json::json!({"grant": [], "revoke": ["kv"]}),
            1_700_000_001_000,
            "audit:dup",
        ),
    ];

    let state = replay_grants(&records);
    assert!(state.granted.is_empty());
}

#[test]
fn replay_set_caps_ceiling_replaces_and_clears_previous_ceiling() {
    let records = vec![
        make_record(
            "world-a",
            "SetCapsCeiling",
            "accepted",
            serde_json::json!({"ceiling": ["kv", "blob"]}),
            1_700_000_000_000,
            "audit:1",
        ),
        make_record(
            "world-a",
            "SetCapsCeiling",
            "denied",
            serde_json::json!({"ceiling": ["notify"]}),
            1_700_000_000_100,
            "audit:2",
        ),
        make_record(
            "world-a",
            "SetCapsCeiling",
            "accepted",
            serde_json::json!({"ceiling": []}),
            1_700_000_000_200,
            "audit:3",
        ),
    ];

    let state = replay_grants(&records);
    assert_eq!(state.ceiling, Some(BTreeSet::new()));
}

#[test]
fn otlp_export_handles_empty_log_and_u64_max_timestamp() {
    let empty_otlp = export_otlp_json(&[]);
    assert_eq!(
        empty_otlp["resourceLogs"][0]["resource"]["attributes"][1]["value"]["stringValue"],
        ""
    );
    assert_eq!(
        empty_otlp["resourceLogs"][0]["scopeLogs"][0]["logRecords"]
            .as_array()
            .map(Vec::len),
        Some(0)
    );

    let max_ts_record = make_record(
        "world-z",
        "UpdateCaps",
        "accepted",
        serde_json::json!({"grant": ["kv"], "revoke": []}),
        u64::MAX,
        "audit:max",
    );
    let max_otlp = export_otlp_json(&[max_ts_record]);
    let expected_nanos = u128::from(u64::MAX).saturating_mul(1_000_000).to_string();
    assert_eq!(
        max_otlp["resourceLogs"][0]["scopeLogs"][0]["logRecords"][0]["timeUnixNano"],
        expected_nanos
    );
}

#[test]
fn jsonl_export_and_otlp_severity_mapping_for_audit_outcomes()
-> Result<(), Box<dyn std::error::Error>> {
    let log = WorldAuditLog::new();
    log.record(make_record(
        "world-a",
        "provider_use",
        "first_use_grant",
        serde_json::json!({"capability": "time.now"}),
        1_700_000_000_000,
        "audit:1",
    ));
    log.record(make_record(
        "world-a",
        "provider_use",
        "denied",
        serde_json::json!({"capability": "camera.snapshot"}),
        1_700_000_000_100,
        "",
    ));

    let jsonl = log.to_jsonl();
    let mut parsed = Vec::new();
    for line in jsonl.lines() {
        let entry: AuditRecord = serde_json::from_str(line)?;
        parsed.push(entry);
    }

    assert_eq!(parsed.len(), 2);
    assert_eq!(replay_grants(&parsed), replay_grants(&log.records()));

    let otlp = export_otlp_json(&parsed);
    let log_records = otlp["resourceLogs"][0]["scopeLogs"][0]["logRecords"]
        .as_array()
        .ok_or("missing logRecords array")?;
    assert_eq!(log_records.len(), 2);

    assert_eq!(log_records[0]["severityNumber"], 9);
    assert_eq!(log_records[0]["severityText"], "INFO");
    assert_eq!(log_records[1]["severityNumber"], 13);
    assert_eq!(log_records[1]["severityText"], "WARN");

    let first_attrs = log_records[0]["attributes"]
        .as_array()
        .ok_or("missing attributes on first logRecord")?;
    let second_attrs = log_records[1]["attributes"]
        .as_array()
        .ok_or("missing attributes on second logRecord")?;
    assert!(
        first_attrs
            .iter()
            .any(|attr| attr["key"] == "audit.correlation_id")
    );
    assert!(
        !second_attrs
            .iter()
            .any(|attr| attr["key"] == "audit.correlation_id")
    );
    Ok(())
}
