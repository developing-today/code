//! Property-based invariant tests for `creator_growth` (#20785).
//!
//! Exercises `GrowthBuilder` author-key validation and duplicate-world refusal,
//! day-bucket join conservation, returning-key privacy suppression at
//! `RETENTION_MIN_BUCKET`, torn-tail handling, JSON schema-version round-trips,
//! and malformed/mismatched journal rejection.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;

use id_worlds::creator_growth::{
    AuthorGrowth, BucketCount, GROWTH_SCHEMA_VERSION, GrowthBuilder, GrowthError,
    RETENTION_MIN_BUCKET,
};
use proptest::prelude::*;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;
const DAY_ZERO: u64 = 1_794_873_600_000;

fn valid_author_strategy() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}".prop_map(String::from)
}

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}".prop_map(String::from)
}

fn header_line(world_id: &str, version: u32) -> String {
    format!(
        "{}\n",
        serde_json::json!({
            "entry": "created",
            "world_id": world_id,
            "version": version,
        })
    )
}

fn issued_line(participant_id: u64, issued_at: Option<u64>) -> String {
    let mut entry = serde_json::json!({
        "entry": "issued",
        "participant": {"id": participant_id, "display_name": format!("u-{participant_id}")},
        "digest": "ab".repeat(32),
        "scopes": 1,
    });
    if let Some(ts) = issued_at {
        entry["issued_at"] = serde_json::json!(ts);
    }
    format!("{entry}\n")
}

