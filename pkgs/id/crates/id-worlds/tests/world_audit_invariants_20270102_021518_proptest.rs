//! Property-based invariants for `id_worlds::world::audit` (Wave 214 audit, Refs #20785).

use std::collections::BTreeSet;

use id_worlds::world::{AuditRecord, GrantsState, WorldAuditLog, export_otlp_json, replay_grants};
use proptest::prelude::*;

const AUDIT_RETENTION_CAP: usize = 4096;

fn arb_outcome() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("accepted".to_owned()),
        Just("allowed".to_owned()),
        Just("first_use_grant".to_owned()),
        Just("refused".to_owned()),
        Just("denied".to_owned()),
        Just("error".to_owned()),
    ]
}

fn arb_cap_name() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("clock".to_owned()),
        Just("random".to_owned()),
        Just("http.fetch".to_owned()),
        Just("kv.read".to_owned()),
        Just("kv.write".to_owned()),
        Just("*".to_owned()),
    ]
}

fn arb_audit_record() -> impl Strategy<Value = AuditRecord> {
    (
        any::<u8>(),
        any::<u64>(),
        "[a-z0-9_-]{1,16}",
        "[a-z0-9_-]{1,16}",
        "[A-Za-z0-9_]{1,16}",
        arb_outcome(),
        "[a-z0-9_./-]{0,16}",
        "[a-z0-9-]{0,16}",
    )
        .prop_map(
            |(
                schema_version,
                timestamp_ms,
                world_id,
                actor,
                action,
                outcome,
                target,
                correlation_id,
            )| AuditRecord {
                schema_version,
                timestamp_ms,
                world_id,
                actor,
                action,
                parameters: serde_json::json!({ "k": "v" }),
                outcome,
                target,
                correlation_id,
            },
        )
}

fn make_record(action: &str, outcome: &str, parameters: serde_json::Value) -> AuditRecord {
    AuditRecord {
        schema_version: 2,
        timestamp_ms: 1_700_000_000_000,
        world_id: "world-audit-w214".to_owned(),
        actor: "admin".to_owned(),
        action: action.to_owned(),
        parameters,
        outcome: outcome.to_owned(),
        target: "world-audit-w214".to_owned(),
        correlation_id: "corr-1".to_owned(),
    }
}

