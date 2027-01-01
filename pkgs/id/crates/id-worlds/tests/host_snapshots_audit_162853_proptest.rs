//! Property-based and boundary audit tests for `id_worlds::host_snapshots`.
//!
//! Additive audit suite verifying zero-padded snapshot naming/parsing and
//! lexicographic time ordering, `SnapshotPolicy` validation and `is_due`
//! monotonicity, `prune_plan` retention invariants (never dropping the newest
//! set), `replaces_previous` digest gating (#16134), `world_snapshot_dir` path
//! traversal refusal (#25201), duration parsing, and saturating usage counters.

use std::path::{Path, PathBuf};

use id_worlds::host_snapshots::{
    MIN_SNAPSHOT_INTERVAL_SECS, SNAPSHOT_DIR_NAME, SNAPSHOT_EXTENSION, SNAPSHOT_TICK_SECS,
    SnapshotPolicy, SnapshotRun, SnapshotSet, SnapshotUsage, is_due, parse_duration_secs,
    parse_set_name, prune_plan, replaces_previous, set_file_name, world_snapshot_dir,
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_set_file_name_roundtrip_and_lexicographic_order(
        at1 in any::<u64>(),
        e1 in any::<u64>(),
        at2 in any::<u64>(),
        e2 in any::<u64>(),
    ) {
        let name1 = set_file_name(at1, e1);
        let name2 = set_file_name(at2, e2);

        prop_assert_eq!(parse_set_name(&name1), Some((at1, e1)));
        prop_assert_eq!(parse_set_name(&name2), Some((at2, e2)));
        prop_assert_eq!(name1.cmp(&name2), (at1, e1).cmp(&(at2, e2)));
    }

    #[test]
    fn prop_policy_validation_and_is_due_monotonicity(
        every_secs in prop_oneof![
            Just(0u64),
            1u64..MIN_SNAPSHOT_INTERVAL_SECS,
            MIN_SNAPSHOT_INTERVAL_SECS..=86_400u64,
        ],
        keep in 0u32..=10u32,
        max_age_secs in prop_oneof![Just(None), Just(Some(0u64)), (1u64..=86_400u64).prop_map(Some)],
        at_secs in any::<u64>(),
        now_secs in any::<u64>(),
    ) {
        let policy = SnapshotPolicy {
            every_secs,
            keep,
            max_age_secs,
        };
        prop_assert_eq!(policy.is_on(), every_secs > 0);

        let expected_valid = !policy.is_on()
            || (every_secs >= MIN_SNAPSHOT_INTERVAL_SECS
                && keep >= 1
                && max_age_secs != Some(0));
        prop_assert_eq!(policy.validate().is_ok(), expected_valid);

        let newest = make_set(at_secs, 1, 100);
        if !policy.is_on() {
            prop_assert!(!is_due(&policy, None, now_secs));
            prop_assert!(!is_due(&policy, Some(&newest), now_secs));
        } else {
            prop_assert!(is_due(&policy, None, now_secs));
            prop_assert_eq!(
                is_due(&policy, Some(&newest), now_secs),
                now_secs.saturating_sub(at_secs) >= every_secs
            );
        }
    }

    #[test]
    fn prop_prune_plan_never_drops_newest_and_respects_keep_and_age(
        mut timestamps in prop::collection::vec(0u64..=10_000u64, 1..=16),
        keep in 1u32..=8u32,
        max_age_secs in prop_oneof![Just(None), (1u64..=5_000u64).prop_map(Some)],
        now_secs in 0u64..=15_000u64,
    ) {
        timestamps.sort_unstable();
        let sets: Vec<SnapshotSet> = timestamps
            .iter()
            .enumerate()
            .map(|(idx, &ts)| make_set(ts, u64::try_from(idx).unwrap_or(0), 64))
            .collect();

        let policy = SnapshotPolicy {
            every_secs: MIN_SNAPSHOT_INTERVAL_SECS,
            keep,
            max_age_secs,
        };

        prop_assert!(prune_plan(&sets, &SnapshotPolicy::OFF, now_secs).is_empty());

        let plan = prune_plan(&sets, &policy, now_secs);
        if let Some(newest) = sets.last() {
            prop_assert!(!plan.contains(newest));
        }
        let kept = sets.len().saturating_sub(plan.len());
        prop_assert!(kept >= 1);
        let keep_cap = usize::try_from(keep).unwrap_or(usize::MAX);
        prop_assert!(kept <= keep_cap);
    }

    #[test]
    fn prop_duration_parser_and_replaces_previous_invariants(
        value in 0u64..=1_000_000u64,
        unit_idx in 0usize..5usize,
        prev_entries in any::<u64>(),
        new_entries in any::<u64>(),
        d1 in "[0-9a-f]{8,16}",
        d2 in "[0-9a-f]{8,16}",
    ) {
        let (unit, scale) = match unit_idx {
            0 => ("", 1u64),
            1 => ("s", 1u64),
            2 => ("m", 60u64),
            3 => ("h", 3_600u64),
            _ => ("d", 86_400u64),
        };
        let input = format!("  {value}{unit}  ");
        match parse_duration_secs(&input) {
            Ok(secs) => prop_assert_eq!(secs, value.saturating_mul(scale)),
            Err(err) => {
                prop_assert!(false, "valid duration {input:?} failed: {err}");
                return Ok(());
            }
        }

        prop_assert_eq!(
            replaces_previous(prev_entries, Some(&d1), new_entries, &d2),
            prev_entries == new_entries && d1 == d2
        );
        prop_assert_eq!(
            replaces_previous(prev_entries, None, new_entries, &d2),
            prev_entries == new_entries
        );
    }
}

