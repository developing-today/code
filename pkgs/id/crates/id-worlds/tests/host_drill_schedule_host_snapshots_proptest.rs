//! Property-based tests for `host_drill_schedule` and `host_snapshots` (#20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};

use id_worlds::host_drill::{
    DeletionTombstone, DrillOutcome, DrillRecord, DrillRecordKind,
};
use id_worlds::host_drill_schedule::{DrillCadence, DueReason, plan_drills};
use id_worlds::host_snapshots::{
    MIN_SNAPSHOT_INTERVAL_SECS, SNAPSHOT_DIR_NAME, SNAPSHOT_TICK_SECS, SnapshotPolicy, SnapshotRun,
    SnapshotSet, SnapshotUsage, is_due, parse_duration_secs, parse_set_name, prune_plan,
    replaces_previous, set_file_name, world_snapshot_dir,
};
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

fn make_set(at_secs: u64, entries: u64, bytes: u64) -> SnapshotSet {
    SnapshotSet {
        world: "world-a".to_owned(),
        path: PathBuf::from(set_file_name(at_secs, entries)),
        at_secs,
        entries,
        bytes,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_plan_drills_dedup_permutation_and_cap_partition_invariants(
        now_secs in 10_000_000u64..=1_900_000_000,
        pass_age in 1u64..=600_000,
        fail_age in 1u64..=20_000,
        cap in proptest::option::of(0usize..=4),
    ) {
        let cadence = DrillCadence {
            max_per_run: cap,
            ..DrillCadence::default()
        };
        let worlds = vec![
            "w-never".to_owned(),
            "w-pass".to_owned(),
            "w-fail".to_owned(),
            "w-deleted".to_owned(),
        ];
        let records = vec![
            make_drill("w-pass", now_secs - pass_age, DrillOutcome::Pass),
            make_drill("w-fail", now_secs - fail_age, DrillOutcome::Fail),
            make_tombstone("w-deleted", now_secs - 10),
        ];

        let plan = plan_drills(&records, &worlds, now_secs, &cadence);

        // Permutation + duplicate invariance on `worlds`.
        let mut shuffled = worlds.clone();
        shuffled.reverse();
        shuffled.push("w-pass".to_owned());
        shuffled.push("w-deleted".to_owned());
        let plan_shuffled = plan_drills(&records, &shuffled, now_secs, &cadence);
        prop_assert_eq!(&plan, &plan_shuffled);

        // Deleted worlds never enter active buckets.
        prop_assert_eq!(&plan.deleted, &vec!["w-deleted".to_owned()]);
        prop_assert_eq!(plan.total_active_worlds(), 3);
        prop_assert_eq!(plan.due_count(), plan.run_now.len() + plan.deferred.len());
        prop_assert_eq!(plan.is_idle(), plan.due_count() == 0);
        prop_assert_eq!(plan.has_alarms(), plan.alarm_count() > 0);

        if let Some(limit) = cap {
            prop_assert!(plan.run_now.len() <= limit);
        } else {
            prop_assert!(plan.deferred.is_empty());
        }

        if plan.is_idle() {
            prop_assert_eq!(
                plan.next_run_at_secs(),
                plan.upcoming.first().map(|d| d.due_at_secs)
            );
        } else {
            prop_assert_eq!(plan.next_run_at_secs(), Some(now_secs));
        }

        // Combined due list must order alarming worlds before non-alarming ones.
        let combined_due: Vec<_> = plan.run_now.iter().chain(&plan.deferred).collect();
        for pair in combined_due.windows(2) {
            prop_assert!(pair[0].alarm >= pair[1].alarm);
            if pair[0].alarm == pair[1].alarm {
                prop_assert!(
                    (pair[0].due_at_secs, &pair[0].world)
                        <= (pair[1].due_at_secs, &pair[1].world)
                );
            }
        }
        for pair in plan.upcoming.windows(2) {
            prop_assert!(
                (pair[0].due_at_secs, &pair[0].world)
                    <= (pair[1].due_at_secs, &pair[1].world)
            );
        }
    }

    #[test]
    fn prop_plan_drills_due_reason_classification_never_retry_and_cadence(
        now_secs in 10_000_000u64..=1_900_000_000,
        interval_secs in 1_000u64..=100_000,
        retry_secs in 60u64..=3_600,
        pass_ago in 100u64..=50_000,
        fail_ago in 1u64..=99,
    ) {
        let cadence = DrillCadence {
            interval_secs,
            retry_after_failure_secs: retry_secs,
            alarm_max_age_secs: interval_secs * 2,
            max_per_run: None,
        };
        let t_pass = now_secs - pass_ago;
        let t_fail = now_secs - fail_ago;
        let records = vec![
            make_drill("cadence", t_pass, DrillOutcome::Pass),
            make_drill("retry", t_pass, DrillOutcome::Pass),
            make_drill("retry", t_fail, DrillOutcome::Fail),
        ];
        let worlds = vec![
            "never".to_owned(),
            "cadence".to_owned(),
            "retry".to_owned(),
        ];
        let plan = plan_drills(&records, &worlds, now_secs, &cadence);
        let all: Vec<_> = plan
            .run_now
            .iter()
            .chain(&plan.deferred)
            .chain(&plan.upcoming)
            .collect();

        let never = all.iter().find(|d| d.world == "never").expect("never");
        prop_assert_eq!(never.reason, DueReason::NeverDrilled);
        prop_assert_eq!(never.due_at_secs, now_secs);
        prop_assert!(never.alarm);

        let retry = all.iter().find(|d| d.world == "retry").expect("retry");
        prop_assert_eq!(retry.reason, DueReason::RetryAfterFailure { failed_at_secs: t_fail });
        prop_assert_eq!(retry.due_at_secs, t_fail.saturating_add(retry_secs));

        let cad = all.iter().find(|d| d.world == "cadence").expect("cadence");
        prop_assert_eq!(cad.reason, DueReason::Cadence { last_pass_at_secs: t_pass });
        prop_assert_eq!(cad.due_at_secs, t_pass.saturating_add(interval_secs));
    }

    #[test]
    fn prop_snapshot_policy_validation_and_json_roundtrip(
        every_secs in MIN_SNAPSHOT_INTERVAL_SECS..=86_400,
        keep in 1u32..=128,
        max_age in proptest::option::of(1u64..=10_000_000),
        too_short in 1u64..MIN_SNAPSHOT_INTERVAL_SECS,
    ) {
        prop_assert!(!SnapshotPolicy::OFF.is_on());
        prop_assert!(SnapshotPolicy::OFF.validate().is_ok());

        let valid = SnapshotPolicy {
            every_secs,
            keep,
            max_age_secs: max_age,
        };
        prop_assert!(valid.is_on());
        prop_assert!(valid.validate().is_ok());

        let json = serde_json::to_string(&valid).expect("serialize policy");
        let back: SnapshotPolicy = serde_json::from_str(&json).expect("deserialize policy");
        prop_assert_eq!(back, valid);

        // Invalid active policies must be rejected.
        prop_assert!(SnapshotPolicy { every_secs: too_short, keep, max_age_secs: max_age }.validate().is_err(), "too-short interval must be rejected");
        prop_assert!(SnapshotPolicy { every_secs, keep: 0, max_age_secs: max_age }.validate().is_err(), "zero keep must be rejected");
        prop_assert!(SnapshotPolicy { every_secs, keep, max_age_secs: Some(0) }.validate().is_err(), "zero max_age must be rejected");
        prop_assert!(!SNAPSHOT_DIR_NAME.is_empty());
        prop_assert!(SNAPSHOT_TICK_SECS >= 1);
    }

    #[test]
    fn prop_set_file_name_roundtrip_lex_order_and_world_dir_guard(
        at1 in 0u64..=1_000_000_000,
        delta in 1u64..=1_000_000_000,
        entries1 in any::<u64>(),
        entries2 in any::<u64>(),
        plain_world in "[a-z][a-z0-9_-]{1,20}",
    ) {
        let at2 = at1 + delta;
        let name1 = set_file_name(at1, entries1);
        let name2 = set_file_name(at2, entries2);
        prop_assert_eq!(parse_set_name(&name1), Some((at1, entries1)));
        prop_assert_eq!(parse_set_name(&name2), Some((at2, entries2)));
        prop_assert!(name1 < name2);

        let root = Path::new("/tmp/snap-root");
        let joined = world_snapshot_dir(root, &plain_world).expect("plain world name");
        prop_assert_eq!(joined, root.join(&plain_world));

        for bad in ["", ".", "..", "../escape", "a/b", "a\\b", "bad\0name"] {
            prop_assert!(world_snapshot_dir(root, bad).is_err());
        }
    }

    #[test]
    fn prop_prune_plan_never_prunes_newest_and_respects_keep_and_max_age(
        count in 1usize..=10,
        keep in 1u32..=6,
        step in 100u64..=5_000,
        max_age in proptest::option::of(50u64..=20_000),
        digest_a in "[0-9a-f]{16}",
        digest_b in "[0-9a-f]{16}",
    ) {
        let base_t = 1_700_000_000u64;
        let sets: Vec<SnapshotSet> = (0..count)
            .map(|i| make_set(base_t + (i as u64) * step, (i as u64) + 1, 128))
            .collect();
        let now_secs = base_t + (count as u64) * step + 10_000;
        let policy = SnapshotPolicy {
            every_secs: MIN_SNAPSHOT_INTERVAL_SECS,
            keep,
            max_age_secs: max_age,
        };

        // OFF policy never prunes and is never due.
        prop_assert!(prune_plan(&sets, &SnapshotPolicy::OFF, now_secs).is_empty());
        prop_assert!(!is_due(&SnapshotPolicy::OFF, sets.last(), now_secs));
        prop_assert!(is_due(&policy, None, now_secs));

        let pruned = prune_plan(&sets, &policy, now_secs);
        let newest = sets.last().expect("non-empty sets");
        prop_assert!(!pruned.contains(newest));

        if max_age.is_none() {
            let kept = sets.len() - pruned.len();
            prop_assert_eq!(kept, sets.len().min(keep as usize));
        }

        // replaces_previous digest and entry-count rules.
        prop_assert!(!replaces_previous(10, Some(&digest_a), 11, &digest_a));
        prop_assert!(replaces_previous(10, Some(&digest_a), 10, &digest_a));
        prop_assert!(replaces_previous(10, None, 10, &digest_a));
        if digest_a != digest_b {
            prop_assert!(!replaces_previous(10, Some(&digest_a), 10, &digest_b));
        }
    }

    #[test]
    fn prop_parse_duration_secs_units_and_usage_run_saturating_math(
        n in 0u64..=100_000,
        unit_idx in 0u8..5,
        a_sets in any::<u64>(),
        a_bytes in any::<u64>(),
        b_sets in any::<u64>(),
        b_bytes in any::<u64>(),
    ) {
        let (suffix, mult) = match unit_idx {
            0 => ("", 1u64),
            1 => ("s", 1u64),
            2 => ("m", 60u64),
            3 => ("h", 3_600u64),
            _ => ("d", 86_400u64),
        };
        let parsed = parse_duration_secs(&format!(" {n}{suffix} ")).expect("valid duration");
        prop_assert_eq!(parsed, n * mult);
        prop_assert!(parse_duration_secs(&format!("{n}w")).is_err(), "unknown unit w must be rejected");

        let u1 = SnapshotUsage { sets: a_sets, bytes: a_bytes };
        let u2 = SnapshotUsage { sets: b_sets, bytes: b_bytes };
        let sum = u1.saturating_add(u2);
        prop_assert_eq!(sum.sets, a_sets.saturating_add(b_sets));
        prop_assert_eq!(sum.bytes, a_bytes.saturating_add(b_bytes));
        prop_assert_eq!(u1.is_empty(), a_sets == 0);

        let mut run = SnapshotRun::default();
        prop_assert!(run.is_empty());
        prop_assert!(!run.has_failures());
        run.taken.push(make_set(1, 1, a_bytes));
        run.taken.push(make_set(2, 2, b_bytes));
        prop_assert_eq!(run.bytes_taken(), a_bytes.saturating_add(b_bytes));
        run.removed.push(make_set(1, 1, a_bytes));
        prop_assert_eq!(run.bytes_removed(), a_bytes);
        prop_assert!(!run.is_empty());
    }
}
