//! Edge property-based tests for `id_worlds::world::audit`.

use std::collections::BTreeSet;

use id_worlds::world::{AuditRecord, WorldAuditLog, export_otlp_json, replay_grants};
use proptest::prelude::*;
use serde_json::json;

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9_.:-]{1,20}"
}

fn outcome_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("accepted".to_owned()),
        Just("allowed".to_owned()),
        Just("first_use_grant".to_owned()),
        Just("refused".to_owned()),
        Just("denied".to_owned()),
    ]
}

fn make_record(
    timestamp_ms: u64,
    world_id: &str,
    actor: &str,
    action: &str,
    outcome: &str,
    parameters: serde_json::Value,
    correlation_id: &str,
) -> AuditRecord {
    AuditRecord {
        schema_version: 2,
        timestamp_ms,
        world_id: world_id.to_owned(),
        actor: actor.to_owned(),
        action: action.to_owned(),
        parameters,
        outcome: outcome.to_owned(),
        target: world_id.to_owned(),
        correlation_id: correlation_id.to_owned(),
    }
}

proptest! {
    #[test]
    fn audit_log_preserves_order_jsonl_and_shared_clone_view(
        world_id in ident_strategy(),
        timestamps in proptest::collection::vec(any::<u64>(), 0..=48),
    ) {
        let log = WorldAuditLog::new();
        let mirror = log.clone();
        prop_assert!(log.is_empty());
        prop_assert_eq!(log.len(), 0);

        for (idx, ts) in timestamps.iter().copied().enumerate() {
            let rec = make_record(
                ts,
                &world_id,
                "admin",
                "UpdateCaps",
                "accepted",
                json!({"idx": idx}),
                "",
            );
            log.record(rec);
        }

        prop_assert_eq!(log.len(), timestamps.len());
        prop_assert_eq!(mirror.len(), timestamps.len());
        prop_assert_eq!(log.is_empty(), timestamps.is_empty());

        let snapshot = mirror.records();
        prop_assert_eq!(snapshot.len(), timestamps.len());
        for (rec, expected_ts) in snapshot.iter().zip(timestamps.iter().copied()) {
            prop_assert_eq!(rec.timestamp_ms, expected_ts);
        }

        let jsonl = log.to_jsonl();
        let lines: Vec<&str> = jsonl.lines().collect();
        prop_assert_eq!(lines.len(), timestamps.len());
        for line in lines {
            let parsed: Result<serde_json::Value, _> = serde_json::from_str(line);
            prop_assert!(parsed.is_ok());
        }
    }

    #[test]
    fn replay_grants_applies_revokes_before_grants_and_filters_outcomes(
        overlap_cap in ident_strategy(),
        revoked_cap in ident_strategy(),
        refused_cap in ident_strategy(),
        first_use_cap in ident_strategy(),
        allowed_cap in ident_strategy(),
        ceiling_cap in ident_strategy(),
    ) {
        prop_assume!(overlap_cap != revoked_cap);
        prop_assume!(refused_cap != overlap_cap && refused_cap != first_use_cap);
        prop_assume!(revoked_cap != first_use_cap);
        prop_assume!(allowed_cap != overlap_cap && allowed_cap != first_use_cap);

        let records = vec![
            make_record(
                1,
                "w1",
                "admin",
                "UpdateCaps",
                "accepted",
                json!({"grant": [overlap_cap, revoked_cap], "revoke": []}),
                "c1",
            ),
            make_record(
                2,
                "w1",
                "admin",
                "UpdateCaps",
                "refused",
                json!({"grant": [refused_cap], "revoke": [overlap_cap]}),
                "c2",
            ),
            make_record(
                3,
                "w1",
                "admin",
                "UpdateCaps",
                "accepted",
                json!({"revoke": [overlap_cap, revoked_cap], "grant": [overlap_cap]}),
                "c3",
            ),
            make_record(
                4,
                "w1",
                "guest",
                "provider_use",
                "first_use_grant",
                json!({"capability": first_use_cap}),
                "c4",
            ),
            make_record(
                5,
                "w1",
                "guest",
                "provider_use",
                "allowed",
                json!({"capability": allowed_cap}),
                "c5",
            ),
            make_record(
                6,
                "w1",
                "admin",
                "SetCapsCeiling",
                "accepted",
                json!({"ceiling": [ceiling_cap]}),
                "c6",
            ),
        ];

        let state = replay_grants(&records);
        prop_assert!(state.granted.contains(&overlap_cap));
        prop_assert!(state.granted.contains(&first_use_cap));
        prop_assert!(!state.granted.contains(&revoked_cap));
        prop_assert!(!state.granted.contains(&refused_cap));
        prop_assert!(!state.granted.contains(&allowed_cap));

        let mut expected_ceiling = BTreeSet::new();
        expected_ceiling.insert(ceiling_cap);
        prop_assert_eq!(state.ceiling, Some(expected_ceiling));
    }

    #[test]
    fn export_otlp_json_maps_severity_nanoseconds_and_correlation_id(
        timestamp_ms in any::<u64>(),
        world_id in ident_strategy(),
        outcome in outcome_strategy(),
        correlation_id in prop_oneof![Just(String::new()), ident_strategy()],
    ) {
        let rec = make_record(
            timestamp_ms,
            &world_id,
            "actor-1",
            "UpdateCaps",
            &outcome,
            json!({}),
            &correlation_id,
        );
        let payload = export_otlp_json(&[rec]);
        let log_rec = &payload["resourceLogs"][0]["scopeLogs"][0]["logRecords"][0];

        let expected_nanos = u128::from(timestamp_ms).saturating_mul(1_000_000).to_string();
        prop_assert_eq!(log_rec["timeUnixNano"].as_str(), Some(expected_nanos.as_str()));

        let is_success = matches!(outcome.as_str(), "accepted" | "allowed" | "first_use_grant");
        let expected_sev_num = if is_success { 9 } else { 13 };
        let expected_sev_txt = if is_success { "INFO" } else { "WARN" };
        prop_assert_eq!(log_rec["severityNumber"].as_i64(), Some(expected_sev_num));
        prop_assert_eq!(log_rec["severityText"].as_str(), Some(expected_sev_txt));

        let attrs = log_rec["attributes"].as_array();
        prop_assert!(attrs.is_some());
        if let Some(attr_list) = attrs {
            let has_corr = attr_list
                .iter()
                .any(|item| item["key"].as_str() == Some("audit.correlation_id"));
            prop_assert_eq!(has_corr, !correlation_id.is_empty());
        }
    }
}
