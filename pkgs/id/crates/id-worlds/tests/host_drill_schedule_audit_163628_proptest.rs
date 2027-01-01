//! Property-based and boundary integration tests for `id_worlds::host_drill_schedule`.
//!
//! Exercises `DrillPlan` summary algebra, `max_per_run` prefix-split invariants,
//! record-order permutation invariance, JSON tagged-reason serialization, zero-cap
//! deferral behavior, and same-second pass/fail tie-breaking.

use id_worlds::host_drill::{
    DEFAULT_DRILL_MAX_AGE_SECS, DeletionTombstone, DrillOutcome, DrillRecord, DrillRecordKind,
};
use id_worlds::host_drill_schedule::{DrillCadence, DueReason, ScheduledDrill, plan_drills};
use proptest::prelude::*;
use serde_json::Value;

fn world_name_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::from("alpha")),
        Just(String::from("beta")),
        Just(String::from("gamma")),
        Just(String::from("delta")),
        Just(String::from("epsilon")),
    ]
}

fn make_record(world: String, at_secs: u64, kind_tag: u8) -> DrillRecord {
    match kind_tag % 3 {
        0 => DrillRecord {
            kind: DrillRecordKind::Drill,
            tombstone: None,
            at_secs,
            world,
            outcome: DrillOutcome::Pass,
            stage: String::from("compare"),
            source: None,
            restored: None,
            journal_identical: true,
            mismatches: Vec::new(),
            export_entries: None,
            error: None,
        },
        1 => DrillRecord {
            kind: DrillRecordKind::Drill,
            tombstone: None,
            at_secs,
            world,
            outcome: DrillOutcome::Fail,
            stage: String::from("compare"),
            source: None,
            restored: None,
            journal_identical: false,
            mismatches: Vec::new(),
            export_entries: None,
            error: Some(String::from("simulated failure")),
        },
        _ => DrillRecord {
            kind: DrillRecordKind::Tombstone,
            tombstone: Some(DeletionTombstone {
                journal_head: 1,
                journal_digest: "00".repeat(32),
            }),
            at_secs,
            world,
            outcome: DrillOutcome::Pass,
            stage: String::from("tombstone"),
            source: None,
            restored: None,
            journal_identical: true,
            mismatches: Vec::new(),
            export_entries: None,
            error: None,
        },
    }
}

fn record_strategy() -> impl Strategy<Value = DrillRecord> {
    (world_name_strategy(), any::<u64>(), 0u8..3u8)
        .prop_map(|(world, at_secs, kind_tag)| make_record(world, at_secs, kind_tag))
}

fn cadence_strategy() -> impl Strategy<Value = DrillCadence> {
    (
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        prop::option::of(0usize..8usize),
    )
        .prop_map(
            |(interval_secs, retry_after_failure_secs, alarm_max_age_secs, max_per_run)| {
                DrillCadence {
                    interval_secs,
                    retry_after_failure_secs,
                    alarm_max_age_secs,
                    max_per_run,
                }
            },
        )
}

fn check_reason_json(drill: &ScheduledDrill, item: &Value) -> Result<(), String> {
    let reason_obj = item
        .get("reason")
        .and_then(Value::as_object)
        .ok_or_else(|| String::from("ScheduledDrill JSON missing reason object"))?;
    let tag = reason_obj
        .get("reason")
        .and_then(Value::as_str)
        .ok_or_else(|| String::from("DueReason JSON missing reason tag"))?;
    match drill.reason {
        DueReason::NeverDrilled => {
            if tag != "never_drilled" {
                return Err(format!("expected never_drilled tag, got {tag}"));
            }
        }
        DueReason::RetryAfterFailure { failed_at_secs } => {
            if tag != "retry_after_failure" {
                return Err(format!("expected retry_after_failure tag, got {tag}"));
            }
            if reason_obj.get("failed_at_secs").and_then(Value::as_u64) != Some(failed_at_secs) {
                return Err(String::from(
                    "failed_at_secs mismatch in serialized DueReason",
                ));
            }
        }
        DueReason::Cadence { last_pass_at_secs } => {
            if tag != "cadence" {
                return Err(format!("expected cadence tag, got {tag}"));
            }
            if reason_obj.get("last_pass_at_secs").and_then(Value::as_u64)
                != Some(last_pass_at_secs)
            {
                return Err(String::from(
                    "last_pass_at_secs mismatch in serialized DueReason",
                ));
            }
        }
    }
    Ok(())
}

