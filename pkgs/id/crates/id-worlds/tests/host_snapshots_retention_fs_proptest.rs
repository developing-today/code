//! Property-based tests for `id_worlds::host_snapshots` retention, naming,
//! duration parsing, saturating accounting, and filesystem helpers.

use std::path::{Path, PathBuf};

use id_worlds::host_snapshots::{
    MIN_SNAPSHOT_INTERVAL_SECS, SNAPSHOT_EXTENSION, SnapshotPolicy, SnapshotRun, SnapshotSet,
    SnapshotUsage, is_due, list_sets, parse_duration_secs, parse_set_name, prune_plan, remove_sets,
    replaces_previous, set_file_name, usage, world_snapshot_dir,
};
use proptest::prelude::*;
use tempfile::TempDir;

fn make_set(world: &str, at_secs: u64, entries: u64, bytes: u64) -> SnapshotSet {
    SnapshotSet {
        world: world.to_owned(),
        path: PathBuf::from(format!(
            "/snapshots/{world}/{}",
            set_file_name(at_secs, entries)
        )),
        at_secs,
        entries,
        bytes,
    }
}

fn arb_policy() -> impl Strategy<Value = SnapshotPolicy> {
    (
        prop_oneof![
            Just(0u64),
            1u64..MIN_SNAPSHOT_INTERVAL_SECS,
            MIN_SNAPSHOT_INTERVAL_SECS..=86_400u64,
        ],
        0u32..=12u32,
        prop_oneof![
            Just(None),
            Just(Some(0u64)),
            (1u64..=86_400u64).prop_map(Some)
        ],
    )
        .prop_map(|(every_secs, keep, max_age_secs)| SnapshotPolicy {
            every_secs,
            keep,
            max_age_secs,
        })
}

