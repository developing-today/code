//! Edge-case property-based tests for `id_worlds::host_drill_schedule`.
//!
//! Exercises input-order and duplicate independence, `max_per_run = Some(0)`
//! and capping partitions, `u64::MAX` saturation safety, same-second pass/fail
//! tiebreaks, tombstone dominance over all other records, and tagged JSON
//! serialization invariants.

use std::collections::BTreeSet;

use id_worlds::host_drill::{DeletionTombstone, DrillOutcome, DrillRecord, DrillRecordKind};
use id_worlds::host_drill_schedule::{DrillCadence, DueReason, plan_drills};
use proptest::prelude::*;
use serde_json::Value;

fn make_record(world: &str, at_secs: u64, outcome: DrillOutcome) -> DrillRecord {
    DrillRecord {
        kind: DrillRecordKind::Drill,
        tombstone: None,
        at_secs,
        world: world.to_owned(),
        outcome,
        stage: "compare".to_owned(),
        source: None,
        restored: None,
        journal_identical: outcome == DrillOutcome::Pass,
        mismatches: Vec::new(),
        export_entries: None,
        error: None,
    }
}

fn make_tombstone(world: &str, at_secs: u64) -> DrillRecord {
    DrillRecord {
        kind: DrillRecordKind::Tombstone,
        tombstone: Some(DeletionTombstone {
            journal_head: 1,
            journal_digest: "00".repeat(32),
        }),
        ..make_record(world, at_secs, DrillOutcome::Pass)
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_plan_drills_order_and_duplicate_independence(
        world_names in proptest::collection::vec("[a-z][a-z0-9-]{0,10}", 0..=20),
        now_secs in 10_000u64..=2_000_000_000u64,
        max_per_run in proptest::option::of(0usize..=10usize),
    ) {
        let cadence = DrillCadence {
            max_per_run,
            ..DrillCadence::default()
        };
        let mut records = Vec::new();
        for (idx, w) in world_names.iter().enumerate() {
            let offset = u64::try_from(idx).unwrap_or(0).saturating_mul(50_000);
            let outcome = if idx % 2 == 0 {
                DrillOutcome::Pass
            } else {
                DrillOutcome::Fail
            };
            records.push(make_record(w, now_secs.saturating_sub(offset), outcome));
        }

        let plan_a = plan_drills(&records, &world_names, now_secs, &cadence);

        let mut rev_worlds = world_names.clone();
        rev_worlds.reverse();
        rev_worlds.extend(world_names.iter().cloned());
        let plan_b = plan_drills(&records, &rev_worlds, now_secs, &cadence);

        prop_assert_eq!(&plan_a, &plan_b);

        let distinct: BTreeSet<&String> = world_names.iter().collect();
        prop_assert_eq!(
            plan_a.total_active_worlds().saturating_add(plan_a.deleted.len()),
            distinct.len()
        );
    }

    #[test]
    fn prop_plan_drills_max_per_run_zero_and_capping_invariants(
        count in 1usize..=16usize,
        cap in 0usize..=16usize,
        now_secs in 1_000_000u64..=1_900_000_000u64,
    ) {
        let worlds: Vec<String> = (0..count).map(|i| format!("w-{i:02}")).collect();
        let mut records = Vec::new();
        for (i, w) in worlds.iter().enumerate() {
            let days = u64::try_from(i).unwrap_or(0).saturating_add(4);
            records.push(make_record(
                w,
                now_secs.saturating_sub(days.saturating_mul(86_400)),
                DrillOutcome::Pass,
            ));
        }

        let zero_cadence = DrillCadence {
            max_per_run: Some(0),
            ..DrillCadence::default()
        };
        let zero_plan = plan_drills(&records, &worlds, now_secs, &zero_cadence);
        prop_assert!(zero_plan.run_now.is_empty());
        prop_assert_eq!(zero_plan.due_count(), zero_plan.deferred.len());
        prop_assert_eq!(zero_plan.is_idle(), zero_plan.deferred.is_empty());
        if zero_plan.due_count() > 0 {
            prop_assert_eq!(zero_plan.next_run_at_secs(), Some(now_secs));
        }

        let capped_cadence = DrillCadence {
            max_per_run: Some(cap),
            ..DrillCadence::default()
        };
        let capped_plan = plan_drills(&records, &worlds, now_secs, &capped_cadence);
        prop_assert!(capped_plan.run_now.len() <= cap);
        prop_assert_eq!(
            capped_plan.due_count(),
            capped_plan.run_now.len().saturating_add(capped_plan.deferred.len())
        );

        let any_deferred_alarm = capped_plan.deferred.iter().any(|d| d.alarm);
        if any_deferred_alarm {
            prop_assert!(capped_plan.run_now.iter().all(|d| d.alarm));
        }
    }

    #[test]
    fn prop_plan_drills_u64_max_saturation_no_overflow(
        near_max_offset in 0u64..=10_000u64,
        interval in (u64::MAX - 10_000)..=u64::MAX,
        retry in (u64::MAX - 10_000)..=u64::MAX,
        alarm_age in 1u64..=1_000_000u64,
    ) {
        let now_secs = u64::MAX.saturating_sub(near_max_offset);
        let pass_at = now_secs.saturating_sub(10);
        let fail_at = now_secs.saturating_sub(5);
        let records = [
            make_record("pass-w", pass_at, DrillOutcome::Pass),
            make_record("fail-w", fail_at, DrillOutcome::Fail),
        ];
        let worlds = vec!["pass-w".to_owned(), "fail-w".to_owned(), "new-w".to_owned()];
        let cadence = DrillCadence {
            interval_secs: interval,
            retry_after_failure_secs: retry,
            alarm_max_age_secs: alarm_age,
            max_per_run: None,
        };
        let plan = plan_drills(&records, &worlds, now_secs, &cadence);
        prop_assert_eq!(plan.total_active_worlds(), 3);
        for d in plan.run_now.iter().chain(&plan.deferred).chain(&plan.upcoming) {
            match d.reason {
                DueReason::Cadence { last_pass_at_secs } => {
                    prop_assert!(d.due_at_secs >= last_pass_at_secs);
                }
                DueReason::RetryAfterFailure { failed_at_secs } => {
                    prop_assert!(d.due_at_secs >= failed_at_secs);
                }
                DueReason::NeverDrilled => {
                    prop_assert_eq!(d.due_at_secs, now_secs);
                }
            }
        }
    }

    #[test]
    fn prop_plan_drills_same_second_pass_and_fail_consistent(
        now_secs in 100_000u64..=2_000_000_000u64,
        ago in 0u64..=50_000u64,
    ) {
        let ts = now_secs.saturating_sub(ago);
        let records = [
            make_record("tie-world", ts, DrillOutcome::Pass),
            make_record("tie-world", ts, DrillOutcome::Fail),
        ];
        let plan = plan_drills(
            &records,
            &["tie-world".to_owned()],
            now_secs,
            &DrillCadence::default(),
        );
        prop_assert_eq!(plan.total_active_worlds(), 1);
        prop_assert_eq!(plan.has_alarms(), plan.alarm_count() > 0);
        prop_assert!(plan.alarm_count() <= 1);
    }

    #[test]
    fn prop_plan_drills_tombstone_dominates_all_records(
        now_secs in 100_000u64..=2_000_000_000u64,
        tomb_at in 0u64..=2_000_000_000u64,
        pass_at in 0u64..=2_000_000_000u64,
        fail_at in 0u64..=2_000_000_000u64,
    ) {
        let records = [
            make_record("gone", pass_at, DrillOutcome::Pass),
            make_record("gone", fail_at, DrillOutcome::Fail),
            make_tombstone("gone", tomb_at),
        ];
        let plan = plan_drills(
            &records,
            &["gone".to_owned(), "alive".to_owned()],
            now_secs,
            &DrillCadence::default(),
        );
        prop_assert_eq!(plan.deleted, vec!["gone".to_owned()]);
        prop_assert!(plan
            .run_now
            .iter()
            .chain(&plan.deferred)
            .chain(&plan.upcoming)
            .all(|d| d.world != "gone"));
    }

    #[test]
    fn prop_plan_drills_json_serialization_shape(
        now_secs in 100_000u64..=2_000_000_000u64,
        count in 0usize..=10usize,
    ) {
        let worlds: Vec<String> = (0..count).map(|i| format!("s-{i}")).collect();
        let records: Vec<DrillRecord> = worlds
            .iter()
            .enumerate()
            .filter_map(|(i, w)| match i % 3 {
                0 => None,
                1 => Some(make_record(w, now_secs.saturating_sub(1_000), DrillOutcome::Pass)),
                _ => Some(make_record(w, now_secs.saturating_sub(10_000), DrillOutcome::Fail)),
            })
            .collect();
        let plan = plan_drills(&records, &worlds, now_secs, &DrillCadence::default());
        let Ok(val) = serde_json::to_value(&plan) else {
            prop_assert!(false, "DrillPlan serialization failed");
            unreachable!();
        };
        prop_assert_eq!(val["now_secs"].as_u64(), Some(now_secs));
        for key in ["run_now", "deferred", "upcoming"] {
            let Some(arr) = val[key].as_array() else {
                prop_assert!(false, "expected array for {key}");
                unreachable!();
            };
            for item in arr {
                let tag = item["reason"]["reason"].as_str();
                prop_assert!(matches!(
                    tag,
                    Some("never_drilled" | "retry_after_failure" | "cadence")
                ));
            }
        }
        let _ = Value::Null;
    }
}
