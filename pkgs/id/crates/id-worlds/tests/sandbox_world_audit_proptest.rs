//! Property-based tests for `id_worlds::world` audit retention, grant replay,
//! OTLP/JSON log export, and (`sandbox-exec`) `GuestCall` metadata invariants.
//!
//! Refs #20785.

#![allow(missing_docs)]

use std::collections::BTreeSet;

use id_worlds::world::{AuditRecord, GrantsState, WorldAuditLog, export_otlp_json, replay_grants};
use proptest::prelude::*;
use serde_json::json;

fn cap_name() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("*".to_owned()),
        "[a-z]{2,8}\\.[a-z]{2,8}",
    ]
}

fn world_id_strat() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,20}"
}

fn outcome_strat() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("accepted".to_owned()),
        Just("allowed".to_owned()),
        Just("first_use_grant".to_owned()),
        Just("denied".to_owned()),
        Just("refused".to_owned()),
        Just("error".to_owned()),
    ]
}

fn make_record(
    world_id: &str,
    timestamp_ms: u64,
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
    #[test]
    fn world_audit_log_preserves_order_and_valid_jsonl(
        world_id in world_id_strat(),
        timestamps in prop::collection::vec(any::<u64>(), 0..32),
    ) {
        let log = WorldAuditLog::new();
        prop_assert!(log.is_empty());
        prop_assert_eq!(log.len(), 0);

        for (idx, ts) in timestamps.iter().enumerate() {
            log.record(make_record(
                &world_id,
                *ts,
                "UpdateCaps",
                "accepted",
                json!({}),
                &format!("corr:{idx}"),
            ));
        }

        let retained = log.records();
        prop_assert_eq!(retained.len(), timestamps.len());
        prop_assert_eq!(log.len(), timestamps.len());
        prop_assert_eq!(log.is_empty(), timestamps.is_empty());
        for (rec, expected_ts) in retained.iter().zip(timestamps.iter()) {
            prop_assert_eq!(rec.timestamp_ms, *expected_ts);
        }

        let jsonl = log.to_jsonl();
        let lines: Vec<&str> = jsonl.lines().collect();
        prop_assert_eq!(lines.len(), timestamps.len());
        for line in lines {
            let parsed: Result<serde_json::Value, _> = serde_json::from_str(line);
            prop_assert!(parsed.is_ok(), "each JSONL line must parse as valid JSON");
        }
    }

    #[test]
    fn replay_grants_revoke_before_grant_and_ignores_non_accepted(
        world_id in world_id_strat(),
        initial_grants in prop::collection::vec(cap_name(), 0..6),
        revokes in prop::collection::vec(cap_name(), 0..6),
        regrants in prop::collection::vec(cap_name(), 0..6),
        refused_grants in prop::collection::vec(cap_name(), 0..4),
        ceiling_caps in prop::collection::vec(cap_name(), 0..6),
    ) {
        let records = vec![
            make_record(
                &world_id,
                1,
                "UpdateCaps",
                "accepted",
                json!({ "grant": initial_grants }),
                "c1",
            ),
            // Non-accepted UpdateCaps must not mutate state.
            make_record(
                &world_id,
                2,
                "UpdateCaps",
                "refused",
                json!({ "grant": refused_grants, "revoke": initial_grants }),
                "c2",
            ),
            // Accepted UpdateCaps removes revokes first, then adds grants.
            make_record(
                &world_id,
                3,
                "UpdateCaps",
                "accepted",
                json!({ "revoke": revokes, "grant": regrants }),
                "c3",
            ),
            // Accepted SetCapsCeiling replaces ceiling.
            make_record(
                &world_id,
                4,
                "SetCapsCeiling",
                "accepted",
                json!({ "ceiling": ceiling_caps }),
                "c4",
            ),
            // Denied SetCapsCeiling must not overwrite ceiling.
            make_record(
                &world_id,
                5,
                "SetCapsCeiling",
                "denied",
                json!({ "ceiling": [] }),
                "c5",
            ),
        ];

        let state = replay_grants(&records);

        let mut expected_granted: BTreeSet<String> = initial_grants.into_iter().collect();
        for r in &revokes {
            expected_granted.remove(r);
        }
        for g in &regrants {
            expected_granted.insert(g.clone());
        }
        let expected_ceiling: BTreeSet<String> = ceiling_caps.into_iter().collect();

        prop_assert_eq!(
            state,
            GrantsState {
                granted: expected_granted,
                ceiling: Some(expected_ceiling),
            }
        );
    }

    #[test]
    fn replay_grants_provider_use_only_folds_first_use_grant(
        world_id in world_id_strat(),
        first_use_cap in cap_name(),
        allowed_cap in cap_name(),
        denied_cap in cap_name(),
    ) {
        let records = vec![
            make_record(
                &world_id,
                10,
                "provider_use",
                "first_use_grant",
                json!({ "capability": first_use_cap }),
                "p1",
            ),
            make_record(
                &world_id,
                11,
                "provider_use",
                "allowed",
                json!({ "capability": allowed_cap }),
                "p2",
            ),
            make_record(
                &world_id,
                12,
                "provider_use",
                "denied",
                json!({ "capability": denied_cap }),
                "p3",
            ),
        ];

        let state = replay_grants(&records);
        let mut expected = BTreeSet::new();
        expected.insert(first_use_cap);
        prop_assert_eq!(state.granted, expected);
        prop_assert_eq!(state.ceiling, None);
    }

    #[test]
    fn export_otlp_json_maps_severity_timestamps_and_correlation_id(
        world_id in world_id_strat(),
        timestamp_ms in any::<u64>(),
        outcome in outcome_strat(),
        correlation_id in prop_oneof![Just(String::new()), "[a-z0-9:_-]{1,16}"],
    ) {
        let rec = make_record(
            &world_id,
            timestamp_ms,
            "UpdateCaps",
            &outcome,
            json!({}),
            &correlation_id,
        );
        let payload = export_otlp_json(&[rec]);

        let expected_ns = u128::from(timestamp_ms)
            .saturating_mul(1_000_000)
            .to_string();
        let is_success = matches!(outcome.as_str(), "accepted" | "allowed" | "first_use_grant");
        let expected_sev_num = if is_success { 9 } else { 13 };
        let expected_sev_text = if is_success { "INFO" } else { "WARN" };

        let log_rec = &payload["resourceLogs"][0]["scopeLogs"][0]["logRecords"][0];
        prop_assert_eq!(log_rec["timeUnixNano"].as_str(), Some(expected_ns.as_str()));
        prop_assert_eq!(log_rec["severityNumber"].as_i64(), Some(expected_sev_num));
        prop_assert_eq!(log_rec["severityText"].as_str(), Some(expected_sev_text));

        let attrs = log_rec["attributes"].as_array();
        prop_assert!(attrs.is_some());
        if let Some(list) = attrs {
            let has_corr = list
                .iter()
                .any(|a| a["key"].as_str() == Some("audit.correlation_id"));
            prop_assert_eq!(has_corr, !correlation_id.is_empty());
        }
    }
}

#[cfg(feature = "sandbox-exec")]
#[test]
fn sandbox_guest_call_names_are_non_empty_and_unique() {
    use id_worlds::sandbox::GuestCall;
    let mut seen = BTreeSet::new();
    for call in GuestCall::ALL {
        let name = call.name();
        assert!(!name.is_empty());
        assert!(seen.insert(name), "duplicate GuestCall name: {name}");
    }
    assert_eq!(seen.len(), GuestCall::ALL.len());
}
