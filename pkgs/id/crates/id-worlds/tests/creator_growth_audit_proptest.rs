//! Property-based audit tests for `id_worlds::creator_growth`.
//!
//! Verifies author hex-key validation, UTC day-boundary bucketing,
//! returning-key retention suppression (`RETENTION_MIN_BUCKET`), undated join
//! isolation, torn-tail handling, fail-closed journal error paths, and
//! schema-versioned `AuthorGrowth` JSON round-tripping.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use id_worlds::creator_growth::{
    AuthorGrowth, BucketCount, DayBucket, GROWTH_SCHEMA_VERSION, GrowthBuilder, GrowthError,
    RETENTION_MIN_BUCKET,
};
use proptest::prelude::*;

const DAY_MS: u64 = 86_400_000;
const BASE_DAY: u64 = 1_794_873_600_000;

fn encode_hex_32(bytes: [u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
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
        "participant": {
            "id": participant_id,
            "display_name": format!("visitor-{participant_id}"),
        },
        "digest": "cd".repeat(32),
        "scopes": 1,
    });
    if let Some(at) = issued_at {
        entry["issued_at"] = serde_json::json!(at);
    }
    format!("{entry}\n")
}

fn arb_world_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,16}"
}

proptest! {
    #[test]
    fn growth_builder_author_validation_accepts_32_byte_lowercase_hex_only(
        raw_bytes in prop::array::uniform32(any::<u8>()),
        built_at_ms in any::<u64>(),
    ) {
        let valid = encode_hex_32(raw_bytes);
        let builder = GrowthBuilder::new(&valid, built_at_ms);
        prop_assert!(builder.is_ok());

        let short = &valid[..62];
        prop_assert!(matches!(GrowthBuilder::new(short, built_at_ms), Err(GrowthError::Author)), "expected the asserted error variant");

        let mut bad_char = valid.clone();
        bad_char.pop();
        bad_char.push('g');
        prop_assert!(matches!(
            GrowthBuilder::new(&bad_char, built_at_ms),
            Err(GrowthError::Author)
        ), "expected the asserted error variant");

        let upper = valid.to_ascii_uppercase();
        if upper != valid {
            prop_assert!(matches!(
                GrowthBuilder::new(&upper, built_at_ms),
                Err(GrowthError::Author)
            ), "expected the asserted error variant");
        }
    }

    #[test]
    fn growth_builder_day_bucketing_retention_suppression_and_undated_joins(
        raw_bytes in prop::array::uniform32(any::<u8>()),
        world_id in arb_world_id(),
        dated_events in prop::collection::vec((0_u64..5, 0_u64..DAY_MS, 1_u64..14), 0..40),
        undated_ids in prop::collection::vec(1_u64..30, 0..8),
    ) {
        let author = encode_hex_32(raw_bytes);
        let Ok(mut builder) = GrowthBuilder::new(&author, BASE_DAY + 10 * DAY_MS) else {
            return Err(TestCaseError::fail("valid 32-byte hex author rejected"));
        };

        let mut journal = header_line(&world_id, 1);
        let mut expected_joins_by_day: BTreeMap<u64, u64> = BTreeMap::new();
        let mut expected_keys_by_day: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();

        for (day_idx, offset_ms, pid) in &dated_events {
            let day_start = BASE_DAY + day_idx * DAY_MS;
            let ts = day_start + offset_ms;
            journal.push_str(&issued_line(*pid, Some(ts)));
            let slot = expected_joins_by_day.entry(day_start).or_default();
            *slot = slot.saturating_add(1);
            expected_keys_by_day.entry(day_start).or_default().insert(*pid);
        }
        for pid in &undated_ids {
            journal.push_str(&issued_line(*pid, None));
        }

        let Ok(()) = builder.add_world(&world_id, journal.as_bytes()) else {
            return Err(TestCaseError::fail("valid journal rejected by add_world"));
        };
        let growth = builder.finish();
        let Some(world) = growth.world(&world_id) else {
            return Err(TestCaseError::fail("projected world missing from AuthorGrowth"));
        };

        let dated_total = u64::try_from(dated_events.len()).unwrap_or(u64::MAX);
        let undated_total = u64::try_from(undated_ids.len()).unwrap_or(u64::MAX);
        let expected_total = dated_total.saturating_add(undated_total);

        prop_assert!(!world.torn_tail);
        prop_assert_eq!(world.journal_version, 1);
        prop_assert_eq!(world.undated_joins, undated_total);
        prop_assert_eq!(world.total_joins, expected_total);
        prop_assert_eq!(world.journal_entries, expected_total.saturating_add(1));

        let mut seen: BTreeSet<u64> = BTreeSet::new();
        let mut expected_buckets = Vec::new();
        for (day_start, keys) in expected_keys_by_day {
            let returning = u64::try_from(keys.intersection(&seen).count()).unwrap_or(u64::MAX);
            expected_buckets.push(DayBucket {
                day_start_ms: day_start,
                joins: expected_joins_by_day.get(&day_start).copied().unwrap_or(0),
                returning: if returning < RETENTION_MIN_BUCKET {
                    BucketCount::BelowThreshold
                } else {
                    BucketCount::Reported(returning)
                },
            });
            seen.extend(keys);
        }
        prop_assert_eq!(&world.buckets, &expected_buckets);

        let bucket_join_sum: u64 = world.buckets.iter().map(|b| b.joins).sum();
        prop_assert_eq!(bucket_join_sum.saturating_add(world.undated_joins), world.total_joins);
        for pair in world.buckets.windows(2) {
            prop_assert!(pair[0].day_start_ms < pair[1].day_start_ms);
        }
    }

    #[test]
    fn growth_builder_torn_tail_and_duplicate_world_invariants(
        raw_bytes in prop::array::uniform32(any::<u8>()),
        world_id in arb_world_id(),
        tail_fragment in "[a-zA-Z0-9{}:\", _-]{1,40}",
    ) {
        let author = encode_hex_32(raw_bytes);
        let Ok(mut builder) = GrowthBuilder::new(&author, BASE_DAY) else {
            return Err(TestCaseError::fail("valid author rejected"));
        };

        let mut journal = header_line(&world_id, 1);
        journal.push_str(&issued_line(1, Some(BASE_DAY + 500)));
        journal.push_str(&tail_fragment);

        let Ok(()) = builder.add_world(&world_id, journal.as_bytes()) else {
            return Err(TestCaseError::fail("journal with torn tail should succeed"));
        };
        let dup = builder.add_world(&world_id, header_line(&world_id, 1).as_bytes());
        prop_assert!(matches!(dup, Err(GrowthError::DuplicateWorld(ref w)) if w == &world_id), "expected the asserted error variant");

        let growth = builder.finish();
        let Some(world) = growth.world(&world_id) else {
            return Err(TestCaseError::fail("projected world missing"));
        };
        prop_assert!(world.torn_tail);
        prop_assert_eq!(world.total_joins, 1);
        prop_assert_eq!(world.journal_entries, 2);
    }

    #[test]
    fn growth_builder_header_and_malformed_line_errors_leave_builder_unchanged(
        raw_bytes in prop::array::uniform32(any::<u8>()),
        world_id in arb_world_id(),
    ) {
        let author = encode_hex_32(raw_bytes);
        let Ok(mut builder) = GrowthBuilder::new(&author, BASE_DAY) else {
            return Err(TestCaseError::fail("valid author rejected"));
        };

        prop_assert!(matches!(
            builder.add_world(&world_id, b"".as_slice()),
            Err(GrowthError::MissingHeader { .. })
        ), "expected the asserted error variant");

        let other_world = format!("{world_id}-other");
        let wrong_world_journal = header_line(&other_world, 1);
        prop_assert!(matches!(
            builder.add_world(&world_id, wrong_world_journal.as_bytes()),
            Err(GrowthError::WrongWorld { .. })
        ), "expected the asserted error variant");

        let zero_ver_journal = header_line(&world_id, 0);
        prop_assert!(matches!(
            builder.add_world(&world_id, zero_ver_journal.as_bytes()),
            Err(GrowthError::UnsupportedJournalVersion { version: 0, .. })
        ), "expected the asserted error variant");

        let mut malformed_journal = header_line(&world_id, 1);
        malformed_journal.push_str("{not-valid-json\n");
        prop_assert!(matches!(
            builder.add_world(&world_id, malformed_journal.as_bytes()),
            Err(GrowthError::Malformed { line: 2, .. })
        ), "expected the asserted error variant");

        let growth = builder.finish();
        prop_assert!(growth.worlds.is_empty());
    }

    #[test]
    fn author_growth_json_roundtrip_and_schema_version_gate(
        raw_bytes in prop::array::uniform32(any::<u8>()),
        built_at_ms in any::<u64>(),
        world_a in "[a-m][a-z0-9-]{1,10}",
        world_b in "[n-z][a-z0-9-]{1,10}",
        wrong_version in 2_u32..100,
    ) {
        let author = encode_hex_32(raw_bytes);
        let Ok(mut builder) = GrowthBuilder::new(&author, built_at_ms) else {
            return Err(TestCaseError::fail("valid author rejected"));
        };
        let mut ja = header_line(&world_a, 1);
        ja.push_str(&issued_line(1, Some(BASE_DAY + 1_000)));
        let mut jb = header_line(&world_b, 1);
        jb.push_str(&issued_line(2, None));

        prop_assert!(builder.add_world(&world_b, jb.as_bytes()).is_ok());
        prop_assert!(builder.add_world(&world_a, ja.as_bytes()).is_ok());

        let growth = builder.finish();
        prop_assert_eq!(growth.schema_version, GROWTH_SCHEMA_VERSION);
        prop_assert_eq!(growth.worlds.len(), 2);
        prop_assert!(growth.worlds[0].world_id < growth.worlds[1].world_id);

        let Ok(json) = growth.to_json() else {
            return Err(TestCaseError::fail("AuthorGrowth::to_json failed"));
        };
        prop_assert_eq!(AuthorGrowth::from_json(&json), Some(growth));

        let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&json) else {
            return Err(TestCaseError::fail("AuthorGrowth JSON failed to parse as Value"));
        };
        if let Some(obj) = val.as_object_mut() {
            obj.insert("schema_version".to_owned(), serde_json::json!(wrong_version));
        }
        let Ok(bad_ver_json) = serde_json::to_string(&val) else {
            return Err(TestCaseError::fail("mutated Value failed to serialize"));
        };
        prop_assert_eq!(AuthorGrowth::from_json(&bad_ver_json), None);

        let Ok(mut val2) = serde_json::from_str::<serde_json::Value>(&json) else {
            return Err(TestCaseError::fail("AuthorGrowth JSON failed to parse as Value"));
        };
        if let Some(obj) = val2.as_object_mut() {
            obj.insert("extra_unknown_key".to_owned(), serde_json::json!(1));
        }
        let Ok(extra_json) = serde_json::to_string(&val2) else {
            return Err(TestCaseError::fail("mutated Value failed to serialize"));
        };
        prop_assert_eq!(AuthorGrowth::from_json(&extra_json), None);
    }
}