proptest! {
    #[test]
    fn growth_builder_author_validation_and_duplicate_world_rejection(
        author in valid_author_strategy(),
        built_at_ms in any::<u64>(),
        world_id in world_id_strategy(),
        short_len in 0_usize..64_usize,
    ) {
        let short_author = "a".repeat(short_len);
        prop_assert!(matches!(
            GrowthBuilder::new(&short_author, built_at_ms),
            Err(GrowthError::Author)
        ));

        let upper_author = "A".repeat(64);
        prop_assert!(matches!(
            GrowthBuilder::new(&upper_author, built_at_ms),
            Err(GrowthError::Author)
        ));

        let mut builder = match GrowthBuilder::new(&author, built_at_ms) {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "valid 64-hex author must succeed, got {err:?}");
                return Ok(());
            }
        };

        let journal = header_line(&world_id, 1);
        prop_assert!(builder.add_world(&world_id, Cursor::new(journal.as_bytes())).is_ok());

        let dup = builder.add_world(&world_id, Cursor::new(journal.as_bytes()));
        prop_assert!(matches!(dup, Err(GrowthError::DuplicateWorld(ref w)) if w == &world_id));

        let view = builder.finish();
        prop_assert_eq!(view.schema_version, GROWTH_SCHEMA_VERSION);
        prop_assert_eq!(&view.author, &author);
        prop_assert_eq!(view.built_at_ms, built_at_ms);
        prop_assert_eq!(view.worlds.len(), 1);
        prop_assert!(view.world(&world_id).is_some());
    }

    #[test]
    fn journal_join_conservation_suppression_threshold_and_json_roundtrip(
        author in valid_author_strategy(),
        world_id in world_id_strategy(),
        built_at_ms in any::<u64>(),
        events in prop::collection::vec(
            (1_u64..12_u64, prop::option::of((0_u64..4_u64, 0_u64..DAY_MS))),
            0..32,
        ),
        append_torn_tail in any::<bool>(),
    ) {
        let mut journal = header_line(&world_id, 1);
        let mut expected_keys_by_day: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
        let mut expected_joins_by_day: BTreeMap<u64, u64> = BTreeMap::new();
        let mut expected_undated = 0_u64;

        for (participant_id, maybe_time) in &events {
            let issued_at = maybe_time.map(|(day_idx, offset)| DAY_ZERO + day_idx * DAY_MS + offset);
            journal.push_str(&issued_line(*participant_id, issued_at));
            match issued_at {
                Some(ts) => {
                    let day_start = ts - (ts % DAY_MS);
                    *expected_joins_by_day.entry(day_start).or_default() += 1;
                    expected_keys_by_day
                        .entry(day_start)
                        .or_default()
                        .insert(*participant_id);
                }
                None => expected_undated += 1,
            }
        }

        if append_torn_tail {
            journal.push_str("{\"entry\":\"issued\",\"partial\":true");
        }

        let mut builder = match GrowthBuilder::new(&author, built_at_ms) {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "valid author must succeed, got {err:?}");
                return Ok(());
            }
        };
        prop_assert!(builder.add_world(&world_id, Cursor::new(journal.as_bytes())).is_ok());

        let view = builder.finish();
        let Some(wg) = view.world(&world_id) else {
            prop_assert!(false, "world missing from finished AuthorGrowth");
            return Ok(());
        };

        prop_assert_eq!(wg.torn_tail, append_torn_tail);
        prop_assert_eq!(wg.undated_joins, expected_undated);
        prop_assert_eq!(wg.total_joins, u64::try_from(events.len()).unwrap_or(u64::MAX));

        let dated_sum: u64 = wg.buckets.iter().map(|b| b.joins).sum();
        prop_assert_eq!(dated_sum.saturating_add(wg.undated_joins), wg.total_joins);

        // Verify strictly ascending day boundaries and exact retention suppression.
        let mut seen: BTreeSet<u64> = BTreeSet::new();
        let mut prev_day: Option<u64> = None;
        prop_assert_eq!(wg.buckets.len(), expected_keys_by_day.len());

        for (bucket, (expected_day, keys)) in wg.buckets.iter().zip(expected_keys_by_day.iter()) {
            prop_assert_eq!(bucket.day_start_ms, *expected_day);
            prop_assert_eq!(bucket.day_start_ms % DAY_MS, 0);
            if let Some(prev) = prev_day {
                prop_assert!(bucket.day_start_ms > prev);
            }
            prev_day = Some(bucket.day_start_ms);

            let exp_joins = expected_joins_by_day.get(expected_day).copied().unwrap_or(0);
            prop_assert_eq!(bucket.joins, exp_joins);

            let returning = u64::try_from(keys.intersection(&seen).count()).unwrap_or(u64::MAX);
            if returning < RETENTION_MIN_BUCKET {
                prop_assert_eq!(bucket.returning, BucketCount::BelowThreshold);
            } else {
                prop_assert_eq!(bucket.returning, BucketCount::Reported(returning));
            }
            seen.extend(keys.iter().copied());
        }

        // JSON round-trip and schema version gate.
        let encoded = match view.to_json() {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "AuthorGrowth::to_json failed: {err:?}");
                return Ok(());
            }
        };
        prop_assert_eq!(AuthorGrowth::from_json(&encoded), Some(view.clone()));

        let mut wrong_version = view;
        wrong_version.schema_version = GROWTH_SCHEMA_VERSION.saturating_add(1);
        if let Ok(bad_json) = wrong_version.to_json() {
            prop_assert_eq!(AuthorGrowth::from_json(&bad_json), None);
        }
    }

    #[test]
    fn journal_header_and_world_mismatch_rejection(
        author in valid_author_strategy(),
        world_id in world_id_strategy(),
        bad_version in prop_oneof![Just(0_u32), 100_u32..500_u32],
    ) {
        let mut builder = match GrowthBuilder::new(&author, 0) {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "valid author must succeed, got {err:?}");
                return Ok(());
            }
        };

        // Empty journal -> MissingHeader
        prop_assert!(matches!(
            builder.add_world(&world_id, Cursor::new(b"")),
            Err(GrowthError::MissingHeader { .. })
        ), "assertion failed");

        // Wrong world_id -> WrongWorld
        let other_world = format!("{world_id}-other");
        let wrong_world_journal = header_line(&other_world, 1);
        prop_assert!(matches!(
            builder.add_world(&world_id, Cursor::new(wrong_world_journal.as_bytes())),
            Err(GrowthError::WrongWorld { ref found, .. }) if found == &other_world
        ), "assertion failed");

        // Unsupported version -> UnsupportedJournalVersion
        let bad_ver_journal = header_line(&world_id, bad_version);
        prop_assert!(matches!(
            builder.add_world(&world_id, Cursor::new(bad_ver_journal.as_bytes())),
            Err(GrowthError::UnsupportedJournalVersion { version, .. }) if version == bad_version
        ), "assertion failed");

        // Builder remains unchanged after all rejected worlds.
        prop_assert!(builder.finish().worlds.is_empty());
    }
}
