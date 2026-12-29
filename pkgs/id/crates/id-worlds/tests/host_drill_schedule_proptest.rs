//! Property-based integration tests for `id_worlds::host_drill_schedule`.

use std::time::Instant;

use id_worlds::host_drill::{DeletionTombstone, DrillOutcome, DrillRecord, DrillRecordKind};
use id_worlds::host_drill_schedule::{DrillCadence, DueReason, ScheduledDrill, plan_drills};
use proptest::prelude::*;

fn arb_world_name() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("alpha".to_owned()),
        Just("beta".to_owned()),
        Just("gamma".to_owned()),
        Just("delta".to_owned()),
        Just("epsilon".to_owned()),
        Just("zeta".to_owned()),
    ]
}

fn arb_record() -> impl Strategy<Value = DrillRecord> {
    (arb_world_name(), any::<u64>(), 0u8..3u8).prop_map(|(world, at_secs, tag)| match tag {
        0 => DrillRecord {
            kind: DrillRecordKind::Drill,
            tombstone: None,
            at_secs,
            world,
            outcome: DrillOutcome::Pass,
            stage: "compare".to_owned(),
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
            stage: "compare".to_owned(),
            source: None,
            restored: None,
            journal_identical: false,
            mismatches: Vec::new(),
            export_entries: None,
            error: Some("drill failed".to_owned()),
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
            stage: "tombstone".to_owned(),
            source: None,
            restored: None,
            journal_identical: true,
            mismatches: Vec::new(),
            export_entries: None,
            error: None,
        },
    })
}

fn arb_cadence() -> impl Strategy<Value = DrillCadence> {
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

proptest! {
    #[test]
    fn capped_plan_preserves_exact_uncapped_due_sequence(
        records in prop::collection::vec(arb_record(), 0..24),
        worlds in prop::collection::vec(arb_world_name(), 0..16),
        now_secs in any::<u64>(),
        cadence in arb_cadence(),
    ) {
        let uncapped_cadence = DrillCadence {
            max_per_run: None,
            ..cadence
        };
        let uncapped = plan_drills(&records, &worlds, now_secs, &uncapped_cadence);
        let capped = plan_drills(&records, &worlds, now_secs, &cadence);

        prop_assert!(uncapped.deferred.is_empty());
        prop_assert_eq!(&capped.upcoming, &uncapped.upcoming);
        prop_assert_eq!(&capped.deleted, &uncapped.deleted);

        let mut combined_due: Vec<ScheduledDrill> = capped.run_now.clone();
        combined_due.extend(capped.deferred.clone());
        prop_assert_eq!(combined_due, uncapped.run_now);
    }

    #[test]
    fn summary_helpers_agree_with_plan_vectors(
        records in prop::collection::vec(arb_record(), 0..24),
        worlds in prop::collection::vec(arb_world_name(), 0..16),
        now_secs in any::<u64>(),
        cadence in arb_cadence(),
    ) {
        let plan = plan_drills(&records, &worlds, now_secs, &cadence);

        prop_assert_eq!(plan.due_count(), plan.run_now.len() + plan.deferred.len());
        prop_assert_eq!(
            plan.total_active_worlds(),
            plan.run_now.len() + plan.deferred.len() + plan.upcoming.len()
        );
        prop_assert_eq!(plan.is_idle(), plan.due_count() == 0);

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

    #[test]
    fn json_serialization_emits_valid_tagged_due_reasons(
        records in prop::collection::vec(arb_record(), 0..16),
        worlds in prop::collection::vec(arb_world_name(), 0..12),
        now_secs in any::<u64>(),
        cadence in arb_cadence(),
    ) {
        let plan = plan_drills(&records, &worlds, now_secs, &cadence);
        let json = serde_json::to_value(&plan)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        prop_assert_eq!(json["now_secs"].as_u64(), Some(now_secs));

        for (bucket, drills) in [
            ("run_now", &plan.run_now),
            ("deferred", &plan.deferred),
            ("upcoming", &plan.upcoming),
        ] {
            let arr = json[bucket]
                .as_array()
                .ok_or_else(|| TestCaseError::fail("bucket must serialize as JSON array"))?;
            prop_assert_eq!(arr.len(), drills.len());
            for (item, drill) in arr.iter().zip(drills.iter()) {
                let expected_tag = match drill.reason {
                    DueReason::NeverDrilled => "never_drilled",
                    DueReason::RetryAfterFailure { .. } => "retry_after_failure",
                    DueReason::Cadence { .. } => "cadence",
                };
                prop_assert_eq!(item["reason"]["reason"].as_str(), Some(expected_tag));
            }
        }
    }
}

#[test]
fn plan_drills_handles_many_worlds_within_budget() {
    let now = 1_800_000_000u64;
    let worlds: Vec<String> = (0..120).map(|i| format!("world-{i:03}")).collect();
    let records: Vec<DrillRecord> = worlds
        .iter()
        .enumerate()
        .map(|(i, world)| DrillRecord {
            kind: DrillRecordKind::Drill,
            tombstone: None,
            at_secs: now.saturating_sub((i as u64) * 3_600),
            world: world.clone(),
            outcome: if i % 5 == 0 {
                DrillOutcome::Fail
            } else {
                DrillOutcome::Pass
            },
            stage: "compare".to_owned(),
            source: None,
            restored: None,
            journal_identical: i % 5 != 0,
            mismatches: Vec::new(),
            export_entries: None,
            error: None,
        })
        .collect();
    let start = Instant::now();
    let plan = plan_drills(&records, &worlds, now, &DrillCadence::default());
    assert_eq!(plan.total_active_worlds(), worlds.len());
    assert!(
        start.elapsed().as_secs() < 5,
        "planning 120 worlds should stay well within 5s"
    );
}