proptest! {
    #[test]
    fn audit_log_preserves_fifo_order_shared_handle_and_jsonl_roundtrip(
        records in prop::collection::vec(arb_audit_record(), 0..=48),
    ) {
        let log = WorldAuditLog::new();
        let shared = log.clone();
        prop_assert!(log.is_empty());
        prop_assert_eq!(log.len(), 0);

        for (idx, rec) in records.iter().cloned().enumerate() {
            if idx % 2 == 0 {
                log.record(rec);
            } else {
                shared.record(rec);
            }
        }

        prop_assert_eq!(log.len(), records.len());
        prop_assert_eq!(shared.len(), records.len());
        prop_assert_eq!(log.is_empty(), records.is_empty());

        let snapshot = log.records();
        prop_assert_eq!(snapshot.len(), records.len());
        for (actual, expected) in snapshot.iter().zip(records.iter()) {
            prop_assert_eq!(actual.schema_version, expected.schema_version);
            prop_assert_eq!(actual.timestamp_ms, expected.timestamp_ms);
            prop_assert_eq!(&actual.world_id, &expected.world_id);
            prop_assert_eq!(&actual.actor, &expected.actor);
            prop_assert_eq!(&actual.action, &expected.action);
            prop_assert_eq!(&actual.outcome, &expected.outcome);
            prop_assert_eq!(&actual.target, &expected.target);
            prop_assert_eq!(&actual.correlation_id, &expected.correlation_id);
            prop_assert_eq!(&actual.parameters, &expected.parameters);
        }

        let jsonl = log.to_jsonl();
        let lines: Vec<&str> = jsonl.lines().collect();
        prop_assert_eq!(lines.len(), records.len());
        for (line, expected) in lines.iter().zip(records.iter()) {
            let parsed = serde_json::from_str::<AuditRecord>(line);
            prop_assert!(parsed.is_ok(), "every JSONL line must parse as AuditRecord");
            if let Ok(decoded) = parsed {
                prop_assert_eq!(decoded.timestamp_ms, expected.timestamp_ms);
                prop_assert_eq!(&decoded.action, &expected.action);
                prop_assert_eq!(&decoded.outcome, &expected.outcome);
                prop_assert_eq!(&decoded.correlation_id, &expected.correlation_id);
            }
        }
    }

    #[test]
    fn audit_log_evicts_oldest_records_past_retention_cap(
        overflow in 1_usize..=128,
    ) {
        let log = WorldAuditLog::new();
        let total = AUDIT_RETENTION_CAP.saturating_add(overflow);
        for seq in 0..total {
            let mut rec = make_record("Ping", "accepted", serde_json::json!({}));
            rec.timestamp_ms = u64::try_from(seq).unwrap_or(u64::MAX);
            log.record(rec);
        }

        prop_assert_eq!(log.len(), AUDIT_RETENTION_CAP);
        let retained = log.records();
        prop_assert_eq!(retained.len(), AUDIT_RETENTION_CAP);
        let expected_first = u64::try_from(overflow).unwrap_or(u64::MAX);
        let expected_last = u64::try_from(total.saturating_sub(1)).unwrap_or(u64::MAX);
        prop_assert_eq!(retained.first().map(|r| r.timestamp_ms), Some(expected_first));
        prop_assert_eq!(retained.last().map(|r| r.timestamp_ms), Some(expected_last));
    }

    #[test]
    fn replay_grants_revokes_before_grants_and_ignores_non_accepted(
        initial in prop::collection::vec(arb_cap_name(), 0..=6),
        revoke in prop::collection::vec(arb_cap_name(), 0..=6),
        grant in prop::collection::vec(arb_cap_name(), 0..=6),
        ceiling in prop::collection::vec(arb_cap_name(), 0..=6),
        refused_outcome in prop_oneof![Just("refused"), Just("denied"), Just("error")],
    ) {
        prop_assert_eq!(replay_grants(&[]), GrantsState::default());

        let records = vec![
            make_record("UpdateCaps", "accepted", serde_json::json!({ "grant": initial })),
            make_record("UpdateCaps", refused_outcome, serde_json::json!({ "revoke": ["clock", "random", "*"], "grant": ["should-not-apply"] })),
            make_record("SetCapsCeiling", refused_outcome, serde_json::json!({ "ceiling": ["should-not-apply"] })),
            make_record("UpdateCaps", "accepted", serde_json::json!({ "revoke": revoke, "grant": grant })),
            make_record("SetCapsCeiling", "accepted", serde_json::json!({ "ceiling": ceiling })),
        ];

        let state = replay_grants(&records);

        let mut expected_granted: BTreeSet<String> = initial.into_iter().collect();
        for name in &revoke {
            expected_granted.remove(name);
        }
        for name in &grant {
            expected_granted.insert(name.clone());
        }
        let expected_ceiling: BTreeSet<String> = ceiling.into_iter().collect();

        prop_assert_eq!(state.granted, expected_granted);
        prop_assert_eq!(state.ceiling, Some(expected_ceiling));
    }

    #[test]
    fn replay_grants_provider_use_only_folds_first_use_grant(
        events in prop::collection::vec((arb_cap_name(), arb_outcome()), 0..=24),
    ) {
        let records: Vec<AuditRecord> = events
            .iter()
            .map(|(cap, outcome)| {
                make_record(
                    "provider_use",
                    outcome,
                    serde_json::json!({ "capability": cap }),
                )
            })
            .collect();

        let state = replay_grants(&records);
        let expected: BTreeSet<String> = events
            .into_iter()
            .filter_map(|(cap, outcome)| (outcome == "first_use_grant").then_some(cap))
            .collect();

        prop_assert_eq!(state.granted, expected);
        prop_assert!(state.ceiling.is_none());
    }

    #[test]
    fn export_otlp_json_maps_severity_timestamp_and_correlation_id(
        records in prop::collection::vec(arb_audit_record(), 0..=24),
    ) {
        let payload = export_otlp_json(&records);
        let resource_logs = payload.get("resourceLogs").and_then(serde_json::Value::as_array);
        prop_assert!(resource_logs.is_some());
        if let Some(rlogs) = resource_logs {
            prop_assert_eq!(rlogs.len(), 1);
            if let Some(first_res) = rlogs.first() {
                let expected_world = records.first().map_or("", |r| r.world_id.as_str());
                let res_attrs = first_res
                    .get("resource")
                    .and_then(|r| r.get("attributes"))
                    .and_then(serde_json::Value::as_array);
                prop_assert!(res_attrs.is_some());
                if let Some(attrs) = res_attrs {
                    let world_attr = attrs.iter().find(|a| {
                        a.get("key").and_then(serde_json::Value::as_str) == Some("world.id")
                    });
                    let actual_world = world_attr
                        .and_then(|a| a.get("value"))
                        .and_then(|v| v.get("stringValue"))
                        .and_then(serde_json::Value::as_str);
                    prop_assert_eq!(actual_world, Some(expected_world));
                }

                let log_records = first_res
                    .get("scopeLogs")
                    .and_then(serde_json::Value::as_array)
                    .and_then(|s| s.first())
                    .and_then(|s| s.get("logRecords"))
                    .and_then(serde_json::Value::as_array);
                prop_assert!(log_records.is_some());
                if let Some(exported) = log_records {
                    prop_assert_eq!(exported.len(), records.len());
                    for (entry, rec) in exported.iter().zip(records.iter()) {
                        let expected_nanos = u128::from(rec.timestamp_ms)
                            .saturating_mul(1_000_000)
                            .to_string();
                        prop_assert_eq!(
                            entry.get("timeUnixNano").and_then(serde_json::Value::as_str),
                            Some(expected_nanos.as_str())
                        );

                        let is_success = matches!(
                            rec.outcome.as_str(),
                            "accepted" | "allowed" | "first_use_grant"
                        );
                        let expected_sev_num = if is_success { 9_u64 } else { 13_u64 };
                        let expected_sev_txt = if is_success { "INFO" } else { "WARN" };
                        prop_assert_eq!(
                            entry.get("severityNumber").and_then(serde_json::Value::as_u64),
                            Some(expected_sev_num)
                        );
                        prop_assert_eq!(
                            entry.get("severityText").and_then(serde_json::Value::as_str),
                            Some(expected_sev_txt)
                        );

                        let has_corr = entry
                            .get("attributes")
                            .and_then(serde_json::Value::as_array)
                            .is_some_and(|attrs| {
                                attrs.iter().any(|a| {
                                    a.get("key").and_then(serde_json::Value::as_str)
                                        == Some("audit.correlation_id")
                                })
                            });
                        prop_assert_eq!(has_corr, !rec.correlation_id.is_empty());
                    }
                }
            }
        }
    }
}