proptest! {
    #[test]
    fn prop_drill_plan_summary_algebra_and_alarm_consistency(
        records in prop::collection::vec(record_strategy(), 0..24),
        worlds in prop::collection::vec(world_name_strategy(), 0..16),
        now_secs in any::<u64>(),
        cadence in cadence_strategy(),
    ) {
        let plan = plan_drills(&records, &worlds, now_secs, &cadence);

        let expected_due = plan.run_now.len().saturating_add(plan.deferred.len());
        let expected_active = expected_due.saturating_add(plan.upcoming.len());
        let expected_alarms = plan
            .run_now
            .iter()
            .chain(&plan.deferred)
            .chain(&plan.upcoming)
            .filter(|d| d.alarm)
            .count();

        prop_assert_eq!(plan.due_count(), expected_due);
        prop_assert_eq!(plan.total_active_worlds(), expected_active);
        prop_assert_eq!(plan.is_idle(), expected_due == 0);
        prop_assert_eq!(plan.alarm_count(), expected_alarms);
        prop_assert_eq!(plan.has_alarms(), expected_alarms > 0);
        prop_assert!(plan.alarm_count() <= plan.total_active_worlds());

        if plan.is_idle() {
            prop_assert_eq!(
                plan.next_run_at_secs(),
                plan.upcoming.first().map(|d| d.due_at_secs)
            );
        } else {
            prop_assert_eq!(plan.next_run_at_secs(), Some(now_secs));
        }
    }

    #[test]
    fn prop_max_per_run_splits_due_queue_without_altering_priority_or_metadata(
        records in prop::collection::vec(record_strategy(), 0..24),
        worlds in prop::collection::vec(world_name_strategy(), 0..16),
        now_secs in any::<u64>(),
        interval_secs in any::<u64>(),
        retry_after_failure_secs in any::<u64>(),
        alarm_max_age_secs in any::<u64>(),
        cap in 0usize..10usize,
    ) {
        let uncapped_cadence = DrillCadence {
            interval_secs,
            retry_after_failure_secs,
            alarm_max_age_secs,
            max_per_run: None,
        };
        let capped_cadence = DrillCadence {
            max_per_run: Some(cap),
            ..uncapped_cadence
        };

        let uncapped = plan_drills(&records, &worlds, now_secs, &uncapped_cadence);
        let capped = plan_drills(&records, &worlds, now_secs, &capped_cadence);

        prop_assert!(uncapped.deferred.is_empty());
        prop_assert_eq!(&capped.upcoming, &uncapped.upcoming);
        prop_assert_eq!(&capped.deleted, &uncapped.deleted);
        prop_assert_eq!(capped.due_count(), uncapped.due_count());
        prop_assert_eq!(capped.total_active_worlds(), uncapped.total_active_worlds());
        prop_assert_eq!(capped.alarm_count(), uncapped.alarm_count());
        prop_assert_eq!(capped.is_idle(), uncapped.is_idle());
        prop_assert_eq!(capped.next_run_at_secs(), uncapped.next_run_at_secs());

        let mut recombined: Vec<ScheduledDrill> = Vec::with_capacity(capped.due_count());
        recombined.extend(capped.run_now.iter().cloned());
        recombined.extend(capped.deferred.iter().cloned());
        prop_assert_eq!(recombined, uncapped.run_now);
    }

    #[test]
    fn prop_record_slice_order_invariance_for_distinct_timestamps(
        entries in prop::collection::vec((world_name_strategy(), 0u8..3u8, 1u64..1000u64), 0..20),
        worlds in prop::collection::vec(world_name_strategy(), 0..12),
        base_ts in 0u64..10_000_000u64,
        now_secs in 0u64..20_000_000u64,
        cadence in cadence_strategy(),
    ) {
        let mut ts = base_ts;
        let mut records = Vec::with_capacity(entries.len());
        for (world, kind_tag, step) in entries {
            ts = ts.saturating_add(step);
            records.push(make_record(world, ts, kind_tag));
        }

        let mut reversed = records.clone();
        reversed.reverse();

        let forward_plan = plan_drills(&records, &worlds, now_secs, &cadence);
        let reverse_plan = plan_drills(&reversed, &worlds, now_secs, &cadence);
        prop_assert_eq!(forward_plan, reverse_plan);
    }

    #[test]
    fn prop_plan_and_cadence_json_serialization_preserves_reason_tags_and_counts(
        records in prop::collection::vec(record_strategy(), 0..16),
        worlds in prop::collection::vec(world_name_strategy(), 0..10),
        now_secs in any::<u64>(),
        cadence in cadence_strategy(),
    ) {
        let plan = plan_drills(&records, &worlds, now_secs, &cadence);

        let Ok(plan_val) = serde_json::to_value(&plan) else {
            return Err(TestCaseError::fail("DrillPlan serialization failed"));
        };
        let Ok(cadence_val) = serde_json::to_value(cadence) else {
            return Err(TestCaseError::fail("DrillCadence serialization failed"));
        };

        prop_assert_eq!(
            cadence_val.get("interval_secs").and_then(Value::as_u64),
            Some(cadence.interval_secs)
        );
        prop_assert_eq!(
            cadence_val.get("retry_after_failure_secs").and_then(Value::as_u64),
            Some(cadence.retry_after_failure_secs)
        );
        prop_assert_eq!(
            cadence_val.get("alarm_max_age_secs").and_then(Value::as_u64),
            Some(cadence.alarm_max_age_secs)
        );
        prop_assert_eq!(plan_val.get("now_secs").and_then(Value::as_u64), Some(now_secs));

        for (field, slice) in [
            ("run_now", plan.run_now.as_slice()),
            ("deferred", plan.deferred.as_slice()),
            ("upcoming", plan.upcoming.as_slice()),
        ] {
            let Some(arr) = plan_val.get(field).and_then(Value::as_array) else {
                return Err(TestCaseError::fail("DrillPlan JSON field missing array"));
            };
            prop_assert_eq!(arr.len(), slice.len());
            for (drill, item) in slice.iter().zip(arr.iter()) {
                if let Err(msg) = check_reason_json(drill, item) {
                    return Err(TestCaseError::fail(msg));
                }
            }
        }

        let Some(deleted_arr) = plan_val.get("deleted").and_then(Value::as_array) else {
            return Err(TestCaseError::fail("DrillPlan JSON missing deleted array"));
        };
        prop_assert_eq!(deleted_arr.len(), plan.deleted.len());
    }
}

