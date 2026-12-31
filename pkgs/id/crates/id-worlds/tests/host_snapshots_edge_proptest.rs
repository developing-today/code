//! Property-based edge tests for `id_worlds::host_snapshots` (Refs #20785).

use std::collections::BTreeMap;
use std::path::PathBuf;

use proptest::prelude::*;
use tempfile::TempDir;

use id_worlds::host_snapshots::{
    MIN_SNAPSHOT_INTERVAL_SECS, SnapshotPolicy, SnapshotRun, SnapshotSet, SnapshotUsage, is_due,
    list_sets, parse_duration_secs, parse_set_name, prune_plan, remove_sets, replaces_previous,
    set_file_name, usage, world_snapshot_dir,
};

fn policy_strategy() -> impl Strategy<Value = SnapshotPolicy> {
    (
        prop_oneof![
            Just(0u64),
            1u64..MIN_SNAPSHOT_INTERVAL_SECS,
            MIN_SNAPSHOT_INTERVAL_SECS..100_000,
        ],
        prop_oneof![Just(0u32), 1u32..16],
        prop_oneof![Just(None), Just(Some(0u64)), (1u64..100_000).prop_map(Some)],
    )
        .prop_map(|(every_secs, keep, max_age_secs)| SnapshotPolicy {
            every_secs,
            keep,
            max_age_secs,
        })
}

