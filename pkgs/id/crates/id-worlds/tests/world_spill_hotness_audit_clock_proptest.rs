//! Property-based tests for `world::spill_controller`, `world::spill_gate`,
//! `world::spill_pool`, `world::hotness`, `world::audit`, and `world::clock`
//! (Wave 5 #5 audit, Refs #20785).

#![allow(missing_docs)]

use std::collections::BTreeSet;

use id_worlds::world::hotness::{
    HotnessBand, HotnessSample, HotnessSignal, HotnessThresholds, evaluate,
};
use id_worlds::world::spill_pool::{FailoverCause, READER_OBSERVATION_CYCLES, SpillPool};
use id_worlds::world::{
    AuditRecord, Clock, ManualClock, WorldAuditLog, export_otlp_json, replay_grants,
};
use proptest::prelude::*;

fn make_audit_record(
    seq: u64,
    action: &str,
    outcome: &str,
    parameters: serde_json::Value,
) -> AuditRecord {
    AuditRecord {
        schema_version: 2,
        timestamp_ms: 1_700_000_000_000u64.saturating_add(seq),
        world_id: "world-prop".to_owned(),
        actor: "admin".to_owned(),
        action: action.to_owned(),
        parameters,
        outcome: outcome.to_owned(),
        target: "world-prop".to_owned(),
        correlation_id: format!("audit:{seq}"),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_manual_clock_advances_monotonically(
        epoch_ms in 0u64..10_000_000_000_000u64,
        steps in prop::collection::vec(0u64..60_000u64, 0..16),
    ) {
        let clock = ManualClock::new(epoch_ms);
        prop_assert_eq!(clock.now_ms(), epoch_ms);
        let mut prev_ms = clock.now_ms();
        let mut prev_inst = clock.now_instant();
        let mut expected_offset = 0u64;

        for step in steps {
            clock.advance(step);
            expected_offset = expected_offset.saturating_add(step);
            let now_ms = clock.now_ms();
            let now_inst = clock.now_instant();
            prop_assert_eq!(now_ms, epoch_ms.saturating_add(expected_offset));
            prop_assert!(now_ms >= prev_ms);
            prop_assert!(now_inst >= prev_inst);
            prev_ms = now_ms;
            prev_inst = now_inst;
        }
    }

    #[test]
    fn prop_spill_pool_observation_eligibility_and_successor_selection(
        journal_tip in 10u64..500u64,
        max_lag in 0u64..10u64,
        a_holders in 0u32..8u32,
        b_holders in 0u32..8u32,
    ) {
        let mut pool = SpillPool::default();
        pool.configure("node-a");
        pool.configure("node-b");
        prop_assert_eq!(pool.len(), 2);
        prop_assert!(!pool.is_empty());

        // Fewer than READER_OBSERVATION_CYCLES consecutive in-bound observations never qualify.
        for cycle in 1..u64::from(READER_OBSERVATION_CYCLES) {
            pool.observe(
                "node-a",
                cycle,
                true,
                true,
                true,
                journal_tip,
                journal_tip,
                max_lag,
                a_holders,
            );
            pool.observe(
                "node-b",
                cycle,
                true,
                true,
                true,
                journal_tip,
                journal_tip,
                max_lag,
                b_holders,
            );
        }
        prop_assert_eq!(pool.eligible_count(journal_tip, max_lag), 0);
        prop_assert!(
            pool.select_successor(journal_tip, max_lag, None, FailoverCause::HolderExpired)
                .is_none()
        );

        // Reaching READER_OBSERVATION_CYCLES qualifies both members.
        let final_cycle = u64::from(READER_OBSERVATION_CYCLES);
        pool.observe(
            "node-a",
            final_cycle,
            true,
            true,
            true,
            journal_tip,
            journal_tip,
            max_lag,
            a_holders,
        );
        pool.observe(
            "node-b",
            final_cycle,
            true,
            true,
            true,
            journal_tip,
            journal_tip,
            max_lag,
            b_holders,
        );
        prop_assert_eq!(pool.eligible_count(journal_tip, max_lag), 2);

        // HolderExpired must never re-select the expired previous holder.
        let picked = pool.select_successor(
            journal_tip,
            max_lag,
            Some("node-a"),
            FailoverCause::HolderExpired,
        );
        prop_assert_eq!(picked.map(|m| m.identity.as_str()), Some("node-b"));

        // An unauthenticated observation immediately resets eligibility for node-b.
        pool.observe(
            "node-b",
            final_cycle + 1,
            false,
            true,
            true,
            journal_tip,
            journal_tip,
            max_lag,
            b_holders,
        );
        prop_assert_eq!(pool.eligible_count(journal_tip, max_lag), 1);
    }

    #[test]
    fn prop_hotness_evaluate_respects_min_samples_and_latency_bands(
        latency_us in 0u64..100_000u64,
        sample_count in 0usize..6usize,
    ) {
        let thresholds = HotnessThresholds::default();
        let samples: Vec<HotnessSample> = (0..sample_count)
            .map(|idx| HotnessSample {
                at_ms: 1_000u64.saturating_add(u64::try_from(idx).unwrap_or(0).saturating_mul(1_000)),
                commands_total: 10,
                queue_depth: 0,
                command_p95_us: Some(latency_us),
                journal_p95_us: Some(0),
            })
            .collect();

        let report = evaluate(&samples, &thresholds);
        prop_assert_eq!(report.samples, sample_count);

        if sample_count < thresholds.min_samples {
            prop_assert_eq!(report.band, HotnessBand::Healthy);
            prop_assert!(report.fired.is_empty());
        } else if latency_us >= thresholds.command_latency_critical_us {
            prop_assert_eq!(report.band, HotnessBand::Critical);
            prop_assert!(report.fired.iter().any(|f| {
                f.signal == HotnessSignal::CommandLatency && f.band == HotnessBand::Critical
            }), "expected the asserted condition to hold");
        } else if latency_us >= thresholds.command_latency_warning_us {
            prop_assert_eq!(report.band, HotnessBand::Warning);
            prop_assert!(report.fired.iter().any(|f| {
                f.signal == HotnessSignal::CommandLatency && f.band == HotnessBand::Warning
            }), "expected the asserted condition to hold");
        } else {
            prop_assert_eq!(report.band, HotnessBand::Healthy);
        }
    }

    #[test]
    fn prop_audit_log_jsonl_otlp_and_replay_grants_ignores_refused(
        grant_caps in prop::collection::vec("[a-z]{2,8}", 1..5),
        refused_caps in prop::collection::vec("[a-z]{2,8}", 1..4),
    ) {
        let log = WorldAuditLog::new();
        prop_assert!(log.is_empty());

        let r1 = make_audit_record(
            1,
            "UpdateCaps",
            "accepted",
            serde_json::json!({"grant": grant_caps, "revoke": []}),
        );
        let r2 = make_audit_record(
            2,
            "UpdateCaps",
            "refused",
            serde_json::json!({"grant": refused_caps, "revoke": grant_caps}),
        );
        log.record(r1);
        log.record(r2);

        prop_assert_eq!(log.len(), 2);
        let records = log.records();
        prop_assert_eq!(records.len(), 2);
        prop_assert_eq!(log.to_jsonl().lines().count(), 2);

        let otlp = export_otlp_json(&records);
        prop_assert!(otlp.get("resourceLogs").is_some());

        let replayed = replay_grants(&records);
        let expected: BTreeSet<String> = grant_caps.into_iter().collect();
        prop_assert_eq!(replayed.granted, expected);
        prop_assert_eq!(replayed.ceiling, None);
    }
}
