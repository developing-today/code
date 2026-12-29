//! Additive property-based and boundary audit tests for
//! [`id_worlds::host_drill_schedule`] (Run 20261229-053736, Refs #20785).

use std::collections::BTreeSet;

use id_worlds::host_drill::{DeletionTombstone, DrillOutcome, DrillRecord, DrillRecordKind};
use id_worlds::host_drill_schedule::{
    DrillCadence, DueReason, ScheduledDrill, plan_drills,
};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

const BASE_NOW: u64 = 1_800_000_000;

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

fn build_records_from_specs(
    now_secs: u64,
    specs: &[(u8, u64, u8)],
) -> (Vec<String>, Vec<DrillRecord>) {
    let mut worlds = Vec::new();
    let mut records = Vec::new();
    for &(w_idx, age, kind_tag) in specs {
        let name = format!("world-{w_idx}");
        worlds.push(name.clone());
        let at = now_secs.saturating_sub(age);
        match kind_tag % 4 {
            0 => {} // never drilled
            1 => records.push(make_drill(&name, at, DrillOutcome::Pass)),
            2 => records.push(make_drill(&name, at, DrillOutcome::Fail)),
            _ => records.push(make_tombstone(&name, at)),
        }
    }
    (worlds, records)
}

proptest! {
    #[test]
    fn prop_world_order_duplication_invariance_and_exact_partition(
        specs in prop::collection::vec((0u8..8, 0u64..1_000_000, 0u8..4), 0..16),
        max_per_run in prop::option::of(0usize..8),
    ) {
        let (worlds, records) = build_records_from_specs(BASE_NOW, &specs);
        let cadence = DrillCadence {
            max_per_run,
            ..DrillCadence::default()
        };

        let mut reversed_worlds = worlds.clone();
        reversed_worlds.reverse();
        let mut duplicated_worlds = worlds.clone();
        duplicated_worlds.extend(worlds.iter().cloned());

        let plan = plan_drills(&records, &worlds, BASE_NOW, &cadence);
        let plan_rev = plan_drills(&records, &reversed_worlds, BASE_NOW, &cadence);
        let plan_dup = plan_drills(&records, &duplicated_worlds, BASE_NOW, &cadence);

        prop_assert_eq!(&plan, &plan_rev);
        prop_assert_eq!(&plan, &plan_dup);

        // Exact partition of unique input world names across the four buckets.
        let unique_worlds: BTreeSet<String> = worlds.into_iter().collect();
        let mut seen = BTreeSet::new();
        for w in plan
            .run_now
            .iter()
            .chain(&plan.deferred)
            .chain(&plan.upcoming)
            .map(|d| d.world.clone())
            .chain(plan.deleted.iter().cloned())
        {
            prop_assert!(seen.insert(w), "world appeared in multiple buckets");
        }
        prop_assert_eq!(seen, unique_worlds);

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
    }

    #[test]
    fn prop_due_priority_ordering_and_max_per_run_prefix_split(
        specs in prop::collection::vec((0u8..10, 0u64..1_200_000, 0u8..4), 1..18),
        cap in 0usize..10,
    ) {
        let (worlds, records) = build_records_from_specs(BASE_NOW, &specs);
        let unbounded = DrillCadence {
            max_per_run: None,
            ..DrillCadence::default()
        };
        let bounded = DrillCadence {
            max_per_run: Some(cap),
            ..DrillCadence::default()
        };

        let p_unbounded = plan_drills(&records, &worlds, BASE_NOW, &unbounded);
        let p_bounded = plan_drills(&records, &worlds, BASE_NOW, &bounded);

        prop_assert!(p_unbounded.deferred.is_empty());
        prop_assert!(p_bounded.run_now.len() <= cap);

        let mut combined: Vec<ScheduledDrill> = p_bounded.run_now.clone();
        combined.extend(p_bounded.deferred.iter().cloned());
        prop_assert_eq!(&combined, &p_unbounded.run_now);
        prop_assert_eq!(&p_bounded.upcoming, &p_unbounded.upcoming);
        prop_assert_eq!(&p_bounded.deleted, &p_unbounded.deleted);

        // Verify due ordering: alarming first, then earliest due_at_secs, then world name.
        for pair in combined.windows(2) {
            let a = &pair[0];
            let b = &pair[1];
            prop_assert!(a.due_at_secs <= BASE_NOW);
            prop_assert!(b.due_at_secs <= BASE_NOW);
            let key_a = (std::cmp::Reverse(a.alarm), a.due_at_secs, a.world.as_str());
            let key_b = (std::cmp::Reverse(b.alarm), b.due_at_secs, b.world.as_str());
            prop_assert!(key_a <= key_b);
        }

        // Verify upcoming ordering: earliest due_at_secs > now_secs, then world name.
        for pair in p_bounded.upcoming.windows(2) {
            let a = &pair[0];
            let b = &pair[1];
            prop_assert!(a.due_at_secs > BASE_NOW);
            prop_assert!(b.due_at_secs > BASE_NOW);
            prop_assert!((a.due_at_secs, a.world.as_str()) <= (b.due_at_secs, b.world.as_str()));
        }

        // Verify next_run_at_secs contract.
        if p_bounded.is_idle() {
            prop_assert_eq!(
                p_bounded.next_run_at_secs(),
                p_bounded.upcoming.first().map(|d| d.due_at_secs)
            );
        } else {
            prop_assert_eq!(p_bounded.next_run_at_secs(), Some(BASE_NOW));
        }
    }

    #[test]
    fn prop_cadence_and_retry_exact_time_boundaries(
        interval_secs in 60u64..100_000,
        retry_secs in 30u64..50_000,
        alarm_max_age_secs in 120u64..200_000,
        pass_at in 1_000_000u64..10_000_000,
        fail_delta in 1u64..1_000,
    ) {
        let cadence = DrillCadence {
            interval_secs,
            retry_after_failure_secs: retry_secs,
            alarm_max_age_secs,
            max_per_run: None,
        };
        let worlds = vec!["alpha".to_owned()];

        // 1. Cadence boundary after a Pass.
        let pass_records = vec![make_drill("alpha", pass_at, DrillOutcome::Pass)];
        let due_pass = pass_at.saturating_add(interval_secs);

        let before_pass = plan_drills(&pass_records, &worlds, due_pass.saturating_sub(1), &cadence);
        prop_assert!(before_pass.is_idle());
        prop_assert_eq!(before_pass.upcoming.len(), 1);
        prop_assert_eq!(before_pass.upcoming[0].due_at_secs, due_pass);
        prop_assert_eq!(
            before_pass.upcoming[0].reason,
            DueReason::Cadence {
                last_pass_at_secs: pass_at,
            }
        );

        let at_pass = plan_drills(&pass_records, &worlds, due_pass, &cadence);
        prop_assert_eq!(at_pass.run_now.len(), 1);
        prop_assert_eq!(at_pass.run_now[0].due_at_secs, due_pass);

        // 2. RetryAfterFailure boundary when Fail happens strictly after Pass.
        let fail_at = pass_at.saturating_add(fail_delta);
        let fail_records = vec![
            make_drill("alpha", pass_at, DrillOutcome::Pass),
            make_drill("alpha", fail_at, DrillOutcome::Fail),
        ];
        let due_retry = fail_at.saturating_add(retry_secs);

        let before_retry = plan_drills(&fail_records, &worlds, due_retry.saturating_sub(1), &cadence);
        prop_assert!(before_retry.is_idle());
        prop_assert_eq!(before_retry.upcoming.len(), 1);
        prop_assert_eq!(before_retry.upcoming[0].due_at_secs, due_retry);
        prop_assert_eq!(
            before_retry.upcoming[0].reason,
            DueReason::RetryAfterFailure {
                failed_at_secs: fail_at,
            }
        );

        let at_retry = plan_drills(&fail_records, &worlds, due_retry, &cadence);
        prop_assert_eq!(at_retry.run_now.len(), 1);
        prop_assert_eq!(at_retry.run_now[0].due_at_secs, due_retry);
    }

    #[test]
    fn prop_saturating_addition_at_u64_max_and_json_tagging(
        pass_at in (u64::MAX - 1_000)..=u64::MAX,
        interval in (u64::MAX - 1_000)..=u64::MAX,
    ) {
        let cadence = DrillCadence {
            interval_secs: interval,
            retry_after_failure_secs: interval,
            alarm_max_age_secs: 600,
            max_per_run: None,
        };
        let records = vec![make_drill("edge", pass_at, DrillOutcome::Pass)];
        let worlds = vec!["edge".to_owned(), "fresh".to_owned()];
        let plan = plan_drills(&records, &worlds, pass_at, &cadence);

        let Ok(json_val) = serde_json::to_value(&plan) else {
            return Err(TestCaseError::fail("DrillPlan serialization failed"));
        };
        prop_assert_eq!(json_val["now_secs"].as_u64(), Some(pass_at));
        let Some(run_now_arr) = json_val["run_now"].as_array() else {
            return Err(TestCaseError::fail("run_now not serialized as array"));
        };
        prop_assert!(
            run_now_arr
                .iter()
                .any(|item| item["reason"]["reason"].as_str() == Some("never_drilled"))
        );
    }
}

