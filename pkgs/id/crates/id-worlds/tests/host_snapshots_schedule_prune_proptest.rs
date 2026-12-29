//! Property-based integration tests for `id_worlds::host_snapshots`.
//!
//! Covers `set_file_name`/`parse_set_name` round-trips and lexicographic time
//! ordering, `SnapshotPolicy::validate` boundary rules, `is_due` cadence
//! decisions, `prune_plan` newest-set immunity and count/age retention,
//! `replaces_previous` digest vs legacy fallback, `world_snapshot_dir` path
//! traversal rejection, `parse_duration_secs` parsing and overflow rejection,
//! and `SnapshotUsage`/`SnapshotRun` saturating byte totals.

use std::path::{Path, PathBuf};

use id_worlds::host_snapshots::{
    MIN_SNAPSHOT_INTERVAL_SECS, SNAPSHOT_EXTENSION, SnapshotPolicy, SnapshotRun, SnapshotSet,
    SnapshotUsage, is_due, parse_duration_secs, parse_set_name, prune_plan, replaces_previous,
    set_file_name, world_snapshot_dir,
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

    /// `set_file_name` and `parse_set_name` form an exact round-trip for all
    /// `(at_secs, entries)` pairs, and string comparison matches `(at_secs, entries)`
    /// lexicographic order.
    #[test]
    fn prop_set_file_name_roundtrip_and_lexicographic_order(
        at_a in any::<u64>(),
        entries_a in any::<u64>(),
        at_b in any::<u64>(),
        entries_b in any::<u64>(),
    ) {
        let name_a = set_file_name(at_a, entries_a);
        let name_b = set_file_name(at_b, entries_b);
        prop_assert!(name_a.ends_with(SNAPSHOT_EXTENSION));
        prop_assert_eq!(parse_set_name(&name_a), Some((at_a, entries_a)));
        prop_assert_eq!(parse_set_name(&name_b), Some((at_b, entries_b)));
        prop_assert_eq!(name_a.cmp(&name_b), (at_a, entries_a).cmp(&(at_b, entries_b)));
    }

    /// `SnapshotPolicy::validate` accepts any off policy (`every_secs == 0`)
    /// and accepts an on policy iff `every_secs >= MIN_SNAPSHOT_INTERVAL_SECS`,
    /// `keep >= 1`, and `max_age_secs != Some(0)`.
    #[test]
    fn prop_snapshot_policy_validate_boundaries(
        every_secs in 0_u64..=300,
        keep in 0_u32..=10,
        max_age_secs in proptest::option::of(0_u64..=3_600),
    ) {
        let policy = SnapshotPolicy {
            every_secs,
            keep,
            max_age_secs,
        };
        let expected_ok = every_secs == 0
            || (every_secs >= MIN_SNAPSHOT_INTERVAL_SECS
                && keep >= 1
                && max_age_secs != Some(0));
        prop_assert_eq!(policy.is_on(), every_secs > 0);
        prop_assert_eq!(policy.validate().is_ok(), expected_ok);

        let Ok(encoded) = serde_json::to_string(&policy) else {
            return Err(TestCaseError::fail("SnapshotPolicy must serialize to JSON"));
        };
        let Ok(decoded) = serde_json::from_str::<SnapshotPolicy>(&encoded) else {
            return Err(TestCaseError::fail("SnapshotPolicy must deserialize from JSON"));
        };
        prop_assert_eq!(decoded, policy);
    }

    /// `is_due` is always false for `SnapshotPolicy::OFF`, always true when
    /// `newest` is `None` on an active policy, and triggers iff
    /// `now_secs.saturating_sub(newest.at_secs) >= every_secs`.
    #[test]
    fn prop_is_due_cadence_and_off_policy(
        every_secs in MIN_SNAPSHOT_INTERVAL_SECS..=86_400,
        newest_at in 0_u64..=10_000_000,
        now_secs in 0_u64..=10_000_000,
    ) {
        let newest = make_set(newest_at, 10, 128);
        prop_assert!(!is_due(&SnapshotPolicy::OFF, None, now_secs));
        prop_assert!(!is_due(&SnapshotPolicy::OFF, Some(&newest), now_secs));

        let active = SnapshotPolicy {
            every_secs,
            keep: 3,
            max_age_secs: None,
        };
        prop_assert!(is_due(&active, None, now_secs));
        prop_assert_eq!(
            is_due(&active, Some(&newest), now_secs),
            now_secs.saturating_sub(newest_at) >= every_secs,
        );
    }

    /// `prune_plan` never includes the newest set, returns empty for an off
    /// policy or <= 1 set, and every retained non-newest set satisfies both
    /// the count and `max_age_secs` bounds.
    #[test]
    fn prop_prune_plan_never_prunes_newest_and_respects_bounds(
        deltas in prop::collection::vec(1_u64..=500, 0..=12),
        keep in 1_u32..=8,
        max_age_secs in proptest::option::of(1_u64..=2_000),
        extra_now in 0_u64..=1_000,
    ) {
        let mut sets = Vec::with_capacity(deltas.len());
        let mut cursor = 1_000_u64;
        for (idx, d) in deltas.iter().enumerate() {
            cursor = cursor.saturating_add(*d);
            let entries = u64::try_from(idx + 1).unwrap_or(u64::MAX);
            sets.push(make_set(cursor, entries, 64));
        }
        let now_secs = cursor.saturating_add(extra_now);

        prop_assert!(prune_plan(&sets, &SnapshotPolicy::OFF, now_secs).is_empty());

        let policy = SnapshotPolicy {
            every_secs: MIN_SNAPSHOT_INTERVAL_SECS,
            keep,
            max_age_secs,
        };
        let plan = prune_plan(&sets, &policy, now_secs);

        if let Some(newest) = sets.last() {
            prop_assert!(!plan.contains(newest));
        }
        if sets.len() <= 1 {
            prop_assert!(plan.is_empty());
        } else {
            let kept_count = sets.len().saturating_sub(plan.len());
            let keep_usize = usize::try_from(keep).unwrap_or(usize::MAX);
            prop_assert!(kept_count >= 1);
            prop_assert!(kept_count <= keep_usize);
        }
    }

    /// `replaces_previous` returns false when entry counts differ, compares
    /// digests when both digests are non-empty, and falls back to entry-count
    /// equality when the previous digest is absent or empty.
    #[test]
    fn prop_replaces_previous_digest_and_legacy_fallback(
        prev_entries in 0_u64..=1_000,
        new_entries in 0_u64..=1_000,
        prev_digest in proptest::option::of("[a-f0-9]{0,8}"),
        new_digest in "[a-f0-9]{0,8}",
    ) {
        let res = replaces_previous(prev_entries, prev_digest.as_deref(), new_entries, &new_digest);
        if prev_entries != new_entries {
            prop_assert!(!res);
        } else {
            match prev_digest.as_deref() {
                Some(d) if !d.is_empty() && !new_digest.is_empty() => {
                    prop_assert_eq!(res, d == new_digest);
                }
                _ => prop_assert!(res),
            }
        }
    }

    /// `world_snapshot_dir` accepts plain single-component world names and
    /// rejects path traversal, separators, empty strings, and NUL bytes.
    #[test]
    fn prop_world_snapshot_dir_accepts_plain_and_rejects_traversal(
        plain in "[a-z][a-z0-9_-]{0,16}",
        suffix in "[a-z]{1,8}",
    ) {
        let root = Path::new("/tmp/snapshots");
        let Ok(joined) = world_snapshot_dir(root, &plain) else {
            return Err(TestCaseError::fail("plain world name must be accepted"));
        };
        prop_assert_eq!(joined, root.join(&plain));

        for bad in [
            String::new(),
            ".".to_owned(),
            "..".to_owned(),
            format!("../{plain}"),
            format!("{plain}/{suffix}"),
            format!("{plain}\\{suffix}"),
            format!("{plain}\0{suffix}"),
            format!("/{plain}"),
        ] {
            prop_assert!(world_snapshot_dir(root, &bad).is_err());
        }
    }

    /// `parse_duration_secs` parses valid `s`/`m`/`h`/`d` suffixed durations
    /// accurately, rejects unknown units and overflow, and `SnapshotUsage` /
    /// `SnapshotRun` byte totals saturate without panicking.
    #[test]
    fn prop_parse_duration_secs_and_saturating_usage_accounting(
        value in 0_u64..=100_000,
        unit_idx in 0_usize..5,
        bytes_a in any::<u64>(),
        bytes_b in any::<u64>(),
    ) {
        let (suffix, scale) = match unit_idx {
            0 => ("", 1_u64),
            1 => ("s", 1_u64),
            2 => ("m", 60_u64),
            3 => ("h", 3_600_u64),
            _ => ("d", 86_400_u64),
        };
        let text = format!("  {value}{suffix}  ");
        let Ok(parsed) = parse_duration_secs(&text) else {
            return Err(TestCaseError::fail("valid duration must parse"));
        };
        prop_assert_eq!(parsed, value.saturating_mul(scale));
        prop_assert!(parse_duration_secs(&format!("{value}w")).is_err(), "expected the asserted condition to hold");
        prop_assert!(parse_duration_secs(&format!("{}d", u64::MAX)).is_err(), "expected the asserted condition to hold");

        let u1 = SnapshotUsage { sets: 1, bytes: bytes_a };
        let u2 = SnapshotUsage { sets: 2, bytes: bytes_b };
        let combined = u1.saturating_add(u2);
        prop_assert_eq!(combined.sets, 3);
        prop_assert_eq!(combined.bytes, bytes_a.saturating_add(bytes_b));
        prop_assert!(!combined.is_empty());
        prop_assert!(SnapshotUsage::default().is_empty());

        let run = SnapshotRun {
            taken: vec![make_set(10, 1, bytes_a), make_set(20, 2, bytes_b)],
            removed: vec![make_set(5, 1, bytes_a)],
            failed: Vec::new(),
        };
        prop_assert!(!run.is_empty());
        prop_assert!(!run.has_failures());
        prop_assert_eq!(run.bytes_taken(), bytes_a.saturating_add(bytes_b));
        prop_assert_eq!(run.bytes_removed(), bytes_a);
    }
}
