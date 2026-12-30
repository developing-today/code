//! Property-based audit tests for `id_worlds::host_drill_schedule`
//! (`pkgs/id/crates/id-worlds/src/host_drill_schedule.rs`, Refs #20785).
//!
//! Exercises world-list order/deduplication invariance, deletion-tombstone
//! exclusion, due-queue priority ordering and `max_per_run` capping, and
//! `RetryAfterFailure` vs. `Cadence` saturating timestamp arithmetic.

#![allow(missing_docs)]

use std::collections::BTreeSet;

use id_worlds::host_drill::{DeletionTombstone, DrillOutcome, DrillRecord, DrillRecordKind};
use id_worlds::host_drill_schedule::{DrillCadence, DueReason, plan_drills};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_800_000_000;

fn arb_world_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,10}"
}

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
        ..make_drill(world, at_secs, DrillOutcome::Pass)
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `plan_drills` is invariant to world input order and duplicates, and
    /// partitions every unique world into active (`run_now + deferred + upcoming`)
    /// or `deleted`.
    #[test]
    fn plan_drills_is_order_and_duplicate_invariant(
        worlds in prop::collection::vec(arb_world_name(), 0..=8),
        max_per_run in prop::option::of(0_usize..=5_usize),
        interval_secs in 60_u64..=100_000_u64,
        retry_secs in 10_u64..=10_000_u64,
    ) {
        let cadence = DrillCadence {
            interval_secs,
            retry_after_failure_secs: retry_secs,
            alarm_max_age_secs: interval_secs.saturating_mul(2),
            max_per_run,
        };
        let mut reversed_with_dups: Vec<String> = worlds.iter().rev().cloned().collect();
        reversed_with_dups.extend(worlds.iter().cloned());

        let plan_a = plan_drills(&[], &worlds, BASE_NOW, &cadence);
        let plan_b = plan_drills(&[], &reversed_with_dups, BASE_NOW, &cadence);
        prop_assert_eq!(&plan_a, &plan_b);

        let unique: BTreeSet<&str> = worlds.iter().map(String::as_str).collect();
        prop_assert_eq!(
            plan_a.total_active_worlds().saturating_add(plan_a.deleted.len()),
            unique.len()
        );
        prop_assert_eq!(
            plan_a.due_count(),
            plan_a.run_now.len().saturating_add(plan_a.deferred.len())
        );
    }

    /// Worlds with a deletion tombstone always land exclusively in `deleted`
    /// and never appear in `run_now`, `deferred`, `upcoming`, or `alarm_count`.
    #[test]
    fn tombstoned_worlds_are_excluded_from_scheduling(
        worlds in prop::collection::vec(arb_world_name(), 1..=6),
        tombstone_mask in any::<u8>(),
    ) {
        let unique: Vec<String> = worlds
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let mut records = Vec::new();
        let mut expected_deleted = BTreeSet::new();

        for (idx, w) in unique.iter().enumerate() {
            // Add a prior failing drill for every world.
            records.push(make_drill(w, BASE_NOW.saturating_sub(7_200), DrillOutcome::Fail));
            let bit = 1_u8.checked_shl(u32::try_from(idx % 8).unwrap_or(0)).unwrap_or(0);
            if (tombstone_mask & bit) != 0 {
                records.push(make_tombstone(w, BASE_NOW.saturating_sub(60)));
                expected_deleted.insert(w.clone());
            }
        }

        let plan = plan_drills(&records, &unique, BASE_NOW, &DrillCadence::default());
        let actual_deleted: BTreeSet<String> = plan.deleted.iter().cloned().collect();
        prop_assert_eq!(&actual_deleted, &expected_deleted);

        for drill in plan.run_now.iter().chain(&plan.deferred).chain(&plan.upcoming) {
            prop_assert!(!expected_deleted.contains(&drill.world));
        }
        prop_assert_eq!(
            plan.total_active_worlds().saturating_add(plan.deleted.len()),
            unique.len()
        );
    }

    /// Due worlds are ordered `(alarm DESC, due_at_secs ASC, world ASC)`,
    /// capped at `max_per_run`, `upcoming` is sorted `(due_at_secs ASC, world ASC)`
    /// strictly after `now_secs`, and `next_run_at_secs` matches `is_idle`.
    #[test]
    fn due_priority_capping_and_upcoming_ordering_invariants(
        specs in prop::collection::vec((arb_world_name(), 0_u8..=3_u8, 0_u64..=50_000_u64), 1..=8),
        cap in 0_usize..=5_usize,
    ) {
        let cadence = DrillCadence {
            interval_secs: 10_000,
            retry_after_failure_secs: 1_000,
            alarm_max_age_secs: 20_000,
            max_per_run: Some(cap),
        };
        let mut worlds = Vec::new();
        let mut records = Vec::new();
        for (name, mode, age) in specs {
            worlds.push(name.clone());
            let at = BASE_NOW.saturating_sub(age);
            match mode {
                0 => {} // never drilled
                1 => records.push(make_drill(&name, at, DrillOutcome::Pass)),
                2 => records.push(make_drill(&name, at, DrillOutcome::Fail)),
                _ => {
                    records.push(make_drill(&name, at.saturating_sub(500), DrillOutcome::Pass));
                    records.push(make_drill(&name, at, DrillOutcome::Fail));
                }
            }
        }

        let plan = plan_drills(&records, &worlds, BASE_NOW, &cadence);
        prop_assert!(plan.run_now.len() <= cap);

        // Combined due list must respect (alarm DESC, due_at_secs ASC, world ASC).
        let combined_due: Vec<_> = plan.run_now.iter().chain(&plan.deferred).collect();
        for d in &combined_due {
            prop_assert!(d.due_at_secs <= BASE_NOW);
        }
        for pair in combined_due.windows(2) {
            if let [left, right] = pair {
                let cmp = right
                    .alarm
                    .cmp(&left.alarm)
                    .then(left.due_at_secs.cmp(&right.due_at_secs))
                    .then_with(|| left.world.cmp(&right.world));
                prop_assert!(cmp.is_le());
            }
        }

        // Upcoming worlds must be strictly > BASE_NOW and sorted (due_at_secs, world).
        for u in &plan.upcoming {
            prop_assert!(u.due_at_secs > BASE_NOW);
        }
        for pair in plan.upcoming.windows(2) {
            if let [left, right] = pair {
                prop_assert!((left.due_at_secs, &left.world) <= (right.due_at_secs, &right.world));
            }
        }

        // `next_run_at_secs` and `is_idle` consistency.
        if plan.is_idle() {
            prop_assert_eq!(
                plan.next_run_at_secs(),
                plan.upcoming.first().map(|d| d.due_at_secs)
            );
        } else {
            prop_assert_eq!(plan.next_run_at_secs(), Some(BASE_NOW));
        }

        // `has_alarms` matches `alarm_count() > 0`.
        prop_assert_eq!(plan.has_alarms(), plan.alarm_count() > 0);
    }

    /// Timestamp addition saturates near `u64::MAX` without overflow and picks
    /// `RetryAfterFailure` iff the newest attempt failed after the newest pass.
    #[test]
    fn retry_after_failure_vs_cadence_and_saturating_timestamps(
        world in arb_world_name(),
        pass_at in (u64::MAX - 10_000)..=u64::MAX,
        interval in 1_u64..=20_000_u64,
        retry in 1_u64..=20_000_u64,
        fail_after in any::<bool>(),
    ) {
        let cadence = DrillCadence {
            interval_secs: interval,
            retry_after_failure_secs: retry,
            alarm_max_age_secs: interval.saturating_mul(2),
            max_per_run: None,
        };
        let mut records = vec![make_drill(&world, pass_at, DrillOutcome::Pass)];
        let fail_at = if fail_after {
            pass_at.saturating_add(1)
        } else {
            pass_at.saturating_sub(1)
        };
        records.push(make_drill(&world, fail_at, DrillOutcome::Fail));

        let plan = plan_drills(&records, &[world], u64::MAX, &cadence);
        let all: Vec<_> = plan
            .run_now
            .iter()
            .chain(&plan.deferred)
            .chain(&plan.upcoming)
            .collect();
        prop_assert_eq!(all.len(), 1);
        if let Some(item) = all.first() {
            if fail_after && fail_at > pass_at {
                prop_assert_eq!(item.reason, DueReason::RetryAfterFailure { failed_at_secs: fail_at });
                prop_assert_eq!(item.due_at_secs, fail_at.saturating_add(retry));
            } else {
                prop_assert_eq!(item.reason, DueReason::Cadence { last_pass_at_secs: pass_at });
                prop_assert_eq!(item.due_at_secs, pass_at.saturating_add(interval));
            }
        }
    }
}
