//! Property-based tests for [`id_worlds::world`] audit log / OTLP export /
//! grants replay (`src/world/audit.rs`) and [`id_worlds::world::spill_pool`]
//! (`src/world/spill_pool.rs`) (Wave 60 audit, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_worlds::world::spill_pool::{
    FAILOVER_REVOKE_REASON, FailoverCause, FailoverPlanError, LeaseAction, PoolMember,
    READER_OBSERVATION_CYCLES, SpillPool,
};
use id_worlds::world::{
    AuditRecord, DO_WRITE_LEASE_HOLDER, GrantsState, JournalEntry, WorldAuditLog, WriteLease,
    export_otlp_json, replay_grants,
};
use proptest::prelude::*;

const MAX_RETAINED_AUDIT_RECORDS: usize = 4096;

fn make_audit_record(
    timestamp_ms: u64,
    world_id: String,
    actor: String,
    action: String,
    outcome: String,
    correlation_id: String,
    parameters: serde_json::Value,
) -> AuditRecord {
    AuditRecord {
        schema_version: 2,
        timestamp_ms,
        world_id: world_id.clone(),
        actor,
        action,
        parameters,
        outcome,
        target: world_id,
        correlation_id,
    }
}

#[derive(Clone, Debug)]
enum AuditOp {
    UpdateCaps {
        accepted: bool,
        revoke: Vec<String>,
        grant: Vec<String>,
    },
    SetCapsCeiling {
        accepted: bool,
        ceiling: Vec<String>,
    },
    ProviderUse {
        outcome: String,
        capability: String,
    },
    OtherAdmin {
        accepted: bool,
    },
}

fn cap_name_strategy() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "kv".to_owned(),
        "blob".to_owned(),
        "notify".to_owned(),
        "http.fetch".to_owned(),
        "ws.connect".to_owned(),
        "*".to_owned(),
    ])
}

fn audit_op_strategy() -> impl Strategy<Value = AuditOp> {
    prop_oneof![
        (
            any::<bool>(),
            prop::collection::vec(cap_name_strategy(), 0..4),
            prop::collection::vec(cap_name_strategy(), 0..4),
        )
            .prop_map(|(accepted, revoke, grant)| AuditOp::UpdateCaps {
                accepted,
                revoke,
                grant,
            }),
        (
            any::<bool>(),
            prop::collection::vec(cap_name_strategy(), 0..4),
        )
            .prop_map(|(accepted, ceiling)| AuditOp::SetCapsCeiling { accepted, ceiling }),
        (
            prop::sample::select(vec![
                "first_use_grant".to_owned(),
                "allowed".to_owned(),
                "denied".to_owned(),
            ]),
            cap_name_strategy(),
        )
            .prop_map(|(outcome, capability)| AuditOp::ProviderUse {
                outcome,
                capability,
            }),
        any::<bool>().prop_map(|accepted| AuditOp::OtherAdmin { accepted }),
    ]
}

fn op_to_record(idx: usize, op: &AuditOp) -> AuditRecord {
    let ts = 1_700_000_000_000u64.saturating_add(u64::try_from(idx).unwrap());
    match op {
        AuditOp::UpdateCaps {
            accepted,
            revoke,
            grant,
        } => make_audit_record(
            ts,
            "world-prop".to_owned(),
            "admin".to_owned(),
            "UpdateCaps".to_owned(),
            if *accepted {
                "accepted".to_owned()
            } else {
                "refused".to_owned()
            },
            format!("corr:{idx}"),
            serde_json::json!({"revoke": revoke, "grant": grant}),
        ),
        AuditOp::SetCapsCeiling { accepted, ceiling } => make_audit_record(
            ts,
            "world-prop".to_owned(),
            "admin".to_owned(),
            "SetCapsCeiling".to_owned(),
            if *accepted {
                "accepted".to_owned()
            } else {
                "denied".to_owned()
            },
            format!("corr:{idx}"),
            serde_json::json!({"ceiling": ceiling}),
        ),
        AuditOp::ProviderUse {
            outcome,
            capability,
        } => make_audit_record(
            ts,
            "world-prop".to_owned(),
            "guest".to_owned(),
            "provider_use".to_owned(),
            outcome.clone(),
            String::new(),
            serde_json::json!({"capability": capability}),
        ),
        AuditOp::OtherAdmin { accepted } => make_audit_record(
            ts,
            "world-prop".to_owned(),
            "admin".to_owned(),
            "ReloadProgram".to_owned(),
            if *accepted {
                "accepted".to_owned()
            } else {
                "error".to_owned()
            },
            format!("corr:{idx}"),
            serde_json::json!({}),
        ),
    }
}