#[test]
fn zero_cap_defers_all_due_worlds_and_reports_immediate_next_run() -> Result<(), String> {
    let now: u64 = 1_800_000_000;
    let day: u64 = 24 * 3_600;
    let records = [
        make_record(String::from("stale"), now - 9 * day, 0),
        make_record(String::from("due"), now - 4 * day, 0),
        make_record(String::from("fresh"), now - day, 0),
        make_record(String::from("gone"), now - day, 2),
    ];
    let worlds = vec![
        String::from("never"),
        String::from("stale"),
        String::from("due"),
        String::from("fresh"),
        String::from("gone"),
    ];
    let cadence = DrillCadence {
        max_per_run: Some(0),
        ..DrillCadence::default()
    };

    let plan = plan_drills(&records, &worlds, now, &cadence);
    if !plan.run_now.is_empty() {
        return Err(String::from("max_per_run=Some(0) must leave run_now empty"));
    }
    if plan.deferred.len() != 3 || plan.due_count() != 3 || plan.is_idle() {
        return Err(String::from(
            "expected 3 deferred due worlds and non-idle plan",
        ));
    }
    if plan.next_run_at_secs() != Some(now) {
        return Err(String::from(
            "non-idle zero-cap plan must report next_run_at_secs() == Some(now)",
        ));
    }
    if plan.upcoming.len() != 1 || plan.deleted != vec![String::from("gone")] {
        return Err(String::from("unexpected upcoming or deleted partition"));
    }
    if plan.alarm_count() != 2 || !plan.has_alarms() {
        return Err(format!(
            "expected 2 alarms (never + stale), got {}",
            plan.alarm_count()
        ));
    }
    Ok(())
}

#[test]
fn same_second_pass_and_fail_tie_breaks_toward_cadence_and_tombstone_overrides_all()
-> Result<(), String> {
    let default_cadence = DrillCadence::default();
    if default_cadence.interval_secs != DEFAULT_DRILL_MAX_AGE_SECS / 2
        || default_cadence.retry_after_failure_secs != 3_600
        || default_cadence.alarm_max_age_secs != DEFAULT_DRILL_MAX_AGE_SECS
        || default_cadence.max_per_run.is_some()
    {
        return Err(String::from(
            "DrillCadence::default() diverged from documented defaults",
        ));
    }

    let now: u64 = 1_800_000_000;
    let at: u64 = now - 7_200;
    let pass_rec = make_record(String::from("tie"), at, 0);
    let fail_rec = make_record(String::from("tie"), at, 1);

    for ordered in [[pass_rec.clone(), fail_rec.clone()], [fail_rec, pass_rec]] {
        let plan = plan_drills(&ordered, &[String::from("tie")], now, &default_cadence);
        if !plan.run_now.is_empty() || plan.upcoming.len() != 1 {
            return Err(String::from(
                "same-second pass/fail should resolve to upcoming Cadence",
            ));
        }
        if plan.upcoming[0].reason
            != (DueReason::Cadence {
                last_pass_at_secs: at,
            })
        {
            return Err(String::from("same-second pass/fail did not favor Cadence"));
        }
    }

    let tombstoned_records = [
        make_record(String::from("gone"), now - 10_000, 2),
        make_record(String::from("gone"), now - 5_000, 0),
        make_record(String::from("gone"), now - 1_000, 1),
    ];
    let tombstoned_plan = plan_drills(
        &tombstoned_records,
        &[String::from("gone")],
        now,
        &default_cadence,
    );
    if tombstoned_plan.deleted != vec![String::from("gone")]
        || tombstoned_plan.total_active_worlds() != 0
        || tombstoned_plan.next_run_at_secs().is_some()
    {
        return Err(String::from(
            "tombstone must suppress scheduling despite other records",
        ));
    }
    Ok(())
}
