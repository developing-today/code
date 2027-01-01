//! Additive property-based and boundary audit tests for
//! [`id_worlds::host_snapshots`] (Run 20261229-022739, Refs #20785).

use std::collections::BTreeSet;
use std::path::PathBuf;

use id_worlds::host_snapshots::{
    MIN_SNAPSHOT_INTERVAL_SECS, SNAPSHOT_DIR_NAME, SNAPSHOT_EXTENSION, SnapshotPolicy, SnapshotRun,
    SnapshotSet, SnapshotUsage, is_due, list_sets, parse_duration_secs, parse_set_name, prune_plan,
    remove_sets, replaces_previous, set_file_name, usage, world_snapshot_dir,
};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

fn make_set(at_secs: u64, entries: u64, bytes: u64) -> SnapshotSet {
    SnapshotSet {
        world: "audit-world".to_owned(),
        path: PathBuf::from(set_file_name(at_secs, entries)),
        at_secs,
        entries,
        bytes,
    }
}

fn non_empty_digest_strategy() -> impl Strategy<Value = String> {
    "[a-f0-9]{1,32}"
}

fn plain_world_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,23}"
}

proptest! {
    #[test]
    fn prop_set_file_name_exact_width_and_total_tuple_order(
        a1 in any::<u64>(),
        a2 in any::<u64>(),
        e1 in any::<u64>(),
        e2 in any::<u64>(),
    ) {
        let name1 = set_file_name(a1, e1);
        let name2 = set_file_name(a2, e2);
        let expected_len = 20 + 1 + 20 + 1 + SNAPSHOT_EXTENSION.len();

        prop_assert_eq!(name1.len(), expected_len);
        prop_assert_eq!(name2.len(), expected_len);
        prop_assert_eq!(parse_set_name(&name1), Some((a1, e1)));
        prop_assert_eq!(parse_set_name(&name2), Some((a2, e2)));
        prop_assert_eq!(name1.cmp(&name2), (a1, e1).cmp(&(a2, e2)));
    }

    #[test]
    fn prop_parse_set_name_rejects_overflow_and_malformed_variants(
        valid_num in any::<u64>(),
        overflow_tail in 6u8..=9u8,
        bad_sep in prop::sample::select(vec!['_', ':', '/', ' ', '.']),
    ) {
        // 18446744073709551616..=18446744073709551619 are 20 ASCII digits above u64::MAX.
        let overflow_20 = format!("1844674407370955161{overflow_tail}");
        let valid_20 = format!("{valid_num:020}");

        let bad_at = format!("{overflow_20}-{valid_20}.{SNAPSHOT_EXTENSION}");
        let bad_entries = format!("{valid_20}-{overflow_20}.{SNAPSHOT_EXTENSION}");
        let wrong_sep = format!("{valid_20}{bad_sep}{valid_20}.{SNAPSHOT_EXTENSION}");
        let upper_ext = format!("{valid_20}-{valid_20}.IDEXPORT");
        // `format!("{valid_num:019}")` is not a 19-char component when
        // valid_num >= 10^19: the width is a minimum, so a 20-digit value
        // stays 20 digits and the candidate becomes a genuine valid name
        // that production correctly accepts (see FIXES.md Round 3).
        // Drop one digit from the 20-wide form so the left component is
        // 19 chars for every valid_num.
        let short_left = format!("{}-{valid_20}.{SNAPSHOT_EXTENSION}", &valid_20[1..]);
        let trailing_partial = format!("{valid_20}-{valid_20}.{SNAPSHOT_EXTENSION}.partial");

        for candidate in [
            bad_at,
            bad_entries,
            wrong_sep,
            upper_ext,
            short_left,
            trailing_partial,
        ] {
            prop_assert_eq!(parse_set_name(&candidate), None, "accepted malformed {:?}", candidate);
        }
    }

    #[test]
    fn prop_snapshot_policy_validate_and_json_contract(
        every_secs in prop_oneof![
            Just(0u64),
            1u64..MIN_SNAPSHOT_INTERVAL_SECS,
            MIN_SNAPSHOT_INTERVAL_SECS..1_000_000u64,
        ],
        keep in 0u32..16u32,
        max_age_secs in prop_oneof![
            Just(None),
            Just(Some(0u64)),
            (1u64..1_000_000u64).prop_map(Some),
        ],
        extra_key in "[a-z]{3,12}",
    ) {
        let policy = SnapshotPolicy {
            every_secs,
            keep,
            max_age_secs,
        };
        prop_assert_eq!(policy.is_on(), every_secs > 0);

        let expected_valid = every_secs == 0
            || (every_secs >= MIN_SNAPSHOT_INTERVAL_SECS
                && keep >= 1
                && max_age_secs != Some(0));
        prop_assert_eq!(policy.validate().is_ok(), expected_valid);

        let Ok(mut encoded) = serde_json::to_value(policy) else {
            return Err(TestCaseError::fail("SnapshotPolicy serialization failed"));
        };
        let Some(obj) = encoded.as_object_mut() else {
            return Err(TestCaseError::fail("SnapshotPolicy did not serialize as object"));
        };
        prop_assert_eq!(obj.contains_key("max_age_secs"), max_age_secs.is_some());

        let Ok(decoded) = serde_json::from_value::<SnapshotPolicy>(encoded.clone()) else {
            return Err(TestCaseError::fail("SnapshotPolicy round-trip deserialization failed"));
        };
        prop_assert_eq!(decoded, policy);

        let smuggled_key = format!("unknown_{extra_key}");
        if let Some(obj_mut) = encoded.as_object_mut() {
            obj_mut.insert(smuggled_key, serde_json::json!(1));
        }
        prop_assert!(serde_json::from_value::<SnapshotPolicy>(encoded).is_err());
    }

    #[test]
    fn prop_snapshot_usage_monoid_and_saturation(
        sets_a in any::<u64>(),
        bytes_a in any::<u64>(),
        sets_b in any::<u64>(),
        bytes_b in any::<u64>(),
        sets_c in any::<u64>(),
        bytes_c in any::<u64>(),
    ) {
        let a = SnapshotUsage {
            sets: sets_a,
            bytes: bytes_a,
        };
        let b = SnapshotUsage {
            sets: sets_b,
            bytes: bytes_b,
        };
        let c = SnapshotUsage {
            sets: sets_c,
            bytes: bytes_c,
        };

        prop_assert_eq!(a.is_empty(), sets_a == 0);
        prop_assert_eq!(a.saturating_add(SnapshotUsage::default()), a);
        prop_assert_eq!(a.saturating_add(b), b.saturating_add(a));
        prop_assert_eq!(
            a.saturating_add(b).saturating_add(c),
            a.saturating_add(b.saturating_add(c))
        );
    }

    #[test]
    fn prop_snapshot_run_byte_totals_and_flags(
        taken_bytes in prop::collection::vec(
            prop_oneof![0u64..10_000u64, Just(u64::MAX - 5), Just(u64::MAX)],
            0..6,
        ),
        removed_bytes in prop::collection::vec(
            prop_oneof![0u64..10_000u64, Just(u64::MAX - 5), Just(u64::MAX)],
            0..6,
        ),
        failure_count in 0usize..4,
    ) {
        let taken: Vec<SnapshotSet> = taken_bytes
            .iter()
            .enumerate()
            .map(|(idx, &bytes)| {
                let idx_u64 = u64::try_from(idx).unwrap_or(u64::MAX);
                make_set(1_000u64.saturating_add(idx_u64), idx_u64, bytes)
            })
            .collect();
        let removed: Vec<SnapshotSet> = removed_bytes
            .iter()
            .enumerate()
            .map(|(idx, &bytes)| {
                let idx_u64 = u64::try_from(idx).unwrap_or(u64::MAX);
                make_set(100u64.saturating_add(idx_u64), idx_u64, bytes)
            })
            .collect();
        let failed: Vec<(String, String)> = (0..failure_count)
            .map(|idx| (format!("world-{idx}"), "io error".to_owned()))
            .collect();

        let expected_taken = taken_bytes
            .iter()
            .copied()
            .fold(0u64, u64::saturating_add);
        let expected_removed = removed_bytes
            .iter()
            .copied()
            .fold(0u64, u64::saturating_add);

        let run = SnapshotRun {
            taken,
            removed,
            failed,
        };
        prop_assert_eq!(run.bytes_taken(), expected_taken);
        prop_assert_eq!(run.bytes_removed(), expected_removed);
        prop_assert_eq!(run.has_failures(), failure_count > 0);
        prop_assert_eq!(
            run.is_empty(),
            taken_bytes.is_empty() && removed_bytes.is_empty() && failure_count == 0
        );
    }

    #[test]
    fn prop_replaces_previous_digest_and_entry_count_rules(
        prev_entries in 0u64..100,
        new_entries in 0u64..100,
        prev_digest in prop::option::of(prop_oneof![Just(String::new()), non_empty_digest_strategy()]),
        new_digest in prop_oneof![Just(String::new()), non_empty_digest_strategy()],
    ) {
        let actual = replaces_previous(
            prev_entries,
            prev_digest.as_deref(),
            new_entries,
            &new_digest,
        );

        if prev_entries != new_entries {
            prop_assert!(!actual);
        } else {
            let expected = match prev_digest.as_deref() {
                Some(d) if !d.is_empty() && !new_digest.is_empty() => d == new_digest,
                _ => true,
            };
            prop_assert_eq!(actual, expected);
        }
    }

    #[test]
    fn prop_prune_plan_age_boundary_and_policy_monotonicity(
        mut timestamps in prop::collection::vec(0u64..1_000_000u64, 2..14),
        keep_small in 1u32..6,
        keep_delta in 0u32..6,
        age_small in 1u64..100_000u64,
        age_delta in 0u64..100_000u64,
        now_secs in 0u64..1_500_000u64,
    ) {
        timestamps.sort_unstable();
        let sets: Vec<SnapshotSet> = timestamps
            .iter()
            .enumerate()
            .map(|(idx, &at_secs)| {
                let idx_u64 = u64::try_from(idx).unwrap_or(u64::MAX);
                make_set(at_secs, idx_u64, 64)
            })
            .collect();

        let keep_large = keep_small.saturating_add(keep_delta);
        let age_large = age_small.saturating_add(age_delta);

        // Decreasing `keep` monotonically increases (or preserves) the pruned set.
        let p_keep_small = prune_plan(
            &sets,
            &SnapshotPolicy {
                every_secs: MIN_SNAPSHOT_INTERVAL_SECS,
                keep: keep_small,
                max_age_secs: None,
            },
            now_secs,
        );
        let p_keep_large = prune_plan(
            &sets,
            &SnapshotPolicy {
                every_secs: MIN_SNAPSHOT_INTERVAL_SECS,
                keep: keep_large,
                max_age_secs: None,
            },
            now_secs,
        );
        let keep_small_paths: BTreeSet<PathBuf> =
            p_keep_small.iter().map(|s| s.path.clone()).collect();
        for s in &p_keep_large {
            prop_assert!(keep_small_paths.contains(&s.path));
        }

        // Tightening `max_age_secs` monotonically increases (or preserves) the pruned set.
        let p_age_small = prune_plan(
            &sets,
            &SnapshotPolicy {
                every_secs: MIN_SNAPSHOT_INTERVAL_SECS,
                keep: 100,
                max_age_secs: Some(age_small),
            },
            now_secs,
        );
        let p_age_large = prune_plan(
            &sets,
            &SnapshotPolicy {
                every_secs: MIN_SNAPSHOT_INTERVAL_SECS,
                keep: 100,
                max_age_secs: Some(age_large),
            },
            now_secs,
        );
        let age_small_paths: BTreeSet<PathBuf> =
            p_age_small.iter().map(|s| s.path.clone()).collect();
        for s in &p_age_large {
            prop_assert!(age_small_paths.contains(&s.path));
        }

        // Exact age boundary: age == max_age_secs is kept, age == max_age_secs + 1 is pruned
        // for any non-newest set.
        let oldest_at = sets[0].at_secs;
        let boundary_now = oldest_at.saturating_add(age_small);
        let policy_age = SnapshotPolicy {
            every_secs: MIN_SNAPSHOT_INTERVAL_SECS,
            keep: 100,
            max_age_secs: Some(age_small),
        };
        let at_boundary = prune_plan(&sets, &policy_age, boundary_now);
        prop_assert!(!at_boundary.iter().any(|s| s.path == sets[0].path));
        if let Some(past_boundary_now) = boundary_now.checked_add(1) {
            let past_boundary = prune_plan(&sets, &policy_age, past_boundary_now);
            prop_assert!(past_boundary.iter().any(|s| s.path == sets[0].path));
        }
    }

    #[test]
    fn prop_is_due_exact_boundary_and_clock_skew(
        every_secs in MIN_SNAPSHOT_INTERVAL_SECS..100_000u64,
        at_secs in 0u64..1_000_000u64,
        skew in 1u64..10_000u64,
    ) {
        let policy = SnapshotPolicy {
            every_secs,
            keep: 1,
            max_age_secs: None,
        };
        let newest = make_set(at_secs, 1, 16);

        let just_before = at_secs.saturating_add(every_secs).saturating_sub(1);
        let exact_due = at_secs.saturating_add(every_secs);
        let skewed_past = at_secs.saturating_sub(skew);

        prop_assert!(!is_due(&policy, Some(&newest), just_before));
        prop_assert!(is_due(&policy, Some(&newest), exact_due));
        prop_assert!(!is_due(&policy, Some(&newest), skewed_past));
    }

    #[test]
    fn prop_parse_duration_secs_valid_whitespace_and_overflow(
        value in prop_oneof![0u64..100_000u64, (u64::MAX / 86_400)..=u64::MAX],
        unit_idx in 0usize..5,
        lead_ws in prop::sample::select(vec!["", " ", "\t"]),
        trail_ws in prop::sample::select(vec!["", " ", "\n"]),
    ) {
        let units = [("", 1u64), ("s", 1u64), ("m", 60u64), ("h", 3_600u64), ("d", 86_400u64)];
        let (unit, scale) = units[unit_idx];
        let input = format!("{lead_ws}{value}{unit}{trail_ws}");

        match value.checked_mul(scale) {
            Some(expected) => {
                let Ok(parsed) = parse_duration_secs(&input) else {
                    return Err(TestCaseError::fail(format!(
                        "expected valid duration for {input:?}"
                    )));
                };
                prop_assert_eq!(parsed, expected);
            }
            None => {
                prop_assert!(parse_duration_secs(&input).is_err());
            }
        }
    }

    #[test]
    fn prop_parse_duration_secs_rejects_bad_units_and_syntax(
        value in 0u64..10_000u64,
        bad_unit in prop::sample::select(vec!["S", "M", "H", "D", "w", "ms", "sec", " s"]),
    ) {
        let bad_with_unit = format!("{value}{bad_unit}");
        let bad_plus = format!("+{value}s");
        let bad_minus = format!("-{value}s");

        prop_assert!(parse_duration_secs(&bad_with_unit).is_err());
        prop_assert!(parse_duration_secs(&bad_plus).is_err());
        prop_assert!(parse_duration_secs(&bad_minus).is_err());
    }

    #[test]
    fn prop_world_snapshot_dir_accepts_plain_and_rejects_separators(
        left in plain_world_name_strategy(),
        right in plain_world_name_strategy(),
        sep in prop::sample::select(vec!["/", "\\", "\0"]),
    ) {
        let Ok(root) = tempfile::TempDir::new() else {
            return Err(TestCaseError::fail("tempdir creation failed"));
        };

        let Ok(good_dir) = world_snapshot_dir(root.path(), &left) else {
            return Err(TestCaseError::fail(format!("rejected valid world {left:?}")));
        };
        prop_assert_eq!(good_dir.parent(), Some(root.path()));
        prop_assert_eq!(good_dir.file_name().and_then(|n| n.to_str()), Some(left.as_str()));

        let escaped = format!("{left}{sep}{right}");
        prop_assert!(world_snapshot_dir(root.path(), &escaped).is_err());
    }

    #[test]
    fn prop_fs_list_usage_prune_and_idempotent_remove_roundtrip(
        world in plain_world_name_strategy(),
        specs in prop::collection::vec((0u64..100_000u64, 0u64..500u64, 0usize..64), 1..10),
        keep in 1u32..5,
        now_secs in 0u64..200_000u64,
    ) {
        let Ok(root) = tempfile::TempDir::new() else {
            return Err(TestCaseError::fail("tempdir creation failed"));
        };
        let Ok(dir) = world_snapshot_dir(root.path(), &world) else {
            return Err(TestCaseError::fail("world_snapshot_dir failed"));
        };
        if std::fs::create_dir_all(&dir).is_err() {
            return Err(TestCaseError::fail("create_dir_all failed"));
        }

        // Deduplicate by (at_secs, entries) so each spec maps to one unique set file.
        let mut expected_files = std::collections::BTreeMap::<(u64, u64), usize>::new();
        for (at_secs, entries, len) in specs {
            expected_files.insert((at_secs, entries), len);
        }

        for (&(at_secs, entries), &len) in &expected_files {
            let payload = vec![b'x'; len];
            if std::fs::write(dir.join(set_file_name(at_secs, entries)), payload).is_err() {
                return Err(TestCaseError::fail("writing set file failed"));
            }
        }

        // Noise that must be ignored by `list_sets` and untouched by `remove_sets`:
        // an unrelated file and a directory whose name mimics a valid set file.
        let noise_file = dir.join("operator-notes.txt");
        if std::fs::write(&noise_file, b"keep me").is_err() {
            return Err(TestCaseError::fail("writing noise file failed"));
        }
        let decoy_dir = dir.join(set_file_name(999_999, 999_999));
        if std::fs::create_dir_all(&decoy_dir).is_err() {
            return Err(TestCaseError::fail("creating decoy dir failed"));
        }

        let Ok(listed) = list_sets(root.path(), &world) else {
            return Err(TestCaseError::fail("list_sets failed"));
        };
        let expected_keys: Vec<(u64, u64)> = expected_files.keys().copied().collect();
        let actual_keys: Vec<(u64, u64)> = listed.iter().map(|s| (s.at_secs, s.entries)).collect();
        prop_assert_eq!(actual_keys, expected_keys);

        let expected_total_bytes: u64 = expected_files
            .values()
            .map(|&len| u64::try_from(len).unwrap_or(u64::MAX))
            .fold(0u64, u64::saturating_add);
        let expected_count = u64::try_from(expected_files.len()).unwrap_or(u64::MAX);
        prop_assert_eq!(
            usage(root.path(), &world),
            SnapshotUsage {
                sets: expected_count,
                bytes: expected_total_bytes,
            }
        );

        let policy = SnapshotPolicy {
            every_secs: MIN_SNAPSHOT_INTERVAL_SECS,
            keep,
            max_age_secs: Some(25_000),
        };
        let plan = prune_plan(&listed, &policy, now_secs);
        if remove_sets(&plan).is_err() {
            return Err(TestCaseError::fail("first remove_sets failed"));
        }
        // Idempotent second call on already-removed files must succeed.
        if remove_sets(&plan).is_err() {
            return Err(TestCaseError::fail("second remove_sets failed"));
        }

        let Ok(remaining) = list_sets(root.path(), &world) else {
            return Err(TestCaseError::fail("post-prune list_sets failed"));
        };
        prop_assert_eq!(remaining.len() + plan.len(), listed.len());
        prop_assert!(noise_file.exists());
        prop_assert!(decoy_dir.is_dir());
    }
}

