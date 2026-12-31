//! Property-based tests for `id_worlds::host_drill_schedule` cadence, deduplication, and priority ordering.

use std::collections::BTreeSet;

use id_worlds::host_drill::{DrillOutcome, DrillRecord, DrillRecordKind};
use id_worlds::host_drill_schedule::{DrillCadence, DueReason, plan_drills};
use proptest::prelude::*;

fn make_record(world: &str, at_secs: u64, outcome: DrillOutcome) -> DrillRecord {
    DrillRecord {
        kind: DrillRecordKind::default(),
        tombstone: None,
        at_secs,
        world: world.to_string(),
        outcome,
        stage: "compare".to_string(),
        source: None,
        restored: None,
        journal_identical: outcome == DrillOutcome::Pass,
        mismatches: Vec::new(),
        export_entries: Some(1),
        error: if outcome == DrillOutcome::Fail {
            Some("injected failure".to_string())
        } else {
            None
        },
    }
}

fn arb_world_name() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "w-alpha".to_string(),
        "w-beta".to_string(),
        "w-gamma".to_string(),
        "w-delta".to_string(),
        "w-epsilon".to_string(),
        "w-zeta".to_string(),
    ])
}

proptest! {
    #[test]
    fn plan_drills_is_order_independent_and_deduplicates_worlds(
        worlds in prop::collection::vec(arb_world_name(), 0..12),
        now_secs in 1_000_u64..1_000_000,
        max_per_run in prop::option::of(0_usize..8),
    ) {
        let cadence = DrillCadence {
            max_per_run,
            ..DrillCadence::default()
        };
        let mut reversed = worlds.clone();
        reversed.reverse();

        let p1 = plan_drills(&[], &worlds, now_secs, &cadence);
        let p2 = plan_drills(&[], &reversed, now_secs, &cadence);
        prop_assert_eq!(p1.clone(), p2);

        let unique: BTreeSet<String> = worlds.into_iter().collect();
        prop_assert_eq!(p1.total_active_worlds() + p1.deleted.len(), unique.len());
        prop_assert_eq!(p1.due_count(), unique.len());
        prop_assert_eq!(p1.is_idle(), unique.is_empty());
        prop_assert_eq!(p1.alarm_count(), unique.len());
        prop_assert_eq!(p1.has_alarms(), !unique.is_empty());
        if let Some(cap) = max_per_run {
            prop_assert!(p1.run_now.len() <= cap);
        }
        if unique.is_empty() {
            prop_assert_eq!(p1.next_run_at_secs(), None);
        } else {
            prop_assert_eq!(p1.next_run_at_secs(), Some(now_secs));
        }
        for d in p1.run_now.iter().chain(&p1.deferred) {
            prop_assert_eq!(d.reason, DueReason::NeverDrilled);
            prop_assert!(d.alarm);
        }
    }

    #[test]
    fn cadence_pass_record_schedules_due_or_upcoming_at_pass_plus_interval(
        pass_at in 100_u64..500_000,
        elapsed in 0_u64..50_000,
        interval in 1_u64..40_000,
        alarm_max_age in 1_u64..60_000,
    ) {
        let now_secs = pass_at.saturating_add(elapsed);
        let cadence = DrillCadence {
            interval_secs: interval,
            retry_after_failure_secs: 600,
            alarm_max_age_secs: alarm_max_age,
            max_per_run: None,
        };
        let records = vec![make_record("w-one", pass_at, DrillOutcome::Pass)];
        let worlds = vec!["w-one".to_string()];
        let plan = plan_drills(&records, &worlds, now_secs, &cadence);

        let expected_due = pass_at.saturating_add(interval);
        prop_assert_eq!(plan.total_active_worlds(), 1);
        if expected_due <= now_secs {
            prop_assert_eq!(plan.run_now.len(), 1);
            prop_assert!(plan.upcoming.is_empty());
            prop_assert_eq!(plan.next_run_at_secs(), Some(now_secs));
            if let Some(d) = plan.run_now.first() {
                prop_assert_eq!(d.due_at_secs, expected_due);
                prop_assert_eq!(d.reason, DueReason::Cadence { last_pass_at_secs: pass_at });
            }
        } else {
            prop_assert!(plan.run_now.is_empty());
            prop_assert_eq!(plan.upcoming.len(), 1);
            prop_assert!(plan.is_idle());
            prop_assert_eq!(plan.next_run_at_secs(), Some(expected_due));
            if let Some(d) = plan.upcoming.first() {
                prop_assert_eq!(d.due_at_secs, expected_due);
                prop_assert_eq!(d.reason, DueReason::Cadence { last_pass_at_secs: pass_at });
            }
        }
    }

    #[test]
    fn retry_after_failure_takes_precedence_over_older_pass(
        pass_at in 100_u64..100_000,
        fail_delta in 1_u64..10_000,
        retry_secs in 60_u64..5_000,
        after_fail in 0_u64..10_000,
    ) {
        let fail_at = pass_at.saturating_add(fail_delta);
        let now_secs = fail_at.saturating_add(after_fail);
        let cadence = DrillCadence {
            interval_secs: 100_000,
            retry_after_failure_secs: retry_secs,
            alarm_max_age_secs: 200_000,
            max_per_run: None,
        };
        let records = vec![
            make_record("w-retry", pass_at, DrillOutcome::Pass),
            make_record("w-retry", fail_at, DrillOutcome::Fail),
        ];
        let plan = plan_drills(&records, &["w-retry".to_string()], now_secs, &cadence);
        let expected_due = fail_at.saturating_add(retry_secs);
        let scheduled = plan.run_now.first().or_else(|| plan.upcoming.first());
        prop_assert!(scheduled.is_some());
        if let Some(d) = scheduled {
            prop_assert_eq!(d.due_at_secs, expected_due);
            prop_assert_eq!(d.reason, DueReason::RetryAfterFailure { failed_at_secs: fail_at });
        }
    }

    #[test]
    fn due_ordering_puts_alarming_worlds_before_non_alarming_worlds(
        now_secs in 100_000_u64..500_000,
    ) {
        let cadence = DrillCadence {
            interval_secs: 1_000,
            retry_after_failure_secs: 500,
            alarm_max_age_secs: 5_000,
            max_per_run: Some(1),
        };
        // "a-fresh" passed 2_000s ago: due by cadence (1_000s) but NOT alarming (< 5_000s).
        // "z-alarm" was never drilled: due AND alarming.
        let records = vec![make_record("a-fresh", now_secs - 2_000, DrillOutcome::Pass)];
        let worlds = vec!["a-fresh".to_string(), "z-alarm".to_string()];
        let plan = plan_drills(&records, &worlds, now_secs, &cadence);

        prop_assert_eq!(plan.run_now.len(), 1);
        prop_assert_eq!(plan.deferred.len(), 1);
        if let Some(first) = plan.run_now.first() {
            prop_assert_eq!(first.world.as_str(), "z-alarm");
            prop_assert!(first.alarm);
        }
        if let Some(second) = plan.deferred.first() {
            prop_assert_eq!(second.world.as_str(), "a-fresh");
            prop_assert!(!second.alarm);
        }
    }
}
