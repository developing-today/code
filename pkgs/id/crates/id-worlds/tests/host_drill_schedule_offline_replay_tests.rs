//! Offline-replay verification tests for [`id_worlds::host_drill_schedule`]
//! (Refs #22982, #13744).
//!
//! These tests exercise pure replay determinism, timestamp-boundary edges,
//! saturating arithmetic, priority-queue tie-breaking, and adversarial
//! clock-skew / same-second record ordering without spawning a host or
//! touching disk.

use id_worlds::host_drill::{
    DEFAULT_DRILL_MAX_AGE_SECS, DeletionTombstone, DrillOutcome, DrillRecord, DrillRecordKind,
};
use id_worlds::host_drill_schedule::{DrillCadence, DueReason, plan_drills};

const NOW: u64 = 1_800_000_000;
const HOUR: u64 = 3_600;
const DAY: u64 = 24 * HOUR;

fn drill_at(world: &str, at_secs: u64, outcome: DrillOutcome) -> DrillRecord {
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

fn tombstone_at(world: &str, at_secs: u64) -> DrillRecord {
    DrillRecord {
        kind: DrillRecordKind::Tombstone,
        tombstone: Some(DeletionTombstone {
            journal_head: 42,
            journal_digest: "deadbeef".to_owned(),
        }),
        at_secs,
        world: world.to_owned(),
        outcome: DrillOutcome::Pass,
        stage: "delete".to_owned(),
        source: None,
        restored: None,
        journal_identical: true,
        mismatches: Vec::new(),
        export_entries: None,
        error: None,
    }
}

#[test]
fn replay_is_invariant_to_world_duplicates_and_record_permutations() {
    let cadence = DrillCadence {
        interval_secs: 2 * DAY,
        retry_after_failure_secs: HOUR,
        alarm_max_age_secs: 4 * DAY,
        max_per_run: Some(2),
    };

    let records_a = vec![
        drill_at("alpha", NOW - 5 * DAY, DrillOutcome::Pass),
        drill_at("beta", NOW - 3 * DAY, DrillOutcome::Pass),
        drill_at("beta", NOW - 2 * HOUR, DrillOutcome::Fail),
        drill_at("gamma", NOW - DAY, DrillOutcome::Pass),
        tombstone_at("gone", NOW - HOUR),
    ];
    let mut records_b = records_a.clone();
    records_b.reverse();

    let worlds_a = vec![
        "gamma".to_owned(),
        "alpha".to_owned(),
        "beta".to_owned(),
        "alpha".to_owned(),
        "gone".to_owned(),
        "gone".to_owned(),
    ];
    let worlds_b = vec![
        "gone".to_owned(),
        "beta".to_owned(),
        "gamma".to_owned(),
        "alpha".to_owned(),
    ];

    let plan_a = plan_drills(&records_a, &worlds_a, NOW, &cadence);
    let plan_b = plan_drills(&records_b, &worlds_b, NOW, &cadence);

    assert_eq!(plan_a, plan_b);
    assert_eq!(plan_a.deleted, vec!["gone".to_owned()]);
    assert_eq!(plan_a.total_active_worlds(), 3);
}

#[test]
fn exact_due_and_alarm_boundaries_are_deterministic() {
    let cadence = DrillCadence {
        interval_secs: 2 * DAY,
        retry_after_failure_secs: HOUR,
        alarm_max_age_secs: 4 * DAY,
        max_per_run: None,
    };

    let records = vec![
        // Exact due boundary: last_pass + interval == NOW -> due now, not alarming.
        drill_at("due-exact", NOW - 2 * DAY, DrillOutcome::Pass),
        // One second before due: last_pass + interval == NOW + 1 -> upcoming.
        drill_at("upcoming-by-1s", NOW - 2 * DAY + 1, DrillOutcome::Pass),
        // Exact alarm freshness boundary: NOW - last_pass == alarm_max_age_secs -> fresh (no alarm).
        drill_at("fresh-exact", NOW - 4 * DAY, DrillOutcome::Pass),
        // One second past alarm boundary: NOW - last_pass == alarm_max_age_secs + 1 -> alarming.
        drill_at("alarm-by-1s", NOW - 4 * DAY - 1, DrillOutcome::Pass),
    ];
    let worlds = vec![
        "due-exact".to_owned(),
        "upcoming-by-1s".to_owned(),
        "fresh-exact".to_owned(),
        "alarm-by-1s".to_owned(),
    ];

    let plan = plan_drills(&records, &worlds, NOW, &cadence);

    let run_names: Vec<&str> = plan.run_now.iter().map(|d| d.world.as_str()).collect();
    assert_eq!(run_names, vec!["alarm-by-1s", "fresh-exact", "due-exact"]);
    assert!(plan.run_now[0].alarm);
    assert!(!plan.run_now[1].alarm);
    assert!(!plan.run_now[2].alarm);

    assert_eq!(plan.upcoming.len(), 1);
    assert_eq!(plan.upcoming[0].world, "upcoming-by-1s");
    assert_eq!(plan.upcoming[0].due_at_secs, NOW + 1);
    assert!(!plan.upcoming[0].alarm);
}

#[test]
fn same_second_pass_and_fail_tie_break_locks_current_cadence_precedence() {
    let cadence = DrillCadence {
        interval_secs: 3 * DAY,
        retry_after_failure_secs: HOUR,
        alarm_max_age_secs: 7 * DAY,
        max_per_run: None,
    };

    // Both records share the exact same 1-second timestamp; Fail is appended after Pass.
    // Because schedule_one checks `attempt > pass` strictly, same-second Fail does not
    // trigger RetryAfterFailure and falls back to Cadence.
    let same_ts = NOW - 2 * HOUR;
    let records = vec![
        drill_at("tie-world", same_ts, DrillOutcome::Pass),
        drill_at("tie-world", same_ts, DrillOutcome::Fail),
    ];
    let worlds = vec!["tie-world".to_owned()];

    let plan = plan_drills(&records, &worlds, NOW, &cadence);

    assert!(plan.run_now.is_empty());
    assert_eq!(plan.upcoming.len(), 1);
    assert_eq!(
        plan.upcoming[0].reason,
        DueReason::Cadence {
            last_pass_at_secs: same_ts,
        }
    );
    assert_eq!(plan.upcoming[0].due_at_secs, same_ts + 3 * DAY);
}

#[test]
fn max_per_run_zero_defers_all_due_worlds_while_keeping_next_run_now() {
    let cadence = DrillCadence {
        max_per_run: Some(0),
        ..DrillCadence::default()
    };
    let worlds = vec!["w1".to_owned(), "w2".to_owned()];

    let plan = plan_drills(&[], &worlds, NOW, &cadence);

    assert!(plan.run_now.is_empty());
    assert_eq!(plan.deferred.len(), 2);
    assert_eq!(plan.due_count(), 2);
    assert!(!plan.is_idle());
    assert_eq!(plan.next_run_at_secs(), Some(NOW));
}

#[test]
fn future_dated_drills_are_ignored_while_future_tombstones_remain_authoritative() {
    let cadence = DrillCadence {
        interval_secs: 2 * DAY,
        retry_after_failure_secs: HOUR,
        alarm_max_age_secs: 4 * DAY,
        max_per_run: None,
    };

    let records = vec![
        // A future Pass cannot silence a never-drilled alarm.
        drill_at("future-pass", NOW + 1, DrillOutcome::Pass),
        drill_at("future-pass", u64::MAX, DrillOutcome::Pass),
        // A future Fail cannot override a valid past Pass into RetryAfterFailure.
        drill_at("future-fail", NOW - DAY, DrillOutcome::Pass),
        drill_at("future-fail", NOW + 10, DrillOutcome::Fail),
        // A future-dated tombstone remains authoritative and suppresses scheduling.
        tombstone_at("future-tomb", NOW + 1),
    ];
    let worlds = vec![
        "future-pass".to_owned(),
        "future-fail".to_owned(),
        "future-tomb".to_owned(),
    ];

    let plan = plan_drills(&records, &worlds, NOW, &cadence);

    assert_eq!(plan.deleted, vec!["future-tomb".to_owned()]);
    assert_eq!(plan.run_now.len(), 1);
    assert_eq!(plan.run_now[0].world, "future-pass");
    assert_eq!(plan.run_now[0].reason, DueReason::NeverDrilled);
    assert!(plan.run_now[0].alarm);

    assert_eq!(plan.upcoming.len(), 1);
    assert_eq!(plan.upcoming[0].world, "future-fail");
    assert_eq!(
        plan.upcoming[0].reason,
        DueReason::Cadence {
            last_pass_at_secs: NOW - DAY,
        }
    );
    assert!(!plan.upcoming[0].alarm);
}

#[test]
fn priority_ordering_and_cap_preserve_alarm_overdue_name_tie_breaks() {
    let cadence = DrillCadence {
        interval_secs: 2 * DAY,
        retry_after_failure_secs: HOUR,
        alarm_max_age_secs: 4 * DAY,
        max_per_run: Some(2),
    };

    let records = vec![
        // Alarming, oldest due_at (NOW - 3*DAY)
        drill_at("z-alarm-oldest", NOW - 5 * DAY, DrillOutcome::Pass),
        // Alarming, tied due_at (NOW) -> tie-break by name: a-never before b-never
        // (b-never and a-never have no records)
        // Non-alarming, overdue (NOW - DAY)
        drill_at("a-non-alarm", NOW - 3 * DAY, DrillOutcome::Pass),
    ];
    let worlds = vec![
        "a-non-alarm".to_owned(),
        "b-never".to_owned(),
        "a-never".to_owned(),
        "z-alarm-oldest".to_owned(),
    ];

    let plan = plan_drills(&records, &worlds, NOW, &cadence);

    let run_names: Vec<&str> = plan.run_now.iter().map(|d| d.world.as_str()).collect();
    let deferred_names: Vec<&str> = plan.deferred.iter().map(|d| d.world.as_str()).collect();
    assert_eq!(run_names, vec!["z-alarm-oldest", "a-never"]);
    assert_eq!(deferred_names, vec!["b-never", "a-non-alarm"]);
    assert_eq!(plan.alarm_count(), 3);
    assert!(plan.has_alarms());
}

#[test]
fn saturating_timestamp_arithmetic_handles_u64_max_without_overflow() {
    let cadence = DrillCadence {
        interval_secs: u64::MAX,
        retry_after_failure_secs: u64::MAX,
        alarm_max_age_secs: u64::MAX,
        max_per_run: None,
    };

    let records = vec![
        drill_at("max-pass", u64::MAX - 10, DrillOutcome::Pass),
        drill_at("max-fail", u64::MAX - 5, DrillOutcome::Fail),
    ];
    let worlds = vec!["max-pass".to_owned(), "max-fail".to_owned()];

    let plan = plan_drills(&records, &worlds, u64::MAX, &cadence);

    assert_eq!(plan.run_now.len(), 2);
    assert!(plan.upcoming.is_empty());
    assert!(plan.run_now.iter().all(|d| d.due_at_secs == u64::MAX));
}

#[test]
fn plan_helper_aggregates_stay_consistent_across_mixed_buckets() {
    let cadence = DrillCadence {
        interval_secs: 2 * DAY,
        retry_after_failure_secs: HOUR,
        alarm_max_age_secs: 4 * DAY,
        max_per_run: Some(1),
    };

    let records = vec![
        drill_at("due-1", NOW - 5 * DAY, DrillOutcome::Pass),
        drill_at("due-2", NOW - 3 * DAY, DrillOutcome::Pass),
        drill_at("soon-1", NOW - DAY, DrillOutcome::Pass),
        tombstone_at("del-1", NOW - HOUR),
    ];
    let worlds = vec![
        "due-1".to_owned(),
        "due-2".to_owned(),
        "soon-1".to_owned(),
        "del-1".to_owned(),
    ];

    let plan = plan_drills(&records, &worlds, NOW, &cadence);
    assert_eq!(plan.run_now.len(), 1);
    assert_eq!(plan.deferred.len(), 1);
    assert_eq!(plan.upcoming.len(), 1);
    assert_eq!(plan.deleted.len(), 1);
    assert_eq!(plan.due_count(), 2);
    assert_eq!(plan.total_active_worlds(), 3);
    assert!(!plan.is_idle());
    assert_eq!(plan.alarm_count(), 1);
    assert!(plan.has_alarms());
    assert_eq!(plan.next_run_at_secs(), Some(NOW));

    // When only upcoming and deleted worlds exist, plan is idle and points to soonest upcoming.
    let idle_worlds = vec!["soon-1".to_owned(), "del-1".to_owned()];
    let idle_plan = plan_drills(&records, &idle_worlds, NOW, &cadence);
    assert!(idle_plan.is_idle());
    assert_eq!(idle_plan.due_count(), 0);
    assert_eq!(idle_plan.total_active_worlds(), 1);
    assert_eq!(idle_plan.alarm_count(), 0);
    assert!(!idle_plan.has_alarms());
    assert_eq!(idle_plan.next_run_at_secs(), Some(NOW + DAY));
}

#[test]
fn default_cadence_and_empty_inputs_produce_idle_plan() {
    let cadence = DrillCadence::default();
    assert_eq!(cadence.interval_secs, DEFAULT_DRILL_MAX_AGE_SECS / 2);
    assert_eq!(cadence.retry_after_failure_secs, HOUR);
    assert_eq!(cadence.alarm_max_age_secs, DEFAULT_DRILL_MAX_AGE_SECS);
    assert_eq!(cadence.max_per_run, None);

    let plan = plan_drills(&[], &[], NOW, &cadence);
    assert!(plan.is_idle());
    assert_eq!(plan.due_count(), 0);
    assert_eq!(plan.total_active_worlds(), 0);
    assert_eq!(plan.alarm_count(), 0);
    assert!(!plan.has_alarms());
    assert_eq!(plan.next_run_at_secs(), None);
}