#[test]
fn fs_list_sets_errors_when_world_path_is_file_and_usage_defaults() -> anyhow::Result<()> {
    let root = tempfile::TempDir::new()?;
    let blocking_file = root.path().join("file-world");
    std::fs::write(&blocking_file, b"not a directory")?;

    assert!(list_sets(root.path(), "file-world").is_err());
    assert_eq!(usage(root.path(), "file-world"), SnapshotUsage::default());
    Ok(())
}

#[test]
fn world_snapshot_dir_rejects_dot_and_dotdot_and_documents_reserved_dir_name() -> anyhow::Result<()>
{
    let root = tempfile::TempDir::new()?;
    for invalid in ["", ".", "..", "../escape", "/abs", "a/b", "a\\b", "a\0b"] {
        assert!(
            world_snapshot_dir(root.path(), invalid).is_err(),
            "{invalid:?}"
        );
    }
    // Note: SNAPSHOT_DIR_NAME (".snapshots") is a single normal path component, so
    // `world_snapshot_dir` currently accepts it; reserved-name enforcement is outside
    // this helper (tracked in audit notes).
    let reserved = world_snapshot_dir(root.path(), SNAPSHOT_DIR_NAME)?;
    assert_eq!(reserved, root.path().join(SNAPSHOT_DIR_NAME));
    Ok(())
}