#[test]
fn world_snapshot_dir_rejects_traversal_and_special_paths() -> Result<(), Box<dyn std::error::Error>>
{
    assert_eq!(SNAPSHOT_DIR_NAME, ".snapshots");
    assert_eq!(SNAPSHOT_EXTENSION, "idexport");
    assert_eq!(MIN_SNAPSHOT_INTERVAL_SECS, 60);
    assert_eq!(SNAPSHOT_TICK_SECS, 60);

    let root = Path::new("/tmp/snapshots-root");
    let ok = world_snapshot_dir(root, "alpha-world")?;
    assert_eq!(ok, root.join("alpha-world"));

    for bad in ["", ".", "..", "a/b", "a\\b", "/abs", "bad\0name"] {
        assert!(
            world_snapshot_dir(root, bad).is_err(),
            "expected world_snapshot_dir to reject {bad:?}"
        );
    }
    assert!(parse_set_name("not-a-snapshot.idexport").is_none());
    assert!(parse_set_name("00000000000000000001-00000000000000000002.tmp").is_none());
    Ok(())
}

#[test]
fn usage_run_saturation_and_duration_overflow_boundaries() {
    let empty_usage = SnapshotUsage::default();
    assert!(empty_usage.is_empty());

    let max_usage = SnapshotUsage {
        sets: u64::MAX,
        bytes: u64::MAX,
    };
    let sat = max_usage.saturating_add(SnapshotUsage { sets: 5, bytes: 10 });
    assert_eq!(sat.sets, u64::MAX);
    assert_eq!(sat.bytes, u64::MAX);
    assert!(!sat.is_empty());

    let empty_run = SnapshotRun::default();
    assert!(empty_run.is_empty());
    assert!(!empty_run.has_failures());
    assert_eq!(empty_run.bytes_taken(), 0);
    assert_eq!(empty_run.bytes_removed(), 0);

    let full_run = SnapshotRun {
        taken: vec![make_set(1, 1, u64::MAX), make_set(2, 2, 42)],
        removed: vec![make_set(0, 1, u64::MAX), make_set(1, 1, 99)],
        failed: vec![("w".to_owned(), "io error".to_owned())],
    };
    assert!(!full_run.is_empty());
    assert!(full_run.has_failures());
    assert_eq!(full_run.bytes_taken(), u64::MAX);
    assert_eq!(full_run.bytes_removed(), u64::MAX);

    assert!(parse_duration_secs("18446744073709551615d").is_err());
    assert!(parse_duration_secs("10w").is_err());
    assert!(parse_duration_secs("").is_err());
}
