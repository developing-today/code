//! Property-based tests for `host_drill_schedule` and `world_net::records_budget`
//! boundary constants (`id-worlds` audit wave 46, Refs #20785).

use std::collections::BTreeSet;

use id_worlds::host_drill_schedule::{
    DrillCadence, DrillPlan, DueReason, ScheduledDrill, plan_drills,
};
use id_worlds::world::{MAX_RECORD_KEY_BYTES, MAX_RECORD_VALUE_BYTES, MAX_RECORDS};
use proptest::prelude::*;

fn arb_world_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

proptest! {
    #[test]
    fn plan_drills_deduplicates_worlds_and_enforces_max_per_run(
        worlds in prop::collection::vec(arb_world_name(), 0..16),
        now_secs in 0u64..10_000_000,
        max_per_run in prop::option::of(0usize..8),
    ) {
        let cadence = DrillCadence {
            max_per_run,
            ..DrillCadence::default()
        };
        let plan = plan_drills(&[], &worlds, now_secs, &cadence);
        let unique_count = worlds.iter().collect::<BTreeSet<_>>().len();

        prop_assert_eq!(plan.now_secs, now_secs);
        prop_assert_eq!(plan.total_active_worlds(), unique_count);
        prop_assert_eq!(plan.due_count(), unique_count);
        prop_assert!(plan.upcoming.is_empty());
        prop_assert!(plan.deleted.is_empty());
        prop_assert_eq!(plan.is_idle(), unique_count == 0);
        prop_assert_eq!(
            plan.next_run_at_secs(),
            if unique_count == 0 { None } else { Some(now_secs) }
        );

        match max_per_run {
            Some(cap) => {
                prop_assert_eq!(plan.run_now.len(), unique_count.min(cap));
                prop_assert_eq!(plan.deferred.len(), unique_count.saturating_sub(cap));
            }
            None => {
                prop_assert_eq!(plan.run_now.len(), unique_count);
                prop_assert!(plan.deferred.is_empty());
            }
        }

        // Order of input worlds must not affect the resulting plan.
        let mut reversed = worlds;
        reversed.reverse();
        let rev_plan = plan_drills(&[], &reversed, now_secs, &cadence);
        prop_assert_eq!(plan, rev_plan);
    }

    #[test]
    fn drill_plan_summary_helpers_and_alarm_counts_consistent(
        now_secs in 0u64..10_000_000,
        run_flags in prop::collection::vec(any::<bool>(), 0..8),
        def_flags in prop::collection::vec(any::<bool>(), 0..8),
        up_flags in prop::collection::vec((any::<bool>(), 1u64..100_000), 0..8),
    ) {
        let make = |idx: usize, due_at_secs: u64, alarm: bool| ScheduledDrill {
            world: format!("w-{idx}"),
            due_at_secs,
            reason: DueReason::NeverDrilled,
            alarm,
        };
        let run_now: Vec<_> = run_flags
            .iter()
            .enumerate()
            .map(|(i, &alarm)| make(i, now_secs, alarm))
            .collect();
        let deferred: Vec<_> = def_flags
            .iter()
            .enumerate()
            .map(|(i, &alarm)| make(100 + i, now_secs, alarm))
            .collect();
        let upcoming: Vec<_> = up_flags
            .iter()
            .enumerate()
            .map(|(i, &(alarm, delta))| make(200 + i, now_secs.saturating_add(delta), alarm))
            .collect();

        let expected_alarms = run_flags.iter().filter(|&&b| b).count()
            + def_flags.iter().filter(|&&b| b).count()
            + up_flags.iter().filter(|&&(b, _)| b).count();

        let plan = DrillPlan {
            now_secs,
            run_now,
            deferred,
            upcoming,
            deleted: Vec::new(),
        };

        prop_assert_eq!(plan.due_count(), run_flags.len() + def_flags.len());
        prop_assert_eq!(
            plan.total_active_worlds(),
            run_flags.len() + def_flags.len() + up_flags.len()
        );
        prop_assert_eq!(plan.is_idle(), run_flags.is_empty() && def_flags.is_empty());
        prop_assert_eq!(plan.alarm_count(), expected_alarms);
        prop_assert_eq!(plan.has_alarms(), expected_alarms > 0);

        let expected_next = if plan.is_idle() {
            plan.upcoming.first().map(|d| d.due_at_secs)
        } else {
            Some(now_secs)
        };
        prop_assert_eq!(plan.next_run_at_secs(), expected_next);
    }

    #[test]
    fn records_budget_limits_and_json_size_monotonicity(
        len_a in 0usize..256,
        len_b in 0usize..256,
    ) {
        prop_assert!(MAX_RECORDS > 0);
        prop_assert!(MAX_RECORD_KEY_BYTES > 0);
        prop_assert!(MAX_RECORD_VALUE_BYTES > 0);

        let (lo, hi) = if len_a <= len_b { (len_a, len_b) } else { (len_b, len_a) };
        let val_lo = serde_json::Value::String("x".repeat(lo));
        let val_hi = serde_json::Value::String("x".repeat(hi));
        let bytes_lo = serde_json::to_vec(&val_lo)
            .map_err(|err| TestCaseError::fail(format!("serialize lo: {err}")))?
            .len();
        let bytes_hi = serde_json::to_vec(&val_hi)
            .map_err(|err| TestCaseError::fail(format!("serialize hi: {err}")))?
            .len();

        prop_assert_eq!(bytes_lo, lo + 2);
        prop_assert_eq!(bytes_hi, hi + 2);
        prop_assert!(bytes_lo <= bytes_hi);
        prop_assert!(bytes_hi <= MAX_RECORD_VALUE_BYTES);
    }
}
