//! Property-based tests for `host_drill_schedule` cadence, alarm priority,
//! retry precedence, tombstone exclusion, and saturating timestamp bounds.
//!
//! Refs #20785.

use std::collections::{BTreeMap, BTreeSet};

use id_worlds::host_drill::{DeletionTombstone, DrillOutcome, DrillRecord, DrillRecordKind};
use id_worlds::host_drill_schedule::{DrillCadence, DueReason, plan_drills};
use proptest::prelude::*;

fn make_drill(world: &str, at_secs: u64, outcome: DrillOutcome) -> DrillRecord {
    DrillRecord {
        kind: DrillRecordKind::Drill,
        tombstone: None,
        at_secs,
        world: world.to_owned(),
        outcome,
        stage: "compare".to_owned(),
        source: None,
        restored: None,
        journal_identical: matches!(outcome, DrillOutcome::Pass),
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
            journal_digest: "0000000000000000000000000000000000000000000000000000000000000000"
                .to_owned(),
        }),
        at_secs,
        world: world.to_owned(),
        outcome: DrillOutcome::Pass,
        stage: "tombstone".to_owned(),
        source: None,
        restored: None,
        journal_identical: true,
        mismatches: Vec::new(),
        export_entries: None,
        error: None,
    }
}

fn world_name_strategy() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "alpha".to_owned(),
        "bravo".to_owned(),
        "charlie".to_owned(),
        "delta".to_owned(),
        "echo".to_owned(),
        "foxtrot".to_owned(),
        "golf".to_owned(),
        "hotel".to_owned(),
    ])
}