#[test]
fn edge_case_max_per_run_zero_and_misconfigured_cadence_and_same_second_tie() {
    // 1. max_per_run = Some(0) defers all due worlds while next_run_at_secs() returns Some(now).
    let worlds = vec!["w1".to_owned(), "w2".to_owned()];
    let zero_cap = DrillCadence {
        max_per_run: Some(0),
        ..DrillCadence::default()
    };
    let plan_zero = plan_drills(&[], &worlds, BASE_NOW, &zero_cap);
    assert!(plan_zero.run_now.is_empty());
    assert_eq!(plan_zero.deferred.len(), 2);
    assert!(!plan_zero.is_idle());
    assert_eq!(plan_zero.next_run_at_secs(), Some(BASE_NOW));

    // 2. Cadence slower than alarm_max_age_secs puts an alarming world in `upcoming`.
    let slow_cadence = DrillCadence {
        interval_secs: 10_000,
        retry_after_failure_secs: 600,
        alarm_max_age_secs: 1_000,
        max_per_run: None,
    };
    let old_pass = vec![make_drill("slow", BASE_NOW - 5_000, DrillOutcome::Pass)];
    let plan_slow = plan_drills(&old_pass, &["slow".to_owned()], BASE_NOW, &slow_cadence);
    assert!(plan_slow.is_idle());
    assert!(plan_slow.has_alarms());
    assert_eq!(plan_slow.upcoming.len(), 1);
    assert!(plan_slow.upcoming[0].alarm);

    // 3. Same-second Pass + Fail tie: current `attempt > pass` guard chooses Cadence rather
    // than RetryAfterFailure (documented in PROPOSED_ISSUES.md).
    let tie_records = vec![
        make_drill("tie", BASE_NOW - 100, DrillOutcome::Pass),
        make_drill("tie", BASE_NOW - 100, DrillOutcome::Fail),
    ];
    let plan_tie = plan_drills(
        &tie_records,
        &["tie".to_owned()],
        BASE_NOW,
        &DrillCadence::default(),
    );
    assert_eq!(plan_tie.upcoming.len(), 1);
    assert_eq!(
        plan_tie.upcoming[0].reason,
        DueReason::Cadence {
            last_pass_at_secs: BASE_NOW - 100,
        }
    );
}