proptest! {
    #[test]
    fn set_file_name_parse_roundtrip_and_lexicographic_order(
        a1 in any::<u64>(),
        e1 in any::<u64>(),
        a2 in any::<u64>(),
        e2 in any::<u64>(),
    ) {
        let name1 = set_file_name(a1, e1);
        let name2 = set_file_name(a2, e2);

        prop_assert_eq!(parse_set_name(&name1), Some((a1, e1)));
        prop_assert_eq!(parse_set_name(&name2), Some((a2, e2)));
        prop_assert_eq!(name1.cmp(&name2), (a1, e1).cmp(&(a2, e2)));
    }

    #[test]
    fn parse_set_name_rejects_malformed_inputs(
        short_digits in "[0-9]{1,19}",
        non_digit in "[a-zA-Z_]{20}",
        bad_ext in "[a-z]{1,6}".prop_filter("not snapshot ext", |ext| ext != SNAPSHOT_EXTENSION),
    ) {
        let short_name = format!("{short_digits}-00000000000000000001.{SNAPSHOT_EXTENSION}");
        prop_assert_eq!(parse_set_name(&short_name), None);

        let non_digit_name = format!("{non_digit}-00000000000000000001.{SNAPSHOT_EXTENSION}");
        prop_assert_eq!(parse_set_name(&non_digit_name), None);

        let wrong_ext = format!("00000000000000000001-00000000000000000001.{bad_ext}");
        prop_assert_eq!(parse_set_name(&wrong_ext), None);

        let overflow_name = format!("99999999999999999999-00000000000000000001.{SNAPSHOT_EXTENSION}");
        prop_assert_eq!(parse_set_name(&overflow_name), None);
    }

    #[test]
    fn snapshot_policy_validate_and_json_roundtrip(policy in arb_policy()) {
        let expected_ok = !policy.is_on()
            || (policy.every_secs >= MIN_SNAPSHOT_INTERVAL_SECS
                && policy.keep >= 1
                && policy.max_age_secs != Some(0));
        prop_assert_eq!(policy.validate().is_ok(), expected_ok);

        let encoded = serde_json::to_string(&policy);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<SnapshotPolicy, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(policy));
        }

        let extra_json = format!(
            "{{\"every_secs\":{},\"keep\":{},\"unknown_field\":true}}",
            policy.every_secs, policy.keep
        );
        let rejected: Result<SnapshotPolicy, _> = serde_json::from_str(&extra_json);
        prop_assert!(rejected.is_err());
    }

    #[test]
    fn replaces_previous_entry_and_digest_contract(
        prev_entries in 0u64..16u64,
        new_entries in 0u64..16u64,
        prev_digest in prop_oneof![
            Just(None),
            Just(Some(String::new())),
            "[a-f0-9]{1,8}".prop_map(Some),
        ],
        new_digest in prop_oneof![Just(String::new()), "[a-f0-9]{1,8}"],
    ) {
        let actual = replaces_previous(
            prev_entries,
            prev_digest.as_deref(),
            new_entries,
            &new_digest,
        );
        let expected = if prev_entries != new_entries {
            false
        } else {
            match prev_digest.as_deref() {
                Some(digest) if !digest.is_empty() && !new_digest.is_empty() => {
                    digest == new_digest
                }
                _ => true,
            }
        };
        prop_assert_eq!(actual, expected);
    }

    #[test]
    fn is_due_boundary_and_off_policy(
        policy in arb_policy(),
        has_newest in any::<bool>(),
        newest_at in any::<u64>(),
        now_secs in any::<u64>(),
    ) {
        let newest = has_newest.then(|| make_set("alpha", newest_at, 1, 64));
        let due = is_due(&policy, newest.as_ref(), now_secs);
        let expected = if !policy.is_on() {
            false
        } else {
            match newest {
                None => true,
                Some(ref set) => now_secs.saturating_sub(set.at_secs) >= policy.every_secs,
            }
        };
        prop_assert_eq!(due, expected);
    }

    #[test]
    fn prune_plan_never_prunes_newest_and_respects_keep_and_age(
        mut timestamps in prop::collection::vec(0u64..100_000u64, 0..16),
        policy in arb_policy(),
        now_secs in 0u64..200_000u64,
    ) {
        timestamps.sort_unstable();
        let sets: Vec<SnapshotSet> = timestamps
            .iter()
            .enumerate()
            .map(|(idx, &ts)| {
                let entries = u64::try_from(idx).unwrap_or(u64::MAX).saturating_add(1);
                make_set("world-a", ts, entries, 128)
            })
            .collect();

        let plan = prune_plan(&sets, &policy, now_secs);

        if !policy.is_on() || sets.len() <= 1 {
            prop_assert!(plan.is_empty());
        } else {
            let newest = &sets[sets.len() - 1];
            prop_assert!(!plan.contains(newest));

            let keep = usize::try_from(policy.keep.max(1)).unwrap_or(usize::MAX);
            let remaining = sets.len().saturating_sub(plan.len());
            prop_assert!(remaining >= 1);
            prop_assert!(remaining <= keep);

            let mut expected_plan = Vec::new();
            for (idx, set) in sets.iter().enumerate() {
                if idx + 1 == sets.len() {
                    continue;
                }
                let beyond_count = sets.len().saturating_sub(idx) > keep;
                let too_old = policy
                    .max_age_secs
                    .is_some_and(|max| now_secs.saturating_sub(set.at_secs) > max);
                if beyond_count || too_old {
                    expected_plan.push(set.clone());
                }
            }
            prop_assert_eq!(plan, expected_plan);
        }
    }

    #[test]
    fn world_snapshot_dir_accepts_plain_and_rejects_traversal(
        plain in "[a-z0-9_-]{1,24}",
        left in "[a-z0-9]{1,8}",
        right in "[a-z0-9]{1,8}",
    ) {
        let root = Path::new("/var/lib/id-worlds/.snapshots");
        let ok_dir = world_snapshot_dir(root, &plain);
        prop_assert!(ok_dir.is_ok());
        if let Ok(path) = ok_dir {
            prop_assert_eq!(path, root.join(&plain));
        }

        for bad in [
            String::new(),
            ".".to_owned(),
            "..".to_owned(),
            format!("/{plain}"),
            format!("{left}/{right}"),
            format!("{left}\\{right}"),
            format!("{left}\0{right}"),
            format!("../{plain}"),
        ] {
            prop_assert!(world_snapshot_dir(root, &bad).is_err());
        }
    }

    #[test]
    fn parse_duration_secs_scales_and_rejects_overflow(
        value in 0u64..=1_000_000u64,
        unit_idx in 0usize..5usize,
        leading_spaces in 0usize..3usize,
        trailing_spaces in 0usize..3usize,
    ) {
        let units = [("", 1u64), ("s", 1u64), ("m", 60u64), ("h", 3_600u64), ("d", 86_400u64)];
        let (unit, scale) = units[unit_idx];
        let text = format!(
            "{}{value}{unit}{}",
            " ".repeat(leading_spaces),
            " ".repeat(trailing_spaces)
        );
        let parsed = parse_duration_secs(&text);
        prop_assert_eq!(parsed.ok(), value.checked_mul(scale));

        let overflow_minutes = format!("{}m", (u64::MAX / 60).saturating_add(1));
        prop_assert!(parse_duration_secs(&overflow_minutes).is_err());

        let bad_unit = format!("{value}w");
        prop_assert!(parse_duration_secs(&bad_unit).is_err());
    }

    #[test]
    fn snapshot_usage_and_run_saturating_totals(
        u1_sets in any::<u64>(),
        u1_bytes in any::<u64>(),
        u2_sets in any::<u64>(),
        u2_bytes in any::<u64>(),
        taken_bytes in prop::collection::vec(any::<u64>(), 0..8),
        removed_bytes in prop::collection::vec(any::<u64>(), 0..8),
        fail_count in 0usize..4usize,
    ) {
        let a = SnapshotUsage {
            sets: u1_sets,
            bytes: u1_bytes,
        };
        let b = SnapshotUsage {
            sets: u2_sets,
            bytes: u2_bytes,
        };
        prop_assert_eq!(a.is_empty(), u1_sets == 0);
        let combined = a.saturating_add(b);
        prop_assert_eq!(combined.sets, u1_sets.saturating_add(u2_sets));
        prop_assert_eq!(combined.bytes, u1_bytes.saturating_add(u2_bytes));

        let run = SnapshotRun {
            taken: taken_bytes
                .iter()
                .enumerate()
                .map(|(i, &bytes)| make_set("w", u64::try_from(i).unwrap_or(0), 1, bytes))
                .collect(),
            removed: removed_bytes
                .iter()
                .enumerate()
                .map(|(i, &bytes)| make_set("w", u64::try_from(i).unwrap_or(0), 1, bytes))
                .collect(),
            failed: (0..fail_count)
                .map(|i| (format!("w-{i}"), "err".to_owned()))
                .collect(),
        };
        prop_assert_eq!(
            run.is_empty(),
            taken_bytes.is_empty() && removed_bytes.is_empty() && fail_count == 0
        );
        prop_assert_eq!(run.has_failures(), fail_count > 0);
        prop_assert_eq!(
            run.bytes_taken(),
            taken_bytes.iter().copied().fold(0u64, u64::saturating_add)
        );
        prop_assert_eq!(
            run.bytes_removed(),
            removed_bytes.iter().copied().fold(0u64, u64::saturating_add)
        );
    }

    #[test]
    fn list_sets_usage_and_remove_sets_filesystem_roundtrip(
        items in prop::collection::vec((1u64..10_000u64, 1u64..500u64, 0usize..64usize), 1..8),
    ) {
        let tmp = TempDir::new();
        prop_assert!(tmp.is_ok());
        if let Ok(dir) = tmp {
            let world = "demo-world";
            let world_dir = dir.path().join(world);
            prop_assert!(std::fs::create_dir_all(&world_dir).is_ok());

            let mut expected = std::collections::BTreeMap::<(u64, u64), u64>::new();
            for (at_secs, entries, len) in items {
                let fname = set_file_name(at_secs, entries);
                let payload = vec![b'x'; len];
                prop_assert!(std::fs::write(world_dir.join(&fname), &payload).is_ok());
                expected.insert((at_secs, entries), u64::try_from(len).unwrap_or(u64::MAX));
            }

            // Non-snapshot file and directory with snapshot-like name must both be ignored.
            prop_assert!(std::fs::write(world_dir.join("notes.tmp"), b"ignore").is_ok());
            let dir_mimic = world_dir.join(set_file_name(99_999, 999));
            prop_assert!(std::fs::create_dir_all(&dir_mimic).is_ok());

            let listed = list_sets(dir.path(), world);
            prop_assert!(listed.is_ok());
            if let Ok(sets) = listed {
                let got_keys: Vec<(u64, u64)> = sets.iter().map(|s| (s.at_secs, s.entries)).collect();
                let exp_keys: Vec<(u64, u64)> = expected.keys().copied().collect();
                prop_assert_eq!(got_keys, exp_keys);

                let u = usage(dir.path(), world);
                let exp_sets = u64::try_from(expected.len()).unwrap_or(u64::MAX);
                let exp_bytes: u64 = expected.values().copied().fold(0u64, u64::saturating_add);
                prop_assert_eq!(u, SnapshotUsage { sets: exp_sets, bytes: exp_bytes });

                prop_assert!(remove_sets(&sets).is_ok());
                // Removing already-deleted sets is idempotent.
                prop_assert!(remove_sets(&sets).is_ok());

                let after = list_sets(dir.path(), world);
                prop_assert!(after.is_ok());
                if let Ok(remaining) = after {
                    prop_assert!(remaining.is_empty());
                }
            }
        }
    }
}