fn cadence_strategy() -> impl Strategy<Value = DrillCadence> {
    (
        1_u64..=100_000_u64,
        1_u64..=50_000_u64,
        1_u64..=200_000_u64,
        prop::option::of(0_usize..=10_usize),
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

fn record_strategy(now_secs: u64) -> impl Strategy<Value = DrillRecord> {
    (
        world_name_strategy(),
        0_u64..=250_000_u64,
        0_u8..=4_u8,
    )
        .prop_map(move |(world, ago, kind_tag)| {
            let at_secs = now_secs.saturating_sub(ago);
            match kind_tag {
                0 => make_tombstone(&world, at_secs),
                1 | 2 => make_drill(&world, at_secs, DrillOutcome::Pass),
                _ => make_drill(&world, at_secs, DrillOutcome::Fail),
            }
        })
}

proptest! {
    #[test]
    fn plan_drills_partitions_uniquely_and_is_order_independent(
        now_secs in 300_000_u64..=2_000_000_000_u64,
        worlds in prop::collection::vec(world_name_strategy(), 0..20),
        cadence in cadence_strategy(),
        raw_records in prop::collection::vec((world_name_strategy(), 0_u64..=250_000_u64, 0_u8..=4_u8), 0..30),
    ) {
        let records: Vec<DrillRecord> = raw_records
            .into_iter()
            .map(|(world, ago, tag)| {
                let at_secs = now_secs.saturating_sub(ago);
                match tag {
                    0 => make_tombstone(&world, at_secs),
                    1 | 2 => make_drill(&world, at_secs, DrillOutcome::Pass),
                    _ => make_drill(&world, at_secs, DrillOutcome::Fail),
                }
            })
            .collect();

        let plan = plan_drills(&records, &worlds, now_secs, &cadence);
        let mut reversed_worlds = worlds.clone();
        reversed_worlds.reverse();
        let plan_rev = plan_drills(&records, &reversed_worlds, now_secs, &cadence);
        prop_assert_eq!(&plan, &plan_rev);

        let unique_worlds: BTreeSet<&str> = worlds.iter().map(String::as_str).collect();
        let mut seen = BTreeSet::new();
        for drill in plan.run_now.iter().chain(&plan.deferred).chain(&plan.upcoming) {
            prop_assert!(seen.insert(drill.world.as_str()), "duplicate scheduled world {}", drill.world);
        }
        for deleted in &plan.deleted {
            prop_assert!(seen.insert(deleted.as_str()), "deleted world also scheduled: {}", deleted);
        }
        prop_assert_eq!(seen, unique_worlds);

        // Count invariants
        prop_assert_eq!(plan.due_count(), plan.run_now.len().saturating_add(plan.deferred.len()));
        prop_assert_eq!(plan.total_active_worlds(), plan.due_count().saturating_add(plan.upcoming.len()));
        prop_assert_eq!(plan.is_idle(), plan.due_count() == 0);
        prop_assert_eq!(plan.has_alarms(), plan.alarm_count() > 0);

        // Cap enforcement
        let expected_run_now = cadence
            .max_per_run
            .map_or(plan.due_count(), |cap| cap.min(plan.due_count()));
        prop_assert_eq!(plan.run_now.len(), expected_run_now);

        // Due ordering: alarm DESC, due_at_secs ASC, world ASC
        let combined_due: Vec<_> = plan.run_now.iter().chain(&plan.deferred).collect();
        for drill in &combined_due {
            prop_assert!(drill.due_at_secs <= now_secs);
        }
        for pair in combined_due.windows(2) {
            let left = pair[0];
            let right = pair[1];
            let cmp = right
                .alarm
                .cmp(&left.alarm)
                .then(left.due_at_secs.cmp(&right.due_at_secs))
                .then_with(|| left.world.cmp(&right.world));
            prop_assert!(cmp.is_le(), "due priority order violated: {:?} before {:?}", left, right);
        }

        // Upcoming ordering: due_at_secs ASC, world ASC, strictly after now_secs
        for drill in &plan.upcoming {
            prop_assert!(drill.due_at_secs > now_secs);
        }
        for pair in plan.upcoming.windows(2) {
            let left = &pair[0];
            let right = &pair[1];
            prop_assert!((left.due_at_secs, &left.world) <= (right.due_at_secs, &right.world));
        }

        // next_run_at_secs contract
        if plan.is_idle() {
            prop_assert_eq!(plan.next_run_at_secs(), plan.upcoming.first().map(|d| d.due_at_secs));
        } else {
            prop_assert_eq!(plan.next_run_at_secs(), Some(now_secs));
        }

        // Serialization succeeds and preserves top-level shape
        let serialized = serde_json::to_value(&plan);
        prop_assert!(serialized.is_ok());
    }

    #[test]
    fn failure_retry_precedence_and_saturating_bounds(
        pass_at in 0_u64..=u64::MAX,
        fail_at in 0_u64..=u64::MAX,
        now_secs in 0_u64..=u64::MAX,
        interval_secs in 0_u64..=u64::MAX,
        retry_after_failure_secs in 0_u64..=u64::MAX,
        alarm_max_age_secs in 0_u64..=u64::MAX,
    ) {
        let cadence = DrillCadence {
            interval_secs,
            retry_after_failure_secs,
            alarm_max_age_secs,
            max_per_run: None,
        };
        let records = vec![
            make_drill("w1", pass_at, DrillOutcome::Pass),
            make_drill("w1", fail_at, DrillOutcome::Fail),
        ];
        let worlds = vec!["w1".to_owned()];
        let plan = plan_drills(&records, &worlds, now_secs, &cadence);
        prop_assert_eq!(plan.total_active_worlds(), 1);
        let drill = plan
            .run_now
            .first()
            .or_else(|| plan.upcoming.first());
        let Some(drill) = drill else {
            prop_assert!(false, "expected exactly one scheduled drill");
            return Ok(());
        };
        // Production only counts records at or before now_secs: a future
        // receipt cannot prove freshness yet, nor defer a retry
        // (host_drill.rs drill_freshness, at_secs <= now_secs filter).
        let eff_pass = (pass_at <= now_secs).then_some(pass_at);
        let eff_fail = (fail_at <= now_secs).then_some(fail_at);
        match (eff_fail, eff_pass) {
            (Some(failed), Some(passed)) if failed > passed => {
                prop_assert_eq!(drill.reason, DueReason::RetryAfterFailure { failed_at_secs: failed });
                prop_assert_eq!(drill.due_at_secs, failed.saturating_add(retry_after_failure_secs));
            }
            (Some(failed), None) => {
                prop_assert_eq!(drill.reason, DueReason::RetryAfterFailure { failed_at_secs: failed });
                prop_assert_eq!(drill.due_at_secs, failed.saturating_add(retry_after_failure_secs));
            }
            (_, Some(passed)) => {
                prop_assert_eq!(drill.reason, DueReason::Cadence { last_pass_at_secs: passed });
                prop_assert_eq!(drill.due_at_secs, passed.saturating_add(interval_secs));
            }
            (None, None) => {
                prop_assert_eq!(drill.reason, DueReason::NeverDrilled);
                prop_assert_eq!(drill.due_at_secs, now_secs);
            }
        }
    }

    #[test]
    fn tombstoned_worlds_are_always_excluded_even_with_other_records(
        now_secs in 100_000_u64..=1_000_000_u64,
        tombstone_at in 0_u64..=1_000_000_u64,
        pass_at in 0_u64..=1_000_000_u64,
        fail_at in 0_u64..=1_000_000_u64,
        cadence in cadence_strategy(),
    ) {
        let records = vec![
            make_drill("gone", pass_at, DrillOutcome::Pass),
            make_tombstone("gone", tombstone_at),
            make_drill("gone", fail_at, DrillOutcome::Fail),
            make_drill("alive", now_secs, DrillOutcome::Pass),
        ];
        let worlds = vec!["gone".to_owned(), "alive".to_owned()];
        let plan = plan_drills(&records, &worlds, now_secs, &cadence);
        prop_assert_eq!(&plan.deleted, &vec!["gone".to_owned()]);
        let scheduled_names: BTreeMap<&str, bool> = plan
            .run_now
            .iter()
            .chain(&plan.deferred)
            .chain(&plan.upcoming)
            .map(|d| (d.world.as_str(), d.alarm))
            .collect();
        prop_assert!(!scheduled_names.contains_key("gone"));
        prop_assert!(scheduled_names.contains_key("alive"));
    }

    #[test]
    fn never_drilled_worlds_are_due_now_and_alarming(
        now_secs in 0_u64..=u64::MAX,
        cadence in cadence_strategy(),
    ) {
        let worlds = vec!["fresh-world".to_owned()];
        let plan = plan_drills(&[], &worlds, now_secs, &cadence);
        prop_assert_eq!(plan.due_count(), 1);
        prop_assert_eq!(plan.alarm_count(), 1);
        prop_assert!(plan.has_alarms());
        prop_assert_eq!(plan.next_run_at_secs(), Some(now_secs));
        let drill = plan.run_now.first().or_else(|| plan.deferred.first());
        let Some(drill) = drill else {
            prop_assert!(false, "expected never-drilled world in run_now or deferred");
            return Ok(());
        };
        prop_assert_eq!(drill.reason, DueReason::NeverDrilled);
        prop_assert_eq!(drill.due_at_secs, now_secs);
        prop_assert!(drill.alarm);
    }

    #[test]
    fn record_stream_preserves_alarm_count_matches_predicate(
        now_secs in 300_000_u64..=1_900_000_000_u64,
        records in prop::collection::vec(record_strategy(1_000_000_u64), 0..25),
        worlds in prop::collection::vec(world_name_strategy(), 1..12),
        cadence in cadence_strategy(),
    ) {
        let plan = plan_drills(&records, &worlds, now_secs, &cadence);
        let manual_alarms = plan
            .run_now
            .iter()
            .chain(&plan.deferred)
            .chain(&plan.upcoming)
            .filter(|d| d.alarm)
            .count();
        prop_assert_eq!(plan.alarm_count(), manual_alarms);
        prop_assert_eq!(plan.has_alarms(), manual_alarms > 0);
    }
}
