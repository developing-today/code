//! Property-based tests for `id_worlds::creator_growth` day-bucketed joins,
//! minimum-bucket retention suppression, torn-tail handling, and JSON
//! round-trips (Refs #20785).

use std::io::Cursor;

use id_worlds::creator_growth::{
    AuthorGrowth, BucketCount, GROWTH_SCHEMA_VERSION, GrowthBuilder, GrowthError,
    RETENTION_MIN_BUCKET,
};
use id_worlds::creator_placement::DAY_MS;
use id_worlds::world::MAX_JOURNAL_VERSION;
use proptest::prelude::*;

const DAY_ZERO: u64 = 1_794_873_600_000;

fn header_line(world_id: &str) -> String {
    format!(
        "{}\n",
        serde_json::json!({
            "entry": "created",
            "world_id": world_id,
            "version": MAX_JOURNAL_VERSION,
        })
    )
}

fn issued_line(id: u64, name: &str, at: Option<u64>) -> String {
    let mut entry = serde_json::json!({
        "entry": "issued",
        "participant": { "id": id, "display_name": name },
        "digest": "ab".repeat(32),
        "scopes": 1,
    });
    if let Some(ts) = at {
        entry["issued_at"] = serde_json::json!(ts);
    }
    format!("{entry}\n")
}

proptest! {
    #[test]
    fn day_bucket_retention_suppression_and_json_roundtrip(
        day0_count in 1u64..=10,
        day1_returning in 0u64..=10,
        day1_new in 0u64..=5,
        undated_count in 0u64..=4,
        torn_tail in any::<bool>(),
        built_at_ms in 1_000_000u64..=2_000_000_000_000,
    ) {
        let author = "11".repeat(32);
        let actual_returning = day1_returning.min(day0_count);

        let mut journal = header_line("world-alpha");
        for id in 1..=day0_count {
            let ts = DAY_ZERO.saturating_add(id.saturating_mul(100));
            journal.push_str(&issued_line(id, &format!("secret-visitor-{id}"), Some(ts)));
        }
        let day1_start = DAY_ZERO.saturating_add(DAY_MS);
        for id in 1..=actual_returning {
            let ts = day1_start.saturating_add(id.saturating_mul(100));
            journal.push_str(&issued_line(id, &format!("secret-visitor-{id}"), Some(ts)));
        }
        for offset in 1..=day1_new {
            let id = day0_count.saturating_add(offset);
            let ts = day1_start.saturating_add(offset.saturating_mul(200));
            journal.push_str(&issued_line(id, &format!("secret-visitor-{id}"), Some(ts)));
        }
        for offset in 1..=undated_count {
            let id = 1000u64.saturating_add(offset);
            journal.push_str(&issued_line(id, &format!("secret-visitor-{id}"), None));
        }
        if torn_tail {
            journal.push_str("{\"entry\":\"issued\",\"partial\":true");
        }

        let builder_res = GrowthBuilder::new(&author, built_at_ms);
        prop_assert!(builder_res.is_ok());
        if let Ok(mut builder) = builder_res {
            let add_res = builder.add_world("world-alpha", Cursor::new(journal.as_bytes()));
            prop_assert!(add_res.is_ok());

            let growth = builder.finish();
            prop_assert_eq!(growth.schema_version, GROWTH_SCHEMA_VERSION);
            prop_assert_eq!(growth.author.as_str(), author.as_str());
            prop_assert_eq!(growth.built_at_ms, built_at_ms);

            let world = growth.world("world-alpha");
            prop_assert!(world.is_some());
            if let Some(w) = world {
                let day1_joins = actual_returning.saturating_add(day1_new);
                let expected_total = day0_count
                    .saturating_add(day1_joins)
                    .saturating_add(undated_count);
                prop_assert_eq!(w.torn_tail, torn_tail);
                prop_assert_eq!(w.undated_joins, undated_count);
                prop_assert_eq!(w.total_joins, expected_total);

                // Day 0 always has 0 returning -> BelowThreshold.
                prop_assert!(!w.buckets.is_empty());
                if let Some(b0) = w.buckets.first() {
                    prop_assert_eq!(b0.day_start_ms, DAY_ZERO);
                    prop_assert_eq!(b0.joins, day0_count);
                    prop_assert_eq!(b0.returning, BucketCount::BelowThreshold);
                }

                // Day 1 appears iff day1_joins > 0; returning suppressed below RETENTION_MIN_BUCKET.
                if day1_joins > 0 {
                    prop_assert_eq!(w.buckets.len(), 2);
                    if let Some(b1) = w.buckets.get(1) {
                        prop_assert_eq!(b1.day_start_ms, day1_start);
                        prop_assert_eq!(b1.joins, day1_joins);
                        let expected_ret = if actual_returning < RETENTION_MIN_BUCKET {
                            BucketCount::BelowThreshold
                        } else {
                            BucketCount::Reported(actual_returning)
                        };
                        prop_assert_eq!(b1.returning, expected_ret);
                    }
                } else {
                    prop_assert_eq!(w.buckets.len(), 1);
                }
            }

            // JSON round-trip preserves exact view and leaks no visitor names.
            let encoded = growth.to_json();
            prop_assert!(encoded.is_ok());
            if let Ok(json) = encoded {
                prop_assert!(!json.contains("secret-visitor-"));
                prop_assert_eq!(AuthorGrowth::from_json(&json), Some(growth));
            }
        }
    }

    #[test]
    fn builder_rejects_bad_author_duplicate_and_wrong_world(
        bad_author in "[g-z]{1,16}",
        world_id in "[a-z][a-z0-9-]{1,12}",
    ) {
        prop_assert!(matches!(
            GrowthBuilder::new(&bad_author, 0),
            Err(GrowthError::Author)
        ));

        let author = "22".repeat(32);
        if let Ok(mut builder) = GrowthBuilder::new(&author, 100) {
            let valid_journal = header_line(&world_id);
            prop_assert!(builder.add_world(&world_id, Cursor::new(valid_journal.as_bytes())).is_ok());
            prop_assert!(matches!(
                builder.add_world(&world_id, Cursor::new(valid_journal.as_bytes())),
                Err(GrowthError::DuplicateWorld(_))
            ));

            let other_world = format!("{world_id}-other");
            prop_assert!(matches!(
                builder.add_world(&other_world, Cursor::new(valid_journal.as_bytes())),
                Err(GrowthError::WrongWorld { .. })
            ), "expected WrongWorld");
        }
    }
}
