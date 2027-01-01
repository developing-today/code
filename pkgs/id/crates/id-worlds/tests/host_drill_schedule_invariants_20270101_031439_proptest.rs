//! Property-based invariant tests for `host_drill_schedule` (#20785).
//!
//! Exercises `plan_drills` deduplication, exact partition conservation across
//! `run_now`/`deferred`/`upcoming`/`deleted`, `max_per_run` capping, alarm and
//! overdue priority ordering, `next_run_at_secs` / `is_idle` / `alarm_count`
//! accessors, input permutation invariance, and `NeverDrilled` /
//! `RetryAfterFailure` scheduling semantics.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeSet;

use id_worlds::host_drill::{DeletionTombstone, DrillOutcome, DrillRecord, DrillRecordKind};
use id_worlds::host_drill_schedule::{DrillCadence, DueReason, plan_drills};
use proptest::prelude::*;

fn world_name_strategy() -> impl Strategy<Value = String> {
    "world-[a-f0-9]{1,4}".prop_map(String::from)
}

fn drill_record_strategy() -> impl Strategy<Value = DrillRecord> {
    (
        world_name_strategy(),
        0_u64..100_000_u64,
        prop_oneof![
            Just((DrillRecordKind::Drill, DrillOutcome::Pass)),
            Just((DrillRecordKind::Drill, DrillOutcome::Fail)),
            Just((DrillRecordKind::Tombstone, DrillOutcome::Pass)),
        ],
    )
        .prop_map(|(world, at_secs, (kind, outcome))| {
            let tombstone = if kind == DrillRecordKind::Tombstone {
                Some(DeletionTombstone {
                    journal_head: 1,
                    journal_digest: "00".repeat(32),
                })
            } else {
                None
            };
            DrillRecord {
                kind,
                tombstone,
                at_secs,
                world,
                outcome,
                stage: String::from("compare"),
                source: None,
                restored: None,
                journal_identical: outcome == DrillOutcome::Pass,
                mismatches: Vec::new(),
                export_entries: None,
                error: None,
            }
        })
}

