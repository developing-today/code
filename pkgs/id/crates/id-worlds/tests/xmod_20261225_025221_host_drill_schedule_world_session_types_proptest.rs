//! Property-based tests for `host_drill_schedule` and `world_session` invite
//! bounds (`Refs #20785`).
//!
//! Covers pure restore-drill scheduling invariants (world deduplication,
//! order invariance, `max_per_run` capping, alarm-first / overdue-first
//! prioritization, tombstone exclusion, `next_run_at_secs` / `is_idle`
//! consistency) and `world_session::check_invite_bounds` boundary invariants.

use std::collections::BTreeSet;

use id_worlds::host_drill::{DeletionTombstone, DrillOutcome, DrillRecord, DrillRecordKind};
use id_worlds::host_drill_schedule::{DrillCadence, DueReason, plan_drills};
use id_worlds::world_session::{INVITE_DEFAULT_SECS, INVITE_MAX_SECS, check_invite_bounds};
use proptest::prelude::*;

fn drill_record(world: &str, at_secs: u64, outcome: DrillOutcome) -> DrillRecord {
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

fn tombstone_record(world: &str, at_secs: u64) -> DrillRecord {
    DrillRecord {
        kind: DrillRecordKind::Tombstone,
        tombstone: Some(DeletionTombstone {
            journal_head: 42,
            journal_digest: "00".repeat(32),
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

proptest! {
    #[test]
    fn plan_drills_deduplicates_conserves_counts_and_is_order_invariant(
        worlds in prop::collection::vec(prop::sample::select(vec!["alpha", "beta", "gamma", "delta", "epsilon"]), 0..12),
        now_secs in 100_000_u64..1_000_000_u64,
        interval_secs in 60_u64..86_400_u64,
        retry_secs in 10_u64..3_600_u64,
        alarm_age_secs in 120_u64..172_800_u64,
        max_per_run in prop::option::of(0_usize..8_usize),
        records_spec in prop::collection::vec(
            (prop::sample::select(vec!["alpha", "beta", "gamma", "delta", "epsilon"]), 0_u64..200_000_u64, 0_u8..3_u8),
            0..12,
        ),
    ) {
        let cadence = DrillCadence {
            interval_secs,
            retry_after_failure_secs: retry_secs,
            alarm_max_age_secs: alarm_age_secs,
            max_per_run,
        };
        let records: Vec<DrillRecord> = records_spec
            .iter()
            .map(|&(w, offset, kind_tag)| {
                let at = now_secs.saturating_sub(offset);
                match kind_tag {
                    0 => drill_record(w, at, DrillOutcome::Pass),
                    1 => drill_record(w, at, DrillOutcome::Fail),
                    _ => tombstone_record(w, at),
                }
            })
            .collect();

        let world_strings: Vec<String> = worlds.iter().map(|&w| w.to_owned()).collect();
        let mut reversed_worlds = world_strings.clone();
        reversed_worlds.reverse();

        let plan = plan_drills(&records, &world_strings, now_secs, &cadence);
        let plan_rev = plan_drills(&records, &reversed_worlds, now_secs, &cadence);
        prop_assert_eq!(&plan, &plan_rev);

        let unique_worlds: BTreeSet<&str> = worlds.iter().copied().collect();
        prop_assert_eq!(
            plan.total_active_worlds().saturating_add(plan.deleted.len()),
            unique_worlds.len()
        );
        prop_assert_eq!(
            plan.due_count(),
            plan.run_now.len().saturating_add(plan.deferred.len())
        );
        prop_assert_eq!(plan.is_idle(), plan.due_count() == 0);
        prop_assert_eq!(plan.has_alarms(), plan.alarm_count() > 0);

        if let Some(cap) = max_per_run {
            prop_assert!(plan.run_now.len() <= cap);
            prop_assert_eq!(plan.deferred.len(), plan.due_count().saturating_sub(cap));
        } else {
            prop_assert!(plan.deferred.is_empty());
        }

        // Combined due list (run_now ++ deferred) is sorted by (alarm desc, due_at asc, world asc).
        let combined_due: Vec<_> = plan.run_now.iter().chain(&plan.deferred).collect();
        for drill in &combined_due {
            prop_assert!(drill.due_at_secs <= now_secs);
            prop_assert!(!plan.deleted.contains(&drill.world));
        }
        for pair in combined_due.windows(2) {
            let left = pair[0];
            let right = pair[1];
            let ord = right
                .alarm
                .cmp(&left.alarm)
                .then(left.due_at_secs.cmp(&right.due_at_secs))
                .then_with(|| left.world.cmp(&right.world));
            prop_assert!(ord != std::cmp::Ordering::Greater);
        }

        // Upcoming worlds are strictly in the future and sorted by (due_at asc, world asc).
        for drill in &plan.upcoming {
            prop_assert!(drill.due_at_secs > now_secs);
            prop_assert!(!plan.deleted.contains(&drill.world));
        }
        for pair in plan.upcoming.windows(2) {
            let left = &pair[0];
            let right = &pair[1];
            prop_assert!((left.due_at_secs, &left.world) <= (right.due_at_secs, &right.world));
        }

        // next_run_at_secs matches idle/upcoming contract.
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
    fn plan_drills_never_drilled_and_tombstone_exclusion(
        now_secs in 1_000_u64..100_000_u64,
        tombstone_at in 0_u64..1_000_u64,
    ) {
        let cadence = DrillCadence::default();
        let records = vec![tombstone_record("deleted-world", tombstone_at)];
        let worlds = vec!["fresh-world".to_owned(), "deleted-world".to_owned()];

        let plan = plan_drills(&records, &worlds, now_secs, &cadence);
        prop_assert_eq!(plan.deleted, vec!["deleted-world".to_owned()]);
        prop_assert_eq!(plan.run_now.len(), 1);
        prop_assert_eq!(&plan.run_now[0].world, "fresh-world");
        prop_assert_eq!(plan.run_now[0].reason, DueReason::NeverDrilled);
        prop_assert_eq!(plan.run_now[0].due_at_secs, now_secs);
        prop_assert!(plan.run_now[0].alarm);
    }

    #[test]
    fn check_invite_bounds_enforces_exact_lifetime_and_uses_contract(
        expires_in_secs in prop::option::of(prop_oneof![
            Just(0_u64),
            1_u64..=INVITE_MAX_SECS,
            (INVITE_MAX_SECS.saturating_add(1))..=(INVITE_MAX_SECS.saturating_add(10_000)),
        ]),
        uses in prop::option::of(0_u32..100_u32),
    ) {
        prop_assert!(INVITE_DEFAULT_SECS >= 1);
        prop_assert!(INVITE_DEFAULT_SECS <= INVITE_MAX_SECS);

        let lifetime_ok = expires_in_secs.is_none_or(|secs| (1..=INVITE_MAX_SECS).contains(&secs));
        let uses_ok = uses != Some(0);
        let res = check_invite_bounds(expires_in_secs, uses);

        if lifetime_ok && uses_ok {
            prop_assert_eq!(res, Ok(()));
        } else {
            prop_assert!(res.is_err());
        }
    }
}
