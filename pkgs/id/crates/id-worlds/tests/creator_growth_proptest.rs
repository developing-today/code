//! Property-based tests for `id_worlds::creator_growth`.

use std::collections::BTreeSet;
use std::io::Cursor;

use id_worlds::creator_growth::{
    AuthorGrowth, BucketCount, GROWTH_SCHEMA_VERSION, GrowthBuilder, GrowthError,
    RETENTION_MIN_BUCKET,
};
use proptest::prelude::*;
use serde_json::json;

const DAY_MS: u64 = 86_400_000;
const DAY_ZERO: u64 = 1_794_873_600_000;

fn encode_hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn header_line(world_id: &str, version: u32) -> String {
    format!(
        "{}\n",
        json!({ "entry": "created", "world_id": world_id, "version": version })
    )
}

fn issued_line(participant_id: u64, at: Option<u64>) -> String {
    let mut entry = json!({
        "entry": "issued",
        "participant": { "id": participant_id, "display_name": format!("u-{participant_id}") },
        "digest": "ab".repeat(32),
        "scopes": 1,
    });
    if let Some(ts) = at {
        entry["issued_at"] = json!(ts);
    }
    format!("{entry}\n")
}

proptest! {
    #[test]
    fn builder_validates_author_key_hex(
        author_bytes in any::<[u8; 32]>(),
        bad_author in "[A-F]{64}|[0-9a-f]{0,63}|[0-9a-f]{65,80}",
        built_at_ms in any::<u64>(),
    ) {
        let good = encode_hex_lower(&author_bytes);
        let builder = GrowthBuilder::new(&good, built_at_ms)
            .map_err(|e| TestCaseError::fail(format!("valid author failed: {e}")))?;
        let view = builder.finish();
        prop_assert_eq!(view.schema_version, GROWTH_SCHEMA_VERSION);
        prop_assert_eq!(view.author.as_str(), good.as_str());
        prop_assert_eq!(view.built_at_ms, built_at_ms);
        prop_assert!(view.worlds.is_empty());

        prop_assert!(matches!(
            GrowthBuilder::new(&bad_author, built_at_ms),
            Err(GrowthError::Author)
        ));
    }

    #[test]
    fn bucket_totals_suppression_threshold_and_json_roundtrip(
        author_bytes in any::<[u8; 32]>(),
        world_id in "[a-z][a-z0-9_-]{1,16}",
        day0_keys in prop::collection::vec(1u64..=20, 1..=12),
        day1_keys in prop::collection::vec(1u64..=20, 1..=12),
        undated_keys in prop::collection::vec(1u64..=20, 0..=6),
        offset0 in 0u64..DAY_MS,
        offset1 in 0u64..DAY_MS,
        built_at_ms in any::<u64>(),
    ) {
        let author = encode_hex_lower(&author_bytes);
        let mut journal = header_line(&world_id, 1);
        for &k in &day0_keys {
            journal.push_str(&issued_line(k, Some(DAY_ZERO.saturating_add(offset0))));
        }
        let day1_start = DAY_ZERO.saturating_add(DAY_MS);
        for &k in &day1_keys {
            journal.push_str(&issued_line(k, Some(day1_start.saturating_add(offset1))));
        }
        for &k in &undated_keys {
            journal.push_str(&issued_line(k, None));
        }

        let mut builder = GrowthBuilder::new(&author, built_at_ms)
            .map_err(|e| TestCaseError::fail(format!("builder::new failed: {e}")))?;
        builder
            .add_world(&world_id, Cursor::new(journal.as_bytes()))
            .map_err(|e| TestCaseError::fail(format!("add_world failed: {e}")))?;

        // Duplicate world must fail closed.
        prop_assert!(matches!(
            builder.add_world(&world_id, Cursor::new(journal.as_bytes())),
            Err(GrowthError::DuplicateWorld(_))
        ));

        let view = builder.finish();
        let wg = view
            .world(&world_id)
            .ok_or_else(|| TestCaseError::fail("missing world in view"))?;

        let expected_dated = u64::try_from(day0_keys.len().saturating_add(day1_keys.len()))
            .map_err(|e| TestCaseError::fail(format!("len conversion: {e}")))?;
        let expected_undated = u64::try_from(undated_keys.len())
            .map_err(|e| TestCaseError::fail(format!("len conversion: {e}")))?;

        prop_assert_eq!(wg.undated_joins, expected_undated);
        prop_assert_eq!(wg.total_joins, expected_dated.saturating_add(expected_undated));
        prop_assert_eq!(wg.buckets.len(), 2);
        prop_assert_eq!(wg.buckets[0].day_start_ms, DAY_ZERO);
        prop_assert_eq!(wg.buckets[1].day_start_ms, day1_start);
        prop_assert_eq!(wg.buckets[0].returning, BucketCount::BelowThreshold);

        let seen_day0: BTreeSet<u64> = day0_keys.iter().copied().collect();
        let seen_day1: BTreeSet<u64> = day1_keys.iter().copied().collect();
        let returning_count = u64::try_from(seen_day1.intersection(&seen_day0).count())
            .map_err(|e| TestCaseError::fail(format!("count conversion: {e}")))?;
        let expected_returning = if returning_count >= RETENTION_MIN_BUCKET {
            BucketCount::Reported(returning_count)
        } else {
            BucketCount::BelowThreshold
        };
        prop_assert_eq!(wg.buckets[1].returning, expected_returning);

        let encoded = view
            .to_json()
            .map_err(|e| TestCaseError::fail(format!("to_json failed: {e}")))?;
        let decoded = AuthorGrowth::from_json(&encoded)
            .ok_or_else(|| TestCaseError::fail("from_json returned None for valid view"))?;
        prop_assert_eq!(decoded, view);

        // Wrong schema version must return None.
        let mut wrong_ver: serde_json::Value = serde_json::from_str(&encoded)
            .map_err(|e| TestCaseError::fail(format!("parse json failed: {e}")))?;
        wrong_ver["schema_version"] = json!(GROWTH_SCHEMA_VERSION.saturating_add(1));
        prop_assert!(AuthorGrowth::from_json(&wrong_ver.to_string()).is_none());
    }

    #[test]
    fn add_world_rejects_wrong_world_and_missing_header(
        author_bytes in any::<[u8; 32]>(),
        w1 in "[a-z][a-z0-9_-]{1,12}",
        w2 in "[a-z][a-z0-9_-]{1,12}",
    ) {
        prop_assume!(w1 != w2);
        let author = encode_hex_lower(&author_bytes);
        let mut builder = GrowthBuilder::new(&author, 1_000)
            .map_err(|e| TestCaseError::fail(format!("builder::new failed: {e}")))?;

        let wrong_header = header_line(&w2, 1);
        prop_assert!(matches!(
            builder.add_world(&w1, Cursor::new(wrong_header.as_bytes())),
            Err(GrowthError::WrongWorld { .. })
        ), "expected variant match");

        let no_header = issued_line(1, Some(DAY_ZERO));
        prop_assert!(matches!(
            builder.add_world(&w1, Cursor::new(no_header.as_bytes())),
            Err(GrowthError::MissingHeader { .. })
        ), "expected variant match");
    }
}
