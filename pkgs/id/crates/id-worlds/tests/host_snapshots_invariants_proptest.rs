//! Property-based invariants for `id_worlds::host_snapshots` (Refs #20785).

use std::path::PathBuf;

use id_worlds::host_snapshots::{
    MIN_SNAPSHOT_INTERVAL_SECS, SnapshotPolicy, SnapshotRun, SnapshotSet, SnapshotUsage, is_due,
    parse_duration_secs, parse_set_name, prune_plan, replaces_previous, set_file_name,
    world_snapshot_dir,
};
use proptest::prelude::*;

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
    #[test]
    fn set_file_name_round_trips_and_orders_lexicographically(
        at1 in any::<u64>(),
        e1 in any::<u64>(),
        at2 in any::<u64>(),
        e2 in any::<u64>(),
    ) {
        let n1 = set_file_name(at1, e1);
        let n2 = set_file_name(at2, e2);
        prop_assert_eq!(parse_set_name(&n1), Some((at1, e1)));
        prop_assert_eq!(parse_set_name(&n2), Some((at2, e2)));
        prop_assert_eq!(n1.cmp(&n2), (at1, e1).cmp(&(at2, e2)));
        prop_assert_eq!(parse_set_name("not-a-snapshot.idexport"), None);
    }

    #[test]
    fn policy_validation_and_due_invariants(
        every_secs in any::<u64>(),
        keep in any::<u32>(),
        max_age_secs in proptest::option::of(any::<u64>()),
        now_secs in any::<u64>(),
        last_secs in any::<u64>(),
    ) {
        let policy = SnapshotPolicy {
            every_secs,
            keep,
            max_age_secs,
        };
        let valid = policy.validate().is_ok();
        let expected_valid = every_secs == 0
            || (every_secs >= MIN_SNAPSHOT_INTERVAL_SECS && keep >= 1 && max_age_secs != Some(0));
        prop_assert_eq!(valid, expected_valid);

        let newest = make_set(last_secs, 1, 10);
        if every_secs == 0 {
            prop_assert!(!is_due(&policy, None, now_secs));
            prop_assert!(!is_due(&policy, Some(&newest), now_secs));
        } else {
            prop_assert!(is_due(&policy, None, now_secs));
            prop_assert_eq!(
                is_due(&policy, Some(&newest), now_secs),
                now_secs.saturating_sub(last_secs) >= every_secs
            );
        }
    }

    #[test]
    fn prune_plan_never_removes_newest_set(
        times in prop::collection::vec(any::<u64>(), 0..12),
        every_secs in MIN_SNAPSHOT_INTERVAL_SECS..10_000,
        keep in 1_u32..10,
        max_age_secs in proptest::option::of(1_u64..10_000),
        now_secs in any::<u64>(),
    ) {
        let mut sorted = times;
        sorted.sort_unstable();
        let sets: Vec<SnapshotSet> = sorted
            .iter()
            .enumerate()
            .map(|(i, &t)| make_set(t, u64::try_from(i).unwrap_or(u64::MAX), 100))
            .collect();
        let policy = SnapshotPolicy {
            every_secs,
            keep,
            max_age_secs,
        };
        let plan = prune_plan(&sets, &policy, now_secs);
        if let Some(newest) = sets.last() {
            prop_assert!(!plan.iter().any(|s| s.path == newest.path));
        } else {
            prop_assert!(plan.is_empty());
        }
        prop_assert!(prune_plan(&sets, &SnapshotPolicy::OFF, now_secs).is_empty());
    }

    #[test]
    fn usage_and_run_saturating_totals_and_replaces_previous(
        a_sets in any::<u64>(),
        a_bytes in any::<u64>(),
        b_sets in any::<u64>(),
        b_bytes in any::<u64>(),
        prev_entries in any::<u64>(),
        new_entries in any::<u64>(),
        d1 in "[a-f0-9]{0,8}",
        d2 in "[a-f0-9]{0,8}",
    ) {
        let a = SnapshotUsage { sets: a_sets, bytes: a_bytes };
        let b = SnapshotUsage { sets: b_sets, bytes: b_bytes };
        let sum = a.saturating_add(b);
        prop_assert_eq!(sum.sets, a_sets.saturating_add(b_sets));
        prop_assert_eq!(sum.bytes, a_bytes.saturating_add(b_bytes));
        prop_assert_eq!(a.is_empty(), a_sets == 0);

        let run = SnapshotRun::default();
        prop_assert!(run.is_empty());
        prop_assert!(!run.has_failures());
        prop_assert_eq!(run.bytes_taken(), 0);
        prop_assert_eq!(run.bytes_removed(), 0);

        if prev_entries != new_entries {
            prop_assert!(!replaces_previous(prev_entries, Some(&d1), new_entries, &d2));
        } else if !d1.is_empty() && !d2.is_empty() {
            prop_assert_eq!(replaces_previous(prev_entries, Some(&d1), new_entries, &d2), d1 == d2);
        } else {
            prop_assert!(replaces_previous(prev_entries, Some(&d1), new_entries, &d2));
        }
    }

    #[test]
    fn parse_duration_and_world_dir_reject_invalid_inputs(
        secs in 0_u64..1_000_000,
    ) {
        prop_assert_eq!(parse_duration_secs(&format!("{secs}")).ok(), Some(secs));
        prop_assert_eq!(parse_duration_secs(&format!("{secs}s")).ok(), Some(secs));
        prop_assert_eq!(parse_duration_secs(&format!("{secs}m")).ok(), secs.checked_mul(60));
        prop_assert_eq!(parse_duration_secs(&format!("{secs}h")).ok(), secs.checked_mul(3_600));
        prop_assert_eq!(parse_duration_secs(&format!("{secs}d")).ok(), secs.checked_mul(86_400));
        prop_assert!(parse_duration_secs("10w").is_err());

        let root = PathBuf::from("/tmp/snaps");
        prop_assert!(world_snapshot_dir(&root, "../escape").is_err());
        prop_assert!(world_snapshot_dir(&root, "a/b").is_err());
        prop_assert!(world_snapshot_dir(&root, "valid-world").is_ok());
    }
}
