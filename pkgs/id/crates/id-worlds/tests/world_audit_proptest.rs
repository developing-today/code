//! Property-based tests for `id_worlds::world::audit` (Refs #20785).

use std::collections::BTreeSet;

use id_worlds::world::{AuditRecord, WorldAuditLog, export_otlp_json, replay_grants};
use proptest::prelude::*;

fn cap_name_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("http.fetch".to_owned()),
        Just("ws.connect".to_owned()),
        Just("blob.put".to_owned()),
        Just("kv.read".to_owned()),
        Just("kv.write".to_owned()),
        Just("*".to_owned()),
    ]
}

fn outcome_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("accepted".to_owned()),
        Just("allowed".to_owned()),
        Just("first_use_grant".to_owned()),
        Just("refused".to_owned()),
        Just("denied".to_owned()),
        Just("error".to_owned()),
    ]
}

fn make_record(
    timestamp_ms: u64,
    world_id: &str,
    action: &str,
    outcome: &str,
    parameters: serde_json::Value,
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn audit_log_preserves_fifo_order_and_jsonl_roundtrip(
        world_id in "[a-z0-9-]{1,12}",
        timestamps in prop::collection::vec(0u64..=10_000_000u64, 0..=16),
    ) {
        let log = WorldAuditLog::new();
        prop_assert!(log.is_empty());
        prop_assert_eq!(log.len(), 0);

        let mut expected = Vec::with_capacity(timestamps.len());
        for (idx, ts) in timestamps.iter().enumerate() {
            let rec = make_record(
                *ts,
                &world_id,
                "UpdateCaps",
                "accepted",
                serde_json::json!({"grant": ["http.fetch"], "revoke": []}),
                &format!("corr-{idx}"),
            );
            log.record(rec.clone());
            expected.push(rec);
        }

        prop_assert_eq!(log.len(), expected.len());
        prop_assert_eq!(log.is_empty(), expected.is_empty());
        prop_assert_eq!(log.records(), expected);

        let jsonl = log.to_jsonl();
        let parsed: Vec<AuditRecord> = jsonl
            .lines()
            .map(serde_json::from_str)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|err| TestCaseError::fail(format!("jsonl parse failed: {err}")))?;
        prop_assert_eq!(parsed, expected);
    }

    #[test]
    fn replay_grants_matches_revoke_then_grant_and_ignores_rejected_admin_actions(
        ops in prop::collection::vec(
            (
                prop::collection::vec(cap_name_strategy(), 0..=3),
                prop::collection::vec(cap_name_strategy(), 0..=3),
                outcome_strategy(),
            ),
            0..=12,
        ),
    ) {
        let mut records = Vec::with_capacity(ops.len());
        let mut model_granted = BTreeSet::new();

        for (idx, (revoke, grant, outcome)) in ops.into_iter().enumerate() {
            let rec = make_record(
                idx as u64,
                "world-a",
                "UpdateCaps",
                &outcome,
                serde_json::json!({
                    "revoke": revoke,
                    "grant": grant,
                }),
                &format!("op-{idx}"),
            );
            if outcome == "accepted" {
                for r in &revoke {
                    model_granted.remove(r);
                }
                for g in &grant {
                    model_granted.insert(g.clone());
                }
            }
            records.push(rec);
        }

        let state = replay_grants(&records);
        prop_assert_eq!(state.granted, model_granted);
        prop_assert_eq!(state.ceiling, None);
    }

    #[test]
    fn replay_grants_provider_use_only_folds_first_use_grant_and_tracks_ceiling(
        cap in cap_name_strategy(),
        ceiling_caps in prop::collection::vec(cap_name_strategy(), 0..=4),
        accept_ceiling in any::<bool>(),
    ) {
        let records = vec![
            make_record(
                1,
                "world-a",
                "provider_use",
                "allowed",
                serde_json::json!({"capability": cap}),
                "c1",
            ),
            make_record(
                2,
                "world-a",
                "provider_use",
                "denied",
                serde_json::json!({"capability": cap}),
                "c2",
            ),
        ];
        let before = replay_grants(&records);
        prop_assert!(before.granted.is_empty());

        let mut with_first_use = records;
        with_first_use.push(make_record(
            3,
            "world-a",
            "provider_use",
            "first_use_grant",
            serde_json::json!({"capability": cap}),
            "c3",
        ));
        with_first_use.push(make_record(
            4,
            "world-a",
            "SetCapsCeiling",
            if accept_ceiling { "accepted" } else { "refused" },
            serde_json::json!({"ceiling": ceiling_caps}),
            "c4",
        ));

        let after = replay_grants(&with_first_use);
        let mut expected_granted = BTreeSet::new();
        expected_granted.insert(cap);
        prop_assert_eq!(after.granted, expected_granted);

        let expected_ceiling = accept_ceiling.then(|| ceiling_caps.into_iter().collect());
        prop_assert_eq!(after.ceiling, expected_ceiling);
    }

    #[test]
    fn export_otlp_json_maps_timestamps_severity_and_correlation_id(
        world_id in "[a-z0-9-]{1,12}",
        entries in prop::collection::vec(
            (0u64..=10_000_000_000u64, outcome_strategy(), prop_oneof![Just(String::new()), "[a-z0-9:-]{1,12}"]),
            1..=8,
        ),
    ) {
        let records: Vec<AuditRecord> = entries
            .iter()
            .map(|(ts, outcome, corr)| {
                make_record(
                    *ts,
                    &world_id,
                    "UpdateCaps",
                    outcome,
                    serde_json::json!({}),
                    corr,
                )
            })
            .collect();

        let otlp = export_otlp_json(&records);
        let log_records = otlp["resourceLogs"][0]["scopeLogs"][0]["logRecords"]
            .as_array()
            .ok_or_else(|| TestCaseError::fail("missing logRecords array"))?;
        prop_assert_eq!(log_records.len(), records.len());

        for (exported, rec) in log_records.iter().zip(&records) {
            let expected_ns = u128::from(rec.timestamp_ms)
                .saturating_mul(1_000_000)
                .to_string();
            prop_assert_eq!(exported["timeUnixNano"].as_str(), Some(expected_ns.as_str()));

            let is_success = matches!(
                rec.outcome.as_str(),
                "accepted" | "allowed" | "first_use_grant"
            );
            let (exp_num, exp_text) = if is_success { (9, "INFO") } else { (13, "WARN") };
            prop_assert_eq!(exported["severityNumber"].as_i64(), Some(exp_num));
            prop_assert_eq!(exported["severityText"].as_str(), Some(exp_text));

            let attrs = exported["attributes"]
                .as_array()
                .ok_or_else(|| TestCaseError::fail("missing attributes array"))?;
            let has_corr = attrs
                .iter()
                .any(|a| a["key"].as_str() == Some("audit.correlation_id"));
            prop_assert_eq!(has_corr, !rec.correlation_id.is_empty());
        }
    }
}