fn cadence_strategy() -> impl Strategy<Value = DrillCadence> {
    (
        1_u64..20_000_u64,
        1_u64..5_000_u64,
        1_u64..40_000_u64,
        prop::option::of(0_usize..8_usize),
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

proptest! {
    #[test]
    fn plan_drills_partition_conservation_ordering_and_permutation_invariance(
        records in prop::collection::vec(drill_record_strategy(), 0..24),
        worlds in prop::collection::vec(world_name_strategy(), 0..16),
        now_secs in 0_u64..120_000_u64,
        cadence in cadence_strategy(),
    ) {
        let plan = plan_drills(&records, &worlds, now_secs, &cadence);
        prop_assert_eq!(plan.now_secs, now_secs);

        // Deduplicated worlds partition across run_now, deferred, upcoming, deleted.
        let expected_unique: BTreeSet<String> = worlds.iter().cloned().collect();
        let mut seen = BTreeSet::new();

        for d in &plan.run_now {
            prop_assert!(d.due_at_secs <= now_secs);
            prop_assert!(seen.insert(d.world.clone()));
        }
        for d in &plan.deferred {
            prop_assert!(d.due_at_secs <= now_secs);
            prop_assert!(seen.insert(d.world.clone()));
        }
        for d in &plan.upcoming {
            prop_assert!(d.due_at_secs > now_secs);
            prop_assert!(seen.insert(d.world.clone()));
        }
        for w in &plan.deleted {
            prop_assert!(seen.insert(w.clone()));
        }
        prop_assert_eq!(seen, expected_unique);

        // Cap and count invariants.
        if let Some(cap) = cadence.max_per_run {
            prop_assert!(plan.run_now.len() <= cap);
            if !plan.deferred.is_empty() {
                prop_assert_eq!(plan.run_now.len(), cap);
            }
        } else {
            prop_assert!(plan.deferred.is_empty());
        }
        prop_assert_eq!(plan.due_count(), plan.run_now.len() + plan.deferred.len());
        prop_assert_eq!(
            plan.total_active_worlds(),
            plan.run_now.len() + plan.deferred.len() + plan.upcoming.len()
        );
        prop_assert_eq!(plan.is_idle(), plan.due_count() == 0);

        let expected_alarms = plan
            .run_now
            .iter()
            .chain(&plan.deferred)
            .chain(&plan.upcoming)
            .filter(|d| d.alarm)
            .count();
        prop_assert_eq!(plan.alarm_count(), expected_alarms);
        prop_assert_eq!(plan.has_alarms(), expected_alarms > 0);

        // next_run_at_secs semantics.
        let expected_next = if !plan.is_idle() {
            Some(now_secs)
        } else {
            plan.upcoming.first().map(|d| d.due_at_secs)
        };
        prop_assert_eq!(plan.next_run_at_secs(), expected_next);

        // Priority ordering of run_now ++ deferred: alarm desc, due_at_secs asc, world asc.
        let combined_due: Vec<_> = plan.run_now.iter().chain(&plan.deferred).collect();
        for pair in combined_due.windows(2) {
            let left = pair[0];
            let right = pair[1];
            let ord = right
                .alarm
                .cmp(&left.alarm)
                .then(left.due_at_secs.cmp(&right.due_at_secs))
                .then_with(|| left.world.cmp(&right.world));
            prop_assert!(ord.is_le());
        }

        // Upcoming sorted by (due_at_secs, world); deleted strictly ascending.
        for pair in plan.upcoming.windows(2) {
            prop_assert!((pair[0].due_at_secs, &pair[0].world) <= (pair[1].due_at_secs, &pair[1].world));
        }
        for pair in plan.deleted.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        // Input order permutation invariance.
        let mut rev_worlds = worlds;
        rev_worlds.reverse();
        let mut rev_records = records;
        rev_records.reverse();
        let rev_plan = plan_drills(&rev_records, &rev_worlds, now_secs, &cadence);
        prop_assert_eq!(plan, rev_plan);
    }

    #[test]
    fn plan_drills_never_drilled_and_retry_after_failure_semantics(
        world in world_name_strategy(),
        failed_at_secs in 0_u64..50_000_u64,
        retry_delay in 1_u64..10_000_u64,
        now_secs in 0_u64..70_000_u64,
    ) {
        let cadence = DrillCadence {
            interval_secs: 20_000,
            retry_after_failure_secs: retry_delay,
            alarm_max_age_secs: 40_000,
            max_per_run: None,
        };

        // Never-drilled world is immediately due with NeverDrilled + alarm.
        let empty_plan = plan_drills(&[], std::slice::from_ref(&world), now_secs, &cadence);
        prop_assert_eq!(empty_plan.run_now.len(), 1);
        let item = &empty_plan.run_now[0];
        prop_assert_eq!(item.due_at_secs, now_secs);
        prop_assert_eq!(item.reason, DueReason::NeverDrilled);
        prop_assert!(item.alarm);

        // Single failed drill schedules RetryAfterFailure at failed_at + retry_delay.
        let fail_rec = DrillRecord {
            kind: DrillRecordKind::Drill,
            tombstone: None,
            at_secs: failed_at_secs,
            world: world.clone(),
            outcome: DrillOutcome::Fail,
            stage: String::from("restore"),
            source: None,
            restored: None,
            journal_identical: false,
            mismatches: Vec::new(),
            export_entries: None,
            error: None,
        };
        let fail_plan = plan_drills(&[fail_rec], std::slice::from_ref(&world), now_secs, &cadence);
        prop_assert!(fail_plan.deferred.is_empty());
        prop_assert!(fail_plan.deleted.is_empty());
        if failed_at_secs <= now_secs {
            // A failure at or before the plan clock schedules the retry.
            let expected_due = failed_at_secs.saturating_add(retry_delay);
            let scheduled = if expected_due <= now_secs {
                prop_assert_eq!(fail_plan.run_now.len(), 1);
                prop_assert!(fail_plan.upcoming.is_empty());
                fail_plan.run_now.first()
            } else {
                prop_assert!(fail_plan.run_now.is_empty());
                prop_assert_eq!(fail_plan.upcoming.len(), 1);
                fail_plan.upcoming.first()
            };
            match scheduled {
                Some(s) => {
                    prop_assert_eq!(s.due_at_secs, expected_due);
                    prop_assert_eq!(s.reason, DueReason::RetryAfterFailure { failed_at_secs });
                    prop_assert!(s.alarm);
                }
                None => prop_assert!(false, "failed world must appear in run_now or upcoming"),
            }
        } else {
            // A future-dated attempt is ignored until the plan clock reaches
            // it, so the world still counts as never drilled and due now.
            prop_assert_eq!(fail_plan.run_now.len(), 1);
            prop_assert!(fail_plan.upcoming.is_empty());
            let s = &fail_plan.run_now[0];
            prop_assert_eq!(s.due_at_secs, now_secs);
            prop_assert_eq!(s.reason, DueReason::NeverDrilled);
            prop_assert!(s.alarm);
        }
    }
}
