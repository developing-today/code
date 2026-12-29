#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_worlds::host_snapshots`.
//!
//! Exercises `set_file_name`/`parse_set_name` bijective round-trip and
//! lexicographic time ordering, `SnapshotPolicy::validate` bounds,
//! `world_snapshot_dir` path-traversal rejection, `replaces_previous` digest
//! and fallback semantics, `is_due` cadence boundaries, `prune_plan` retention
//! invariants (newest set always preserved), `SnapshotUsage`/`SnapshotRun`
//! saturating arithmetic, and `parse_duration_secs` parsing & overflow refusal.

use std::path::{Path, PathBuf};

use id_worlds::host_snapshots::{
    MIN_SNAPSHOT_INTERVAL_SECS, SNAPSHOT_DIR_NAME, SNAPSHOT_EXTENSION, SNAPSHOT_TICK_SECS,
    SnapshotPolicy, SnapshotRun, SnapshotSet, SnapshotUsage, is_due, parse_duration_secs,
    parse_set_name, prune_plan, replaces_previous, set_file_name, world_snapshot_dir,
};
use proptest::prelude::*;

fn make_set(at_secs: u64, entries: u64, bytes: u64) -> SnapshotSet {
    SnapshotSet {
        world: "demo".to_owned(),
        path: PathBuf::from(set_file_name(at_secs, entries)),
        at_secs,
        entries,
        bytes,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn set_file_name_roundtrips_and_sorts_lexicographically(
        at_a in any::<u64>(),
        entries_a in any::<u64>(),
        at_b in any::<u64>(),
        entries_b in any::<u64>(),
    ) {
        let name_a = set_file_name(at_a, entries_a);
        let name_b = set_file_name(at_b, entries_b);
        prop_assert_eq!(parse_set_name(&name_a), Some((at_a, entries_a)));
        prop_assert_eq!(parse_set_name(&name_b), Some((at_b, entries_b)));
        prop_assert_eq!(name_a.cmp(&name_b), (at_a, entries_a).cmp(&(at_b, entries_b)));
    }

    #[test]
    fn parse_set_name_rejects_non_conforming_names(
        prefix in "[a-z0-9_-]{0,19}",
        ext in "[a-z]{1,8}",
    ) {
        let wrong_len = format!("{prefix}-00000000000000000001.{SNAPSHOT_EXTENSION}");
        prop_assert_eq!(parse_set_name(&wrong_len), None);
        if ext != SNAPSHOT_EXTENSION {
            let wrong_ext = format!("00000000000000000001-00000000000000000001.{ext}");
            prop_assert_eq!(parse_set_name(&wrong_ext), None);
        }
    }

    #[test]
    fn snapshot_policy_validate_enforces_exact_bounds(
        every_secs in 0u64..=300u64,
        keep in 0u32..=10u32,
        max_age_secs in prop::option::of(0u64..=100u64),
    ) {
        let policy = SnapshotPolicy {
            every_secs,
            keep,
            max_age_secs,
        };
        prop_assert_eq!(policy.is_on(), every_secs > 0);
        let expected_ok = every_secs == 0
            || (every_secs >= MIN_SNAPSHOT_INTERVAL_SECS
                && keep >= 1
                && max_age_secs != Some(0));
        prop_assert_eq!(policy.validate().is_ok(), expected_ok);

        // JSON round-trip preserves optional max_age_secs
        let json = serde_json::to_string(&policy).unwrap();
        let back: SnapshotPolicy = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(back, policy);
    }

    #[test]
    fn world_snapshot_dir_accepts_plain_names_and_rejects_traversal(
        plain in "[a-zA-Z0-9_-]{1,24}",
        bad in prop_oneof![
            Just(String::new()),
            Just(".".to_owned()),
            Just("..".to_owned()),
            Just("../escape".to_owned()),
            Just("/abs/path".to_owned()),
            Just("a/b".to_owned()),
            Just("a\\b".to_owned()),
            Just("bad\0name".to_owned()),
        ],
    ) {
        let root = Path::new("/var/lib/id/.snapshots");
        let ok = world_snapshot_dir(root, &plain).unwrap();
        prop_assert_eq!(ok, root.join(&plain));
        prop_assert!(world_snapshot_dir(root, &bad).is_err());
    }

    #[test]
    fn replaces_previous_requires_matching_entries_and_digest_when_present(
        prev_entries in any::<u64>(),
        new_entries in any::<u64>(),
        prev_digest in prop::option::of("[a-f0-9]{0,16}"),
        new_digest in "[a-f0-9]{0,16}",
    ) {
        let got = replaces_previous(prev_entries, prev_digest.as_deref(), new_entries, &new_digest);
        let expected = if prev_entries != new_entries {
            false
        } else {
            match prev_digest.as_deref() {
                Some(d) if !d.is_empty() && !new_digest.is_empty() => d == new_digest,
                _ => true,
            }
        };
        prop_assert_eq!(got, expected);
    }

    #[test]
    fn is_due_and_prune_plan_preserve_newest_and_enforce_keep_and_max_age(
        every_secs in MIN_SNAPSHOT_INTERVAL_SECS..=3_600u64,
        keep in 1u32..=5u32,
        max_age_secs in prop::option::of(1u64..=10_000u64),
        mut timestamps in prop::collection::vec(1_000u64..=50_000u64, 0..=10),
        now_secs in 1_000u64..=60_000u64,
    ) {
        timestamps.sort_unstable();
        let sets: Vec<SnapshotSet> = timestamps
            .iter()
            .enumerate()
            .map(|(i, &ts)| make_set(ts, (i as u64) + 1, 100))
            .collect();

        let policy = SnapshotPolicy {
            every_secs,
            keep,
            max_age_secs,
        };

        // OFF policy is never due and prunes nothing
        prop_assert!(!is_due(&SnapshotPolicy::OFF, sets.last(), now_secs));
        prop_assert!(prune_plan(&sets, &SnapshotPolicy::OFF, now_secs).is_empty());

        // On policy is_due check
        let expected_due = sets
            .last()
            .is_none_or(|newest| now_secs.saturating_sub(newest.at_secs) >= every_secs);
        prop_assert_eq!(is_due(&policy, sets.last(), now_secs), expected_due);

        // prune_plan invariants
        let plan = prune_plan(&sets, &policy, now_secs);
        if let Some(newest) = sets.last() {
            prop_assert!(!plan.contains(newest), "newest set must never be pruned");
        }
        let surviving = sets.len().saturating_sub(plan.len());
        if !sets.is_empty() {
            prop_assert!(surviving >= 1);
            prop_assert!(surviving <= (keep as usize).max(1));
        }
        if let Some(max_age) = max_age_secs {
            for (idx, set) in sets.iter().enumerate() {
                if idx + 1 < sets.len() && now_secs.saturating_sub(set.at_secs) > max_age {
                    prop_assert!(plan.contains(set));
                }
            }
        }
    }

    #[test]
    fn parse_duration_secs_scales_units_and_rejects_overflow(
        n in 0u64..=1_000_000u64,
        unit_idx in 0u8..=4u8,
    ) {
        let (unit, scale) = match unit_idx {
            0 => ("", 1u64),
            1 => ("s", 1u64),
            2 => ("m", 60u64),
            3 => ("h", 3_600u64),
            _ => ("d", 86_400u64),
        };
        let text = format!("  {n}{unit}  ");
        prop_assert_eq!(parse_duration_secs(&text).unwrap(), n * scale);

        // Overflowing duration must error, never wrap
        let huge = format!("{}d", u64::MAX);
        prop_assert!(parse_duration_secs(&huge).is_err());
        prop_assert!(parse_duration_secs("10w").is_err());
        prop_assert!(parse_duration_secs("").is_err());
    }

    #[test]
    fn usage_and_run_counters_saturate_on_overflow(
        sets_a in any::<u64>(),
        bytes_a in any::<u64>(),
        sets_b in any::<u64>(),
        bytes_b in any::<u64>(),
    ) {
        let a = SnapshotUsage {
            sets: sets_a,
            bytes: bytes_a,
        };
        let b = SnapshotUsage {
            sets: sets_b,
            bytes: bytes_b,
        };
        prop_assert_eq!(a.is_empty(), sets_a == 0);
        let sum = a.saturating_add(b);
        prop_assert_eq!(sum.sets, sets_a.saturating_add(sets_b));
        prop_assert_eq!(sum.bytes, bytes_a.saturating_add(bytes_b));

        let run = SnapshotRun {
            taken: vec![make_set(1, 1, bytes_a), make_set(2, 2, bytes_b)],
            removed: vec![make_set(3, 3, bytes_a), make_set(4, 4, bytes_b)],
            failed: Vec::new(),
        };
        prop_assert!(!run.is_empty());
        prop_assert!(!run.has_failures());
        prop_assert_eq!(run.bytes_taken(), bytes_a.saturating_add(bytes_b));
        prop_assert_eq!(run.bytes_removed(), bytes_a.saturating_add(bytes_b));
    }
}

#[test]
fn host_snapshot_constants_match_contract() {
    assert_eq!(SNAPSHOT_DIR_NAME, ".snapshots");
    assert_eq!(SNAPSHOT_EXTENSION, "idexport");
    assert_eq!(MIN_SNAPSHOT_INTERVAL_SECS, 60);
    assert_eq!(SNAPSHOT_TICK_SECS, 60);
}
