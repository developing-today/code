//! ABI.md drift audit (Run 267, 2027-01-02T08:03:41Z, model: Gemini [generic]):
//! Pure Rust host-side cross-module property test covering `host_drill`, `host_drill_schedule`, and `host_snapshots`.
//! Verified zero FFI exports or Roc platform ABI symbols (`roc-web-wasm`/`roc-world` ABI.md); no code drift.
//!
//! Cross-module property-based integration tests for `host_drill`,
//! `host_drill_schedule`, and `host_snapshots` (Refs #20785).

use std::path::PathBuf;

use id_worlds::host_drill::{
    DeletionTombstone, DrillOutcome, DrillRecord, DrillRecordKind, ReplayFingerprint,
    WorldTombstone,
};
use id_worlds::host_drill_schedule::{DrillCadence, plan_drills};
use id_worlds::host_snapshots::{
    MIN_SNAPSHOT_INTERVAL_SECS, SnapshotPolicy, SnapshotSet, is_due, parse_set_name, prune_plan,
    set_file_name,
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

fn make_tombstone_record(world: &str, at_secs: u64, journal_head: u64) -> DrillRecord {
    DrillRecord {
        kind: DrillRecordKind::Tombstone,
        tombstone: Some(DeletionTombstone {
            journal_head,
            journal_digest: "00".repeat(32),
        }),
        at_secs,
        world: world.to_owned(),
        outcome: DrillOutcome::Pass,
        stage: "delete".to_owned(),
        source: None,
        restored: None,
        journal_identical: true,
        mismatches: Vec::new(),
        export_entries: Some(journal_head),
        error: None,
    }
}

proptest! {
    #[test]
    fn replay_fingerprint_diff_is_symmetric_sorted_and_empty_iff_equal(
        s1 in any::<u64>(),
        j1 in any::<u64>(),
        r1 in any::<u64>(),
        m1 in prop::option::of("[a-f0-9]{8}"),
        e1 in prop::option::of("[a-z ]{4,12}"),
        s2 in any::<u64>(),
        j2 in any::<u64>(),
        r2 in any::<u64>(),
        m2 in prop::option::of("[a-f0-9]{8}"),
        e2 in prop::option::of("[a-z ]{4,12}"),
    ) {
        let a = ReplayFingerprint {
            sequence: s1,
            journal_entries: j1,
            replayed_inputs: r1,
            module_hash: m1,
            program_error: e1,
        };
        let b = ReplayFingerprint {
            sequence: s2,
            journal_entries: j2,
            replayed_inputs: r2,
            module_hash: m2,
            program_error: e2,
        };

        let ab = a.diff(&b);
        let ba = b.diff(&a);
        prop_assert_eq!(&ab, &ba);
        prop_assert_eq!(ab.is_empty(), a == b);

        let mut sorted = ab.clone();
        sorted.sort();
        prop_assert_eq!(ab, sorted);
    }

    #[test]
    fn world_tombstone_covers_export_head_monotonic_boundary(
        deleted_head in 0_u64..100_000,
        export_head in 0_u64..100_000,
        at_secs in 1_000_u64..10_000_000,
    ) {
        let tomb = WorldTombstone {
            world: "world-alpha".to_owned(),
            at_secs,
            journal_head: deleted_head,
            journal_digest: "ab".repeat(32),
        };
        prop_assert_eq!(tomb.covers_export_head(export_head), export_head <= deleted_head);
    }

    #[test]
    fn plan_drills_deduplicates_worlds_excludes_tombstones_and_honors_max_per_run(
        now_secs in 500_000_u64..1_000_000,
        cap in 1_usize..4,
        pass_age in 0_u64..400_000,
    ) {
        let cadence = DrillCadence {
            interval_secs: 100_000,
            retry_after_failure_secs: 3_600,
            alarm_max_age_secs: 200_000,
            max_per_run: Some(cap),
        };
        let worlds = vec![
            "w-never".to_owned(),
            "w-never".to_owned(),
            "w-pass".to_owned(),
            "w-fail".to_owned(),
            "w-dead".to_owned(),
        ];
        let records = vec![
            make_drill_record("w-pass", now_secs.saturating_sub(pass_age), DrillOutcome::Pass),
            make_drill_record("w-fail", now_secs.saturating_sub(7_200), DrillOutcome::Fail),
            make_tombstone_record("w-dead", now_secs.saturating_sub(1_000), 42),
        ];

        let plan = plan_drills(&records, &worlds, now_secs, &cadence);
        prop_assert_eq!(plan.deleted.as_slice(), &["w-dead".to_owned()]);
        prop_assert_eq!(plan.total_active_worlds(), 3);
        prop_assert!(plan.run_now.len() <= cap);
        prop_assert_eq!(plan.due_count(), plan.run_now.len() + plan.deferred.len());
        if !plan.is_idle() {
            prop_assert_eq!(plan.next_run_at_secs(), Some(now_secs));
        }

        let due_combined: Vec<bool> = plan
            .run_now
            .iter()
            .chain(&plan.deferred)
            .map(|d| d.alarm)
            .collect();
        for pair in due_combined.windows(2) {
            prop_assert!(pair[0] >= pair[1]);
        }
    }

    #[test]
    fn snapshot_set_file_name_round_trips_and_preserves_lexicographical_time_order(
        t1 in 0_u64..10_000_000_000,
        dt in 1_u64..10_000_000,
        e1 in any::<u64>(),
        e2 in any::<u64>(),
    ) {
        let t2 = t1.saturating_add(dt);
        let n1 = set_file_name(t1, e1);
        let n2 = set_file_name(t2, e2);

        prop_assert_eq!(parse_set_name(&n1), Some((t1, e1)));
        prop_assert_eq!(parse_set_name(&n2), Some((t2, e2)));
        prop_assert!(n1 < n2);
        prop_assert_eq!(parse_set_name("not-a-snapshot.txt"), None);
    }

    #[test]
    fn snapshot_policy_validate_is_due_and_prune_plan_never_prunes_newest(
        every_secs in 0_u64..600,
        keep in 0_u32..5,
        max_age in prop::option::of(0_u64..1_000),
        count in 1_usize..8,
        now_secs in 10_000_u64..100_000,
    ) {
        let policy = SnapshotPolicy {
            every_secs,
            keep,
            max_age_secs: max_age,
        };
        let valid = policy.validate().is_ok();
        let expected_valid = every_secs == 0
            || (every_secs >= MIN_SNAPSHOT_INTERVAL_SECS && keep >= 1 && max_age != Some(0));
        prop_assert_eq!(valid, expected_valid);

        prop_assert!(!is_due(&SnapshotPolicy::OFF, None, now_secs));

        let sets: Vec<SnapshotSet> = (0..count)
            .map(|i| {
                let idx = u64::try_from(i).unwrap_or(0);
                SnapshotSet {
                    world: "w-snap".to_owned(),
                    path: PathBuf::from(format!("set-{i}.idexport")),
                    at_secs: 1_000 + idx * 500,
                    entries: idx + 1,
                    bytes: 128,
                }
            })
            .collect();

        let to_prune = prune_plan(&sets, &policy, now_secs);
        if let Some(newest) = sets.last() {
            prop_assert!(!to_prune.iter().any(|s| s == newest));
        }
        if !policy.is_on() {
            prop_assert!(to_prune.is_empty());
        }
    }
}
