//! Cross-module property-based tests for `host_drill`,
//! `host_drill_schedule`, and `host_snapshots`.
//!
//! Refs #20785.

use std::path::PathBuf;

use id_worlds::host_drill::{
    DEFAULT_DRILL_MAX_AGE_SECS, DrillOutcome, DrillRecord, DrillRecordKind, WorldTombstone,
    drill_freshness, tombstone_for,
};
use id_worlds::host_drill_schedule::{DrillCadence, plan_drills};
use id_worlds::host_snapshots::{
    MIN_SNAPSHOT_INTERVAL_SECS, SnapshotPolicy, SnapshotSet, SnapshotUsage, is_due,
    parse_duration_secs, parse_set_name, prune_plan, replaces_previous, set_file_name,
};
use proptest::prelude::*;

fn make_drill_record(world: &str, at_secs: u64, outcome: DrillOutcome) -> DrillRecord {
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
        export_entries: Some(1),
        error: None,
    }
}

fn world_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,14}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_drill_freshness_permutation_invariance_and_future_clock_guard(
        world in world_name_strategy(),
        now_secs in 10_000_u64..1_000_000,
        pass_age in 0_u64..5_000,
        fail_age in 0_u64..5_000,
        future_delta in 1_u64..5_000,
        max_age_secs in 1_u64..10_000,
    ) {
        let pass_rec = make_drill_record(&world, now_secs - pass_age, DrillOutcome::Pass);
        let fail_rec = make_drill_record(&world, now_secs - fail_age, DrillOutcome::Fail);
        let future_pass = make_drill_record(
            &world,
            now_secs.saturating_add(future_delta),
            DrillOutcome::Pass,
        );

        let f_fwd = drill_freshness(
            &[pass_rec.clone(), fail_rec.clone(), future_pass.clone()],
            &world,
            now_secs,
            max_age_secs,
        );
        let f_rev = drill_freshness(
            &[future_pass, fail_rec, pass_rec],
            &world,
            now_secs,
            max_age_secs,
        );
        prop_assert_eq!(&f_fwd, &f_rev);
        prop_assert_eq!(f_fwd.last_pass_at_secs, Some(now_secs - pass_age));
        prop_assert_eq!(f_fwd.fresh, pass_age <= max_age_secs);
        prop_assert!(!f_fwd.deleted);
    }

    #[test]
    fn prop_world_tombstone_export_head_refusal_boundary(
        world in world_name_strategy(),
        del_head in 1_u64..10_000,
        export_head in 0_u64..20_000,
        at_secs in 1_u64..1_000_000,
    ) {
        let tomb = WorldTombstone {
            world: world.clone(),
            at_secs,
            journal_head: del_head,
            journal_digest: "ab".repeat(32),
        };
        prop_assert_eq!(tomb.covers_export_head(export_head), export_head <= del_head);

        let rec = DrillRecord::deletion_tombstone(&tomb);
        let found = tombstone_for(&[rec.clone()], &world);
        prop_assert_eq!(found, Some(tomb));

        let freshness = drill_freshness(&[rec], &world, at_secs.saturating_add(100), DEFAULT_DRILL_MAX_AGE_SECS);
        prop_assert!(freshness.deleted);
        prop_assert_eq!(freshness.tombstone_at_secs, Some(at_secs));
    }

    #[test]
    fn prop_plan_drills_dedup_max_per_run_and_tombstone_exclusion(
        worlds in prop::collection::vec(world_name_strategy(), 1..10),
        max_per_run in 1_usize..5,
        now_secs in 100_000_u64..1_000_000,
    ) {
        let mut duplicated = worlds.clone();
        duplicated.extend(worlds.iter().cloned());
        let mut reversed = duplicated.clone();
        reversed.reverse();

        let deleted_world = worlds[0].clone();
        let tomb = WorldTombstone {
            world: deleted_world.clone(),
            at_secs: now_secs - 10,
            journal_head: 5,
            journal_digest: "cd".repeat(32),
        };
        let records = vec![DrillRecord::deletion_tombstone(&tomb)];

        let cadence = DrillCadence {
            max_per_run: Some(max_per_run),
            ..DrillCadence::default()
        };
        let plan_a = plan_drills(&records, &duplicated, now_secs, &cadence);
        let plan_b = plan_drills(&records, &reversed, now_secs, &cadence);
        prop_assert_eq!(&plan_a, &plan_b);
        prop_assert!(plan_a.run_now.len() <= max_per_run);
        prop_assert_eq!(plan_a.due_count(), plan_a.run_now.len() + plan_a.deferred.len());
        prop_assert_eq!(
            plan_a.total_active_worlds(),
            plan_a.run_now.len() + plan_a.deferred.len() + plan_a.upcoming.len()
        );
        prop_assert!(plan_a.deleted.contains(&deleted_world));
        prop_assert!(plan_a.run_now.iter().all(|d| d.world != deleted_world));
        prop_assert!(plan_a.deferred.iter().all(|d| d.world != deleted_world));
        prop_assert!(plan_a.upcoming.iter().all(|d| d.world != deleted_world));
    }

    #[test]
    fn prop_snapshot_set_name_roundtrip_and_lexicographic_ordering(
        t1 in 0_u64..10_000_000,
        t2 in 0_u64..10_000_000,
        e1 in 0_u64..10_000,
        e2 in 0_u64..10_000,
        minutes in 1_u64..1_000,
    ) {
        let n1 = set_file_name(t1, e1);
        let n2 = set_file_name(t2, e2);
        prop_assert_eq!(parse_set_name(&n1), Some((t1, e1)));
        prop_assert_eq!(parse_set_name(&n2), Some((t2, e2)));
        prop_assert_eq!(n1.cmp(&n2), (t1, e1).cmp(&(t2, e2)));
        prop_assert_eq!(parse_set_name("not-a-snapshot.txt"), None);

        let parsed_min = parse_duration_secs(&format!("{minutes}m"))
            .map_err(|err| TestCaseError::fail(format!("parse_duration_secs failed: {err}")))?;
        prop_assert_eq!(parsed_min, minutes * 60);
        prop_assert!(parse_duration_secs("10w").is_err());

        let u = SnapshotUsage { sets: 1, bytes: 100 }.saturating_add(SnapshotUsage { sets: 2, bytes: 250 });
        prop_assert_eq!(u, SnapshotUsage { sets: 3, bytes: 350 });
        prop_assert!(!u.is_empty());
    }

    #[test]
    fn prop_snapshot_prune_plan_never_drops_newest_and_respects_policy(
        count in 1_usize..12,
        keep in 1_u32..6,
        every_secs in MIN_SNAPSHOT_INTERVAL_SECS..3_600,
        max_age in 60_u64..10_000,
    ) {
        let policy = SnapshotPolicy {
            every_secs,
            keep,
            max_age_secs: Some(max_age),
        };
        policy
            .validate()
            .map_err(|err| TestCaseError::fail(format!("valid policy rejected: {err}")))?;
        prop_assert!(SnapshotPolicy::OFF.validate().is_ok());
        prop_assert!(!is_due(&SnapshotPolicy::OFF, None, 1_000));
        prop_assert!(is_due(&policy, None, 1_000));

        let sets: Vec<SnapshotSet> = (0..count)
            .map(|i| {
                let at = 1_000_u64 + (i as u64) * 500;
                SnapshotSet {
                    world: "world-snap".to_owned(),
                    path: PathBuf::from(set_file_name(at, (i + 1) as u64)),
                    at_secs: at,
                    entries: (i + 1) as u64,
                    bytes: 128,
                }
            })
            .collect();

        let now_secs = sets.last().map_or(1_000, |s| s.at_secs + max_age + 1_000);
        let plan = prune_plan(&sets, &policy, now_secs);
        if let Some(newest) = sets.last() {
            prop_assert!(!plan.contains(newest));
        }
        prop_assert!(prune_plan(&sets, &SnapshotPolicy::OFF, now_secs).is_empty());
        prop_assert!(replaces_previous(10, Some("abc"), 10, "abc"));
        prop_assert!(!replaces_previous(10, Some("abc"), 10, "def"));
        prop_assert!(!replaces_previous(10, Some("abc"), 11, "abc"));
    }
}