fn make_eligible_member(
    pool: &mut SpillPool,
    identity: &str,
    replay_position: u64,
    journal_tip: u64,
    max_catch_up_lag: u64,
    healthy: bool,
    holder_count: u32,
) {
    pool.configure(identity);
    for cycle in 0..u64::from(READER_OBSERVATION_CYCLES) {
        let recorded = pool.observe(
            identity,
            cycle,
            true,
            true,
            healthy,
            replay_position,
            journal_tip,
            max_catch_up_lag,
            holder_count,
        );
        assert!(recorded);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn world_audit_log_preserves_order_and_jsonl_roundtrip(
        ops in prop::collection::vec(audit_op_strategy(), 0..32),
    ) {
        let log = WorldAuditLog::new();
        prop_assert!(log.is_empty());
        let expected: Vec<AuditRecord> = ops
            .iter()
            .enumerate()
            .map(|(idx, op)| op_to_record(idx, op))
            .collect();
        for rec in &expected {
            log.record(rec.clone());
        }
        prop_assert_eq!(log.len(), expected.len());
        prop_assert_eq!(log.is_empty(), expected.is_empty());
        prop_assert_eq!(log.records(), expected);

        let jsonl = log.to_jsonl();
        let parsed: Vec<AuditRecord> = jsonl
            .lines()
            .map(|line| serde_json::from_str::<AuditRecord>(line).unwrap())
            .collect();
        prop_assert_eq!(parsed, expected);
    }

    #[test]
    fn replay_grants_matches_reference_model(
        ops in prop::collection::vec(audit_op_strategy(), 0..40),
    ) {
        let records: Vec<AuditRecord> = ops
            .iter()
            .enumerate()
            .map(|(idx, op)| op_to_record(idx, op))
            .collect();
        let mut expected = GrantsState::default();
        for op in &ops {
            match op {
                AuditOp::UpdateCaps {
                    accepted: true,
                    revoke,
                    grant,
                } => {
                    for cap in revoke {
                        expected.granted.remove(cap);
                    }
                    for cap in grant {
                        expected.granted.insert(cap.clone());
                    }
                }
                AuditOp::SetCapsCeiling {
                    accepted: true,
                    ceiling,
                } => {
                    expected.ceiling = Some(ceiling.iter().cloned().collect::<BTreeSet<_>>());
                }
                AuditOp::ProviderUse {
                    outcome,
                    capability,
                } if outcome == "first_use_grant" => {
                    expected.granted.insert(capability.clone());
                }
                _ => {}
            }
        }
        prop_assert_eq!(replay_grants(&records), expected);
    }

    #[test]
    fn export_otlp_json_maps_severity_nanos_and_correlation_id(
        ts_ms in any::<u64>(),
        outcome in prop::sample::select(vec![
            "accepted".to_owned(),
            "allowed".to_owned(),
            "first_use_grant".to_owned(),
            "refused".to_owned(),
            "denied".to_owned(),
            "error".to_owned(),
        ]),
        has_corr in any::<bool>(),
    ) {
        let corr = if has_corr {
            "corr-42".to_owned()
        } else {
            String::new()
        };
        let rec = make_audit_record(
            ts_ms,
            "world-otlp".to_owned(),
            "admin".to_owned(),
            "UpdateCaps".to_owned(),
            outcome.clone(),
            corr,
            serde_json::json!({"grant": ["kv"]}),
        );
        let payload = export_otlp_json(std::slice::from_ref(&rec));
        let log_records = payload["resourceLogs"][0]["scopeLogs"][0]["logRecords"]
            .as_array()
            .unwrap();
        prop_assert_eq!(log_records.len(), 1);
        let entry = &log_records[0];

        let is_success = matches!(outcome.as_str(), "accepted" | "allowed" | "first_use_grant");
        prop_assert_eq!(entry["severityNumber"].as_u64(), Some(if is_success { 9 } else { 13 }));
        prop_assert_eq!(
            entry["severityText"].as_str(),
            Some(if is_success { "INFO" } else { "WARN" })
        );
        let expected_nanos = u128::from(ts_ms).saturating_mul(1_000_000).to_string();
        prop_assert_eq!(entry["timeUnixNano"].as_str(), Some(expected_nanos.as_str()));

        let attrs = entry["attributes"].as_array().unwrap();
        let has_corr_attr = attrs
            .iter()
            .any(|attr| attr["key"].as_str() == Some("audit.correlation_id"));
        prop_assert_eq!(has_corr_attr, has_corr);
    }

    #[test]
    fn pool_member_observation_window_consecutive_idempotent_and_reset(
        start_cycle in 0u64..=1_000_000,
        tip in 10u64..=10_000,
        max_lag in 0u64..=10,
        lag in 0u64..=10,
        healthy in any::<bool>(),
        holder_count in 0u32..=100,
    ) {
        let mut member = PoolMember::configured("node-a");
        let bounded_lag = lag.min(max_lag);
        let replay = tip - bounded_lag;

        for offset in 0..u64::from(READER_OBSERVATION_CYCLES) {
            let cycle = start_cycle + offset;
            member.observe(cycle, true, true, healthy, replay, tip, max_lag, holder_count);
            // Repeating the same cycle is idempotent on tip_observation_cycles.
            let count_before = member.tip_observation_cycles;
            member.observe(cycle, true, true, healthy, replay, tip, max_lag, holder_count);
            prop_assert_eq!(member.tip_observation_cycles, count_before);
        }

        prop_assert!(member.eligible(tip, max_lag));
        prop_assert_eq!(member.remaining_observation_cycles(), 0);
        prop_assert_eq!(member.lag(), Some(bounded_lag));
        prop_assert_eq!(member.is_caught_up(), bounded_lag == 0);

        // Skipping a cycle resets the observation window to 1 (not eligible).
        let skipped_cycle = start_cycle + u64::from(READER_OBSERVATION_CYCLES) + 1;
        member.observe(
            skipped_cycle,
            true,
            true,
            healthy,
            replay,
            tip,
            max_lag,
            holder_count,
        );
        prop_assert_eq!(member.tip_observation_cycles, 1);
        prop_assert!(!member.eligible(tip, max_lag));
        prop_assert_eq!(
            member.remaining_observation_cycles(),
            READER_OBSERVATION_CYCLES - 1
        );

        // Losing authentication resets the observation window to 0.
        member.observe(
            skipped_cycle + 1,
            false,
            true,
            healthy,
            replay,
            tip,
            max_lag,
            holder_count,
        );
        prop_assert_eq!(member.tip_observation_cycles, 0);
        prop_assert!(!member.eligible(tip, max_lag));
    }

    #[test]
    fn spill_pool_select_successor_respects_total_order_and_expiry_exclusion(
        specs in prop::collection::vec((any::<bool>(), any::<bool>(), 0u32..=5), 1..=5),
        prev_idx in 0usize..5,
        expired_cause in any::<bool>(),
    ) {
        let tip = 50u64;
        let max_lag = 5u64;
        let mut pool = SpillPool::default();
        let mut names = Vec::with_capacity(specs.len());
        for (i, (at_tip, healthy, load)) in specs.iter().enumerate() {
            let name = format!("node-{i}");
            let replay = if *at_tip { tip } else { tip - 2 };
            make_eligible_member(&mut pool, &name, replay, tip, max_lag, *healthy, *load);
            names.push(name);
        }
        let cause = if expired_cause {
            FailoverCause::HolderExpired
        } else {
            FailoverCause::Recovery
        };
        let previous = names.get(prev_idx % names.len()).map(String::as_str);

        let selected = pool.select_successor(tip, max_lag, previous, cause);

        let expected = specs
            .iter()
            .enumerate()
            .filter(|(i, _)| {
                cause != FailoverCause::HolderExpired
                    || Some(names[*i].as_str()) != previous
            })
            .min_by_key(|(i, (at_tip, healthy, load))| {
                (
                    !*at_tip,
                    !*healthy,
                    *load,
                    cause == FailoverCause::HolderExpired
                        || Some(names[*i].as_str()) != previous,
                    names[*i].as_str(),
                )
            })
            .map(|(i, _)| names[i].as_str());

        prop_assert_eq!(selected.map(|m| m.identity.as_str()), expected);
        if cause == FailoverCause::HolderExpired {
            prop_assert_ne!(selected.map(|m| m.identity.as_str()), previous);
        }
    }

    #[test]
    fn spill_pool_plan_and_execute_failover_enforces_fencing_and_terms(
        has_eligible in any::<bool>(),
        now_ms in 10_000u64..=100_000,
        term_ms in 1u64..=60_000,
        replayed_offset in 0u64..=4,
    ) {
        let tip = 100u64;
        let mut pool = SpillPool::default();
        if has_eligible {
            make_eligible_member(&mut pool, "node-next", tip, tip, 2, true, 0);
        }

        // Start from a standing native lease that expired before `now_ms`.
        let mut lease = WriteLease::bootstrap();
        lease
            .apply_revoke(DO_WRITE_LEASE_HOLDER, 1, "handoff", 1)
            .unwrap();
        lease
            .apply_grant("node-old", 2, Some(now_ms - 1), 2)
            .unwrap();

        // While still live, failover is refused.
        prop_assert_eq!(
            pool.plan_failover(&lease, now_ms - 2, tip, 2),
            Err(FailoverPlanError::TermStillLive)
        );

        let plan = pool.plan_failover(&lease, now_ms, tip, 2).unwrap();
        prop_assert!(plan.requires_revoke());
        prop_assert_eq!(plan.pre_grant_tip(), tip);
        let expected_successor = if has_eligible {
            "node-next"
        } else {
            DO_WRITE_LEASE_HOLDER
        };
        prop_assert_eq!(plan.successor(), Some(expected_successor));
        prop_assert_eq!(plan.grant_epoch(), Some(4));
        prop_assert_eq!(
            plan.actions(),
            &[
                LeaseAction::Revoke {
                    former_holder: "node-old".to_owned(),
                    epoch: 3,
                },
                LeaseAction::Grant {
                    holder: expected_successor.to_owned(),
                    epoch: 4,
                },
            ]
        );

        if has_eligible {
            // Native successor requires a non-zero term.
            prop_assert!(plan.execute(&lease, now_ms, 0).is_err());
        }

        let exec = plan.execute(&lease, now_ms, term_ms).unwrap();
        prop_assert_eq!(exec.successor(), expected_successor);
        prop_assert_eq!(exec.grant_epoch(), 4);
        prop_assert_eq!(exec.grant_position(), 4);
        prop_assert!(exec.intermediate_lease().holder.is_none());
        prop_assert_eq!(
            exec.resulting_lease().holder.as_deref(),
            Some(expected_successor)
        );
        prop_assert_eq!(
            exec.resume_ready(exec.grant_position().saturating_sub(2) + replayed_offset),
            exec.grant_position().saturating_sub(2) + replayed_offset >= exec.grant_position()
        );

        let expected_expiry = if has_eligible {
            Some(now_ms + term_ms)
        } else {
            None
        };
        prop_assert_eq!(
            exec.entries(),
            &[
                JournalEntry::LeaseRevoked {
                    former_holder: "node-old".to_owned(),
                    epoch: 3,
                    reason: FAILOVER_REVOKE_REASON.to_owned(),
                    position: 3,
                },
                JournalEntry::LeaseGranted {
                    holder: expected_successor.to_owned(),
                    epoch: 4,
                    expires_at_ms: expected_expiry,
                    position: 4,
                },
            ]
        );
    }
}

#[test]
fn world_audit_log_evicts_oldest_beyond_capacity() {
    let log = WorldAuditLog::new();
    let overflow = 37usize;
    for idx in 0..(MAX_RETAINED_AUDIT_RECORDS + overflow) {
        log.record(make_audit_record(
            u64::try_from(idx).unwrap(),
            "world-cap".to_owned(),
            "admin".to_owned(),
            "UpdateCaps".to_owned(),
            "accepted".to_owned(),
            format!("c:{idx}"),
            serde_json::json!({}),
        ));
    }
    assert_eq!(log.len(), MAX_RETAINED_AUDIT_RECORDS);
    let records = log.records();
    assert_eq!(
        records.first().unwrap().timestamp_ms,
        u64::try_from(overflow).unwrap()
    );
    assert_eq!(
        records.last().unwrap().timestamp_ms,
        u64::try_from(MAX_RETAINED_AUDIT_RECORDS + overflow - 1).unwrap()
    );
}