fn snapshot_set_strategy() -> impl Strategy<Value = SnapshotSet> {
    (0u64..1_000_000, 0u64..10_000, any::<u64>()).prop_map(|(at_secs, entries, bytes)| {
        SnapshotSet {
            world: String::from("demo"),
            path: PathBuf::from(set_file_name(at_secs, entries)),
            at_secs,
            entries,
            bytes,
        }
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn snapshot_policy_validate_and_json_roundtrip_unknown_field_rejection(
        policy in policy_strategy()
    ) {
        prop_assert_eq!(policy.is_on(), policy.every_secs > 0);
        let expected_valid = !policy.is_on()
            || (policy.every_secs >= MIN_SNAPSHOT_INTERVAL_SECS
                && policy.keep >= 1
                && policy.max_age_secs != Some(0));
        prop_assert_eq!(policy.validate().is_ok(), expected_valid);

        let encoded = serde_json::to_string(&policy)
            .map_err(|err| TestCaseError::fail(format!("serialize policy failed: {err}")))?;
        let decoded: SnapshotPolicy = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize policy failed: {err}")))?;
        prop_assert_eq!(decoded, policy);

        let mut value = serde_json::to_value(policy)
            .map_err(|err| TestCaseError::fail(format!("to_value policy failed: {err}")))?;
        if let Some(obj) = value.as_object_mut() {
            obj.insert(String::from("unknown_extra_field"), serde_json::json!(1));
        }
        let with_unknown = serde_json::from_value::<SnapshotPolicy>(value);
        prop_assert!(with_unknown.is_err());
    }

    #[test]
    fn parse_duration_secs_valid_units_and_overflow_rejection(
        value in any::<u64>(),
        unit_idx in 0usize..5,
        lead_spaces in 0usize..3,
        trail_spaces in 0usize..3,
        bad_suffix in "[a-ce-gi-ln-rt-zA-Z]{1,4}"
    ) {
        let (unit, scale): (&str, u64) = match unit_idx {
            0 => ("", 1),
            1 => ("s", 1),
            2 => ("m", 60),
            3 => ("h", 3_600),
            _ => ("d", 86_400),
        };
        let input = format!(
            "{}{value}{unit}{}",
            " ".repeat(lead_spaces),
            " ".repeat(trail_spaces)
        );
        match value.checked_mul(scale) {
            Some(expected) => {
                let parsed = parse_duration_secs(&input).map_err(|err| {
                    TestCaseError::fail(format!("expected Ok({expected}) for {input:?}: {err:#}"))
                })?;
                prop_assert_eq!(parsed, expected);
            }
            None => {
                prop_assert!(parse_duration_secs(&input).is_err());
            }
        }

        let bad_input = format!("10{bad_suffix}");
        prop_assert!(parse_duration_secs(&bad_input).is_err());
    }

    #[test]
    fn replaces_previous_entries_and_digest_contract(
        prev_entries in any::<u64>(),
        new_entries in any::<u64>(),
        prev_digest in prop::option::of("[0-9a-f]{0,8}"),
        new_digest in "[0-9a-f]{0,8}"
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
                Some(prev) if !prev.is_empty() && !new_digest.is_empty() => prev == new_digest,
                _ => true,
            }
        };
        prop_assert_eq!(actual, expected);
    }

    #[test]
    fn world_snapshot_dir_list_sets_usage_and_remove_sets_idempotency(
        world in "[a-z][a-z0-9_-]{0,15}",
        invalid_world in prop_oneof![
            Just(String::new()),
            Just(String::from(".")),
            Just(String::from("..")),
            "[a-z]{1,4}/[a-z]{1,4}",
            "[a-z]{1,4}\\\\[a-z]{1,4}",
            "[a-z]{1,4}\0[a-z]{1,4}",
        ],
        entries in prop::collection::btree_map(
            (0u64..100_000, 0u64..10_000),
            0usize..256,
            0..8
        )
    ) {
        let tmp = TempDir::new()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let root = tmp.path();

        prop_assert!(world_snapshot_dir(root, &invalid_world).is_err());
        prop_assert!(list_sets(root, &invalid_world).is_err());
        prop_assert_eq!(usage(root, &invalid_world), SnapshotUsage::default());

        let dir = world_snapshot_dir(root, &world)
            .map_err(|err| TestCaseError::fail(format!("valid world_snapshot_dir failed: {err:#}")))?;
        prop_assert_eq!(&dir, &root.join(&world));
        let missing_dir_sets = list_sets(root, &world)
            .map_err(|err| TestCaseError::fail(format!("missing dir list_sets failed: {err:#}")))?;
        prop_assert!(missing_dir_sets.is_empty());

        std::fs::create_dir_all(&dir)
            .map_err(|err| TestCaseError::fail(format!("create_dir_all failed: {err}")))?;
        std::fs::write(dir.join("notes.tmp"), b"ignore-me")
            .map_err(|err| TestCaseError::fail(format!("write noise file failed: {err}")))?;

        let mut expected_bytes = 0u64;
        for (&(at_secs, count), &len) in &entries {
            let name = set_file_name(at_secs, count);
            prop_assert_eq!(parse_set_name(&name), Some((at_secs, count)));
            let payload = vec![b'x'; len];
            std::fs::write(dir.join(&name), &payload)
                .map_err(|err| TestCaseError::fail(format!("write set file failed: {err}")))?;
            let len_u64 = u64::try_from(len)
                .map_err(|err| TestCaseError::fail(format!("len conversion failed: {err}")))?;
            expected_bytes = expected_bytes.saturating_add(len_u64);
        }

        let listed = list_sets(root, &world)
            .map_err(|err| TestCaseError::fail(format!("list_sets failed: {err:#}")))?;
        prop_assert_eq!(listed.len(), entries.len());
        for pair in listed.windows(2) {
            let left = (pair[0].at_secs, pair[0].entries);
            let right = (pair[1].at_secs, pair[1].entries);
            prop_assert!(left <= right);
        }
        let expected_sets = u64::try_from(entries.len())
            .map_err(|err| TestCaseError::fail(format!("set count conversion failed: {err}")))?;
        prop_assert_eq!(
            usage(root, &world),
            SnapshotUsage {
                sets: expected_sets,
                bytes: expected_bytes,
            }
        );

        remove_sets(&listed)
            .map_err(|err| TestCaseError::fail(format!("remove_sets first pass failed: {err:#}")))?;
        remove_sets(&listed)
            .map_err(|err| TestCaseError::fail(format!("remove_sets second pass failed: {err:#}")))?;
        let post_remove_sets = list_sets(root, &world)
            .map_err(|err| TestCaseError::fail(format!("post-remove list_sets failed: {err:#}")))?;
        prop_assert!(post_remove_sets.is_empty());
        prop_assert!(usage(root, &world).is_empty());
    }

    #[test]
    fn is_due_prune_plan_and_saturating_accounting_invariants(
        policy in policy_strategy(),
        now_secs in 0u64..2_000_000,
        mut sets in prop::collection::vec(snapshot_set_strategy(), 0..8),
        extra_usage in (any::<u64>(), any::<u64>()),
        fail_count in 0usize..3
    ) {
        sets.sort_by(|a, b| (a.at_secs, a.entries).cmp(&(b.at_secs, b.entries)));

        prop_assert!(!is_due(&SnapshotPolicy::OFF, sets.last(), now_secs));
        prop_assert!(prune_plan(&sets, &SnapshotPolicy::OFF, now_secs).is_empty());

        if policy.is_on() {
            prop_assert!(is_due(&policy, None, now_secs));
            if let Some(newest) = sets.last() {
                prop_assert_eq!(
                    is_due(&policy, Some(newest), now_secs),
                    now_secs.saturating_sub(newest.at_secs) >= policy.every_secs
                );
            }
        } else {
            prop_assert!(!is_due(&policy, sets.last(), now_secs));
        }

        let plan = prune_plan(&sets, &policy, now_secs);
        if !policy.is_on() || sets.len() <= 1 {
            prop_assert!(plan.is_empty());
        } else {
            prop_assert!(plan.len() < sets.len());
            if let Some(newest) = sets.last() {
                let newest_count_in_sets = sets.iter().filter(|s| *s == newest).count();
                let newest_count_in_plan = plan.iter().filter(|s| *s == newest).count();
                prop_assert!(newest_count_in_plan < newest_count_in_sets);
            }
        }

        let u1 = SnapshotUsage {
            sets: u64::try_from(sets.len()).unwrap_or(u64::MAX),
            bytes: sets.iter().fold(0u64, |acc, s| acc.saturating_add(s.bytes)),
        };
        let u2 = SnapshotUsage {
            sets: extra_usage.0,
            bytes: extra_usage.1,
        };
        let combined = u1.saturating_add(u2);
        prop_assert_eq!(combined.sets, u1.sets.saturating_add(u2.sets));
        prop_assert_eq!(combined.bytes, u1.bytes.saturating_add(u2.bytes));

        let mut failed_map = BTreeMap::new();
        for idx in 0..fail_count {
            failed_map.insert(format!("w{idx}"), String::from("err"));
        }
        let run = SnapshotRun {
            taken: sets.clone(),
            removed: plan,
            failed: failed_map.into_iter().collect(),
        };
        prop_assert_eq!(
            run.is_empty(),
            run.taken.is_empty() && run.removed.is_empty() && run.failed.is_empty()
        );
        prop_assert_eq!(run.has_failures(), fail_count > 0);
        prop_assert_eq!(
            run.bytes_taken(),
            run.taken.iter().fold(0u64, |acc, s| acc.saturating_add(s.bytes))
        );
        prop_assert_eq!(
            run.bytes_removed(),
            run.removed.iter().fold(0u64, |acc, s| acc.saturating_add(s.bytes))
        );
    }
}
