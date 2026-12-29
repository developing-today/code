//! Property-based tests for `id_worlds::creator_growth` covering builder
//! validation, UTC day-boundary bucketing, join conservation, `RETENTION_MIN_BUCKET`
//! suppression, and `AuthorGrowth` JSON schema-version gating.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;

use id_worlds::creator_growth::{
    AuthorGrowth, BucketCount, GROWTH_SCHEMA_VERSION, GrowthBuilder, GrowthError,
    RETENTION_MIN_BUCKET,
};
use id_worlds::creator_placement::DAY_MS;
use id_worlds::world::MAX_JOURNAL_VERSION;
use proptest::prelude::*;

const BASE_DAY_MS: u64 = 1_794_873_600_000;

fn bytes_to_lower_hex(bytes: &[u8; 32]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn arb_hex32() -> impl Strategy<Value = String> {
    any::<[u8; 32]>().prop_map(|b| bytes_to_lower_hex(&b))
}

fn header_line(world_id: &str, version: u32) -> String {
    format!(
        "{}\n",
        serde_json::json!({"entry": "created", "world_id": world_id, "version": version})
    )
}

fn issued_line(participant_id: u64, issued_at: Option<u64>) -> String {
    let mut entry = serde_json::json!({
        "entry": "issued",
        "participant": {"id": participant_id, "display_name": format!("user-{participant_id}")},
        "digest": "ab".repeat(32),
        "scopes": 1
    });
    if let Some(at) = issued_at {
        entry["issued_at"] = serde_json::json!(at);
    }
    format!("{entry}\n")
}

proptest! {
    #[test]
    fn builder_rejects_bad_author_header_version_malformed_and_duplicate(
        author in arb_hex32(),
        bad_author in "[a-z0-9]{0,63}",
        world_id in "[a-z0-9-]{2,12}",
        other_world in "other-[a-z0-9]{2,8}",
        built_at_ms in any::<u64>(),
    ) {
        prop_assert!(matches!(
            GrowthBuilder::new(&bad_author, built_at_ms),
            Err(GrowthError::Author)
        ));

        let created = GrowthBuilder::new(&author, built_at_ms);
        prop_assert!(created.is_ok());
        if let Ok(mut builder) = created {
            // Empty journal -> MissingHeader.
            prop_assert!(matches!(
                builder.add_world(&world_id, Cursor::new(Vec::<u8>::new())),
                Err(GrowthError::MissingHeader { .. })
            ), "expected Cursor::new");

            // Wrong world -> WrongWorld.
            let wrong = header_line(&other_world, 1).into_bytes();
            prop_assert!(matches!(
                builder.add_world(&world_id, Cursor::new(wrong)),
                Err(GrowthError::WrongWorld { .. })
            ), "expected Cursor::new");

            // Unsupported journal version -> UnsupportedJournalVersion.
            let bad_ver = header_line(&world_id, MAX_JOURNAL_VERSION.saturating_add(1)).into_bytes();
            prop_assert!(matches!(
                builder.add_world(&world_id, Cursor::new(bad_ver)),
                Err(GrowthError::UnsupportedJournalVersion { .. })
            ), "expected Cursor::new");

            // Malformed second line -> Malformed at line 2.
            let bad_line = format!("{}{{not-json\n", header_line(&world_id, 1)).into_bytes();
            prop_assert!(matches!(
                builder.add_world(&world_id, Cursor::new(bad_line)),
                Err(GrowthError::Malformed { line: 2, .. })
            ), "expected Cursor::new");

            // Valid header + torn tail succeeds and flags torn_tail.
            let hdr = header_line(&world_id, 1);
            let expected_bytes = u64::try_from(hdr.len()).unwrap_or(u64::MAX);
            let torn = format!("{hdr}{{\"entry\":\"issued\"").into_bytes();
            prop_assert!(builder.add_world(&world_id, Cursor::new(torn)).is_ok());

            // Duplicate world refused.
            prop_assert!(matches!(
                builder.add_world(&world_id, Cursor::new(hdr.into_bytes())),
                Err(GrowthError::DuplicateWorld(ref w)) if w == &world_id
            ));

            let growth = builder.finish();
            prop_assert_eq!(growth.schema_version, GROWTH_SCHEMA_VERSION);
            let wg = growth.world(&world_id);
            prop_assert!(wg.is_some());
            if let Some(w) = wg {
                prop_assert!(w.torn_tail);
                prop_assert_eq!(w.journal_bytes, expected_bytes);
                prop_assert_eq!(w.journal_entries, 1);
                prop_assert!(w.buckets.is_empty());
                prop_assert_eq!(w.total_joins, 0);
            }
        }
    }

    #[test]
    fn day_bucketing_join_conservation_and_retention_threshold(
        author in arb_hex32(),
        events in prop::collection::vec(
            (1u64..12u64, prop_oneof![Just(None), (0u64..4u64, 0u64..DAY_MS).prop_map(Some)]),
            0..40,
        ),
    ) {
        let mut journal = header_line("arena", MAX_JOURNAL_VERSION);
        let mut expected_joins_by_day: BTreeMap<u64, u64> = BTreeMap::new();
        let mut expected_keys_by_day: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
        let mut expected_undated = 0u64;

        for (pid, timing) in &events {
            match timing {
                Some((day_offset, offset_ms)) => {
                    let day_start = BASE_DAY_MS.saturating_add(day_offset.saturating_mul(DAY_MS));
                    let at = day_start.saturating_add(*offset_ms);
                    journal.push_str(&issued_line(*pid, Some(at)));
                    let count = expected_joins_by_day.entry(day_start).or_default();
                    *count = count.saturating_add(1);
                    expected_keys_by_day.entry(day_start).or_default().insert(*pid);
                }
                None => {
                    journal.push_str(&issued_line(*pid, None));
                    expected_undated = expected_undated.saturating_add(1);
                }
            }
        }

        let created = GrowthBuilder::new(&author, BASE_DAY_MS);
        prop_assert!(created.is_ok());
        if let Ok(mut builder) = created {
            prop_assert!(builder.add_world("arena", Cursor::new(journal.into_bytes())).is_ok());
            let growth = builder.finish();
            let wg = growth.world("arena");
            prop_assert!(wg.is_some());
            if let Some(w) = wg {
                let total_events = u64::try_from(events.len()).unwrap_or(u64::MAX);
                prop_assert_eq!(w.total_joins, total_events);
                prop_assert_eq!(w.undated_joins, expected_undated);

                let dated_sum: u64 = w.buckets.iter().map(|b| b.joins).fold(0u64, u64::saturating_add);
                prop_assert_eq!(dated_sum.saturating_add(w.undated_joins), w.total_joins);

                // Buckets are strictly ascending and aligned to UTC day boundaries.
                for pair in w.buckets.windows(2) {
                    prop_assert!(pair[0].day_start_ms < pair[1].day_start_ms);
                }
                for b in &w.buckets {
                    prop_assert_eq!(b.day_start_ms % DAY_MS, 0);
                }

                // Verify exact retention threshold suppression against reference fold.
                let mut seen: BTreeSet<u64> = BTreeSet::new();
                prop_assert_eq!(w.buckets.len(), expected_keys_by_day.len());
                for (bucket, (day, keys)) in w.buckets.iter().zip(expected_keys_by_day.iter()) {
                    prop_assert_eq!(bucket.day_start_ms, *day);
                    prop_assert_eq!(bucket.joins, expected_joins_by_day.get(day).copied().unwrap_or(0));
                    let ret = u64::try_from(keys.intersection(&seen).count()).unwrap_or(u64::MAX);
                    let expected_ret = if ret < RETENTION_MIN_BUCKET {
                        BucketCount::BelowThreshold
                    } else {
                        BucketCount::Reported(ret)
                    };
                    prop_assert_eq!(bucket.returning, expected_ret);
                    seen.extend(keys.iter().copied());
                }
            }
        }
    }

    #[test]
    fn author_growth_json_roundtrip_and_schema_gate(
        author in arb_hex32(),
        built_at_ms in any::<u64>(),
        wrong_version in (0u32..10u32).prop_filter("wrong ver", |&v| v != GROWTH_SCHEMA_VERSION),
    ) {
        let created = GrowthBuilder::new(&author, built_at_ms);
        prop_assert!(created.is_ok());
        if let Ok(mut builder) = created {
            let hdr = header_line("w1", MAX_JOURNAL_VERSION);
            prop_assert!(builder.add_world("w1", Cursor::new(hdr.into_bytes())).is_ok());
            let growth = builder.finish();

            let encoded = growth.to_json();
            prop_assert!(encoded.is_ok());
            if let Ok(json) = encoded {
                prop_assert_eq!(AuthorGrowth::from_json(&json), Some(growth));

                let wrong_ver_json = format!(
                    "{{\"schema_version\":{wrong_version},\"author\":\"{author}\",\"built_at_ms\":{built_at_ms},\"worlds\":[]}}"
                );
                prop_assert_eq!(AuthorGrowth::from_json(&wrong_ver_json), None);

                let extra_field_json = format!(
                    "{{\"schema_version\":{GROWTH_SCHEMA_VERSION},\"author\":\"{author}\",\"built_at_ms\":{built_at_ms},\"worlds\":[],\"extra\":true}}"
                );
                prop_assert_eq!(AuthorGrowth::from_json(&extra_field_json), None);
            }
        }
    }
}
