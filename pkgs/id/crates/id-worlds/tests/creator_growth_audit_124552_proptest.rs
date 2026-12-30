//! Property-based and boundary audit tests for `id_worlds::creator_growth`.
//!
//! Covers:
//! - `GrowthBuilder::new` 64-char lowercase hex author validation
//! - Day-bucket UTC alignment (`DAY_MS`), join/undated/total conservation,
//!   `RETENTION_MIN_BUCKET` suppression, and non-leakage of participant labels
//! - Blank LF line skipping and torn-tail truncation semantics
//! - Multi-world lexicographic ordering, `AuthorGrowth::world` lookup, and
//!   error atomicity on rejected journals
//! - `AuthorGrowth::to_json` / `from_json` round-trip, schema-version gating,
//!   and `deny_unknown_fields` enforcement
//! - Header presence, world ID matching, journal version bounds, oversized
//!   lines (`MAX_JOURNAL_LINE_BYTES`), and current CRLF blank-line behavior.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use id_worlds::creator_growth::{
    AuthorGrowth, BucketCount, DayBucket, GROWTH_SCHEMA_VERSION, GrowthBuilder, GrowthError,
    RETENTION_MIN_BUCKET,
};
use id_worlds::creator_index::MAX_JOURNAL_LINE_BYTES;
use id_worlds::creator_placement::DAY_MS;
use id_worlds::world::MAX_JOURNAL_VERSION;
use proptest::prelude::*;

/// UTC midnight baseline (2026-11-17T00:00:00Z).
const BASE_DAY_MS: u64 = 1_794_873_600_000;

fn encode_lower_hex(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn header_line(world_id: &str, version: u32) -> String {
    let val = serde_json::json!({
        "entry": "created",
        "world_id": world_id,
        "version": version,
    });
    format!("{val}\n")
}

fn issued_line(id: u64, display_name: &str, issued_at: Option<u64>) -> String {
    let mut val = serde_json::json!({
        "entry": "issued",
        "participant": {
            "id": id,
            "display_name": display_name,
        },
        "digest": "ab".repeat(32),
        "scopes": 1,
    });
    if let Some(at) = issued_at {
        val["issued_at"] = serde_json::json!(at);
    }
    format!("{val}\n")
}

fn valid_world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,15}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn author_hex_validation_accepts_64_lower_hex_and_rejects_malformed(
        key_bytes in any::<[u8; 32]>(),
        built_at_ms in any::<u64>(),
        bad_len in prop_oneof![0_usize..64, 65_usize..96],
        upper_pos in 0_usize..64,
    ) {
        let valid_hex = encode_lower_hex(&key_bytes);
        let builder = GrowthBuilder::new(&valid_hex, built_at_ms);
        prop_assert!(builder.is_ok());
        if let Ok(b) = builder {
            let view = b.finish();
            prop_assert_eq!(view.schema_version, GROWTH_SCHEMA_VERSION);
            prop_assert_eq!(view.author, valid_hex);
            prop_assert_eq!(view.built_at_ms, built_at_ms);
            prop_assert!(view.worlds.is_empty());
        }

        // Wrong length is always rejected.
        let wrong_len = "a".repeat(bad_len);
        prop_assert!(matches!(
            GrowthBuilder::new(&wrong_len, built_at_ms),
            Err(GrowthError::Author)
        ));

        // Uppercase hex digit at any position is rejected.
        let mut with_upper = "a".repeat(64);
        with_upper.replace_range(upper_pos..=upper_pos, "A");
        prop_assert!(matches!(
            GrowthBuilder::new(&with_upper, built_at_ms),
            Err(GrowthError::Author)
        ));

        // Non-hex ASCII character at any position is rejected.
        let mut with_non_hex = "0".repeat(64);
        with_non_hex.replace_range(upper_pos..=upper_pos, "g");
        prop_assert!(matches!(
            GrowthBuilder::new(&with_non_hex, built_at_ms),
            Err(GrowthError::Author)
        ));
    }

    #[test]
    fn day_bucketing_totals_retention_threshold_and_privacy_invariants(
        key_bytes in any::<[u8; 32]>(),
        world_id in valid_world_id_strategy(),
        built_at_ms in any::<u64>(),
        events in prop::collection::vec(
            (
                1_u64..=12,
                prop::option::of((0_u64..=5, 0_u64..DAY_MS)),
            ),
            0..48,
        ),
    ) {
        let author = encode_lower_hex(&key_bytes);
        let mut journal = header_line(&world_id, MAX_JOURNAL_VERSION);

        let mut oracle_joins_by_day: BTreeMap<u64, u64> = BTreeMap::new();
        let mut oracle_keys_by_day: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
        let mut oracle_undated = 0_u64;
        let mut sentinel_names = Vec::with_capacity(events.len());

        for (idx, (participant_id, maybe_time)) in events.iter().enumerate() {
            let sentinel = format!("priv-sentinel-{idx}-k{participant_id}");
            let at = maybe_time.map(|(day_offset, ms_in_day)| {
                let day_start = BASE_DAY_MS + day_offset * DAY_MS;
                *oracle_joins_by_day.entry(day_start).or_insert(0) += 1;
                oracle_keys_by_day
                    .entry(day_start)
                    .or_default()
                    .insert(*participant_id);
                day_start + ms_in_day
            });
            if at.is_none() {
                oracle_undated += 1;
            }
            journal.push_str(&issued_line(*participant_id, &sentinel, at));
            sentinel_names.push(sentinel);
        }

        let mut seen: BTreeSet<u64> = BTreeSet::new();
        let mut expected_buckets = Vec::with_capacity(oracle_keys_by_day.len());
        for (day_start_ms, keys) in oracle_keys_by_day {
            let returning = u64::try_from(keys.intersection(&seen).count()).unwrap_or(u64::MAX);
            let joins = oracle_joins_by_day.get(&day_start_ms).copied().unwrap_or(0);
            let bucket_count = if returning < RETENTION_MIN_BUCKET {
                BucketCount::BelowThreshold
            } else {
                BucketCount::Reported(returning)
            };
            expected_buckets.push(DayBucket {
                day_start_ms,
                joins,
                returning: bucket_count,
            });
            seen.extend(keys);
        }

        let builder_res = GrowthBuilder::new(&author, built_at_ms);
        prop_assert!(builder_res.is_ok());
        if let Ok(mut builder) = builder_res {
            let add_res = builder.add_world(&world_id, journal.as_bytes());
            prop_assert!(add_res.is_ok());
            let view = builder.finish();
            let world = view.world(&world_id);
            prop_assert!(world.is_some());
            if let Some(w) = world {
                let event_count = u64::try_from(events.len()).unwrap_or(u64::MAX);
                let byte_len = u64::try_from(journal.len()).unwrap_or(u64::MAX);
                let bucket_join_sum: u64 = w.buckets.iter().map(|b| b.joins).sum();

                prop_assert_eq!(w.world_id.as_str(), world_id.as_str());
                prop_assert_eq!(w.journal_bytes, byte_len);
                prop_assert_eq!(w.journal_entries, 1 + event_count);
                prop_assert_eq!(w.journal_version, MAX_JOURNAL_VERSION);
                prop_assert!(!w.torn_tail);
                prop_assert_eq!(w.undated_joins, oracle_undated);
                prop_assert_eq!(w.total_joins, event_count);
                prop_assert_eq!(w.total_joins, w.undated_joins + bucket_join_sum);
                prop_assert_eq!(&w.buckets, &expected_buckets);

                for pair in w.buckets.windows(2) {
                    prop_assert!(pair[0].day_start_ms < pair[1].day_start_ms);
                }
                for bucket in &w.buckets {
                    prop_assert_eq!(bucket.day_start_ms % DAY_MS, 0);
                    if let BucketCount::Reported(n) = bucket.returning {
                        prop_assert!(n >= RETENTION_MIN_BUCKET);
                    }
                }
            }

            let encoded = view.to_json();
            prop_assert!(encoded.is_ok());
            if let Ok(json) = encoded {
                for sentinel in &sentinel_names {
                    prop_assert!(!json.contains(sentinel));
                }
            }
        }
    }

    #[test]
    fn blank_lf_lines_and_torn_tail_handling(
        key_bytes in any::<[u8; 32]>(),
        world_id in valid_world_id_strategy(),
        leading_blanks in 0_usize..4,
        middle_blanks in 0_usize..4,
        join_count in 0_u64..8,
        torn_suffix in prop::option::of("[a-z0-9{:, \"]{1,32}"),
    ) {
        let author = encode_lower_hex(&key_bytes);
        let mut complete_part = String::new();
        for _ in 0..leading_blanks {
            complete_part.push('\n');
        }
        complete_part.push_str(&header_line(&world_id, MAX_JOURNAL_VERSION));
        for _ in 0..middle_blanks {
            complete_part.push('\n');
        }
        for i in 0..join_count {
            complete_part.push_str(&issued_line(i + 1, "visitor", Some(BASE_DAY_MS + i * 1_000)));
        }
        let expected_bytes = u64::try_from(complete_part.len()).unwrap_or(u64::MAX);

        let mut raw = complete_part;
        let has_torn = torn_suffix.is_some();
        if let Some(fragment) = torn_suffix {
            raw.push_str(&fragment);
        }

        if let Ok(mut builder) = GrowthBuilder::new(&author, BASE_DAY_MS) {
            let add_res = builder.add_world(&world_id, raw.as_bytes());
            prop_assert!(add_res.is_ok());
            let view = builder.finish();
            let world = view.world(&world_id);
            prop_assert!(world.is_some());
            if let Some(w) = world {
                prop_assert_eq!(w.torn_tail, has_torn);
                prop_assert_eq!(w.journal_bytes, expected_bytes);
                prop_assert_eq!(w.journal_entries, 1 + join_count);
                prop_assert_eq!(w.total_joins, join_count);
            }
        }
    }

    #[test]
    fn multi_world_ordering_lookup_and_error_atomicity(
        key_bytes in any::<[u8; 32]>(),
        raw_ids in prop::collection::btree_set(valid_world_id_strategy(), 1..=6),
        reverse_input in any::<bool>(),
    ) {
        let author = encode_lower_hex(&key_bytes);
        let mut ids: Vec<String> = raw_ids.into_iter().collect();
        let expected_sorted = ids.clone();
        if reverse_input {
            ids.reverse();
        }

        if let Ok(mut builder) = GrowthBuilder::new(&author, BASE_DAY_MS) {
            for id in &ids {
                let j = header_line(id, MAX_JOURNAL_VERSION);
                prop_assert!(builder.add_world(id, j.as_bytes()).is_ok());
            }

            // Duplicate world is rejected without mutating the builder.
            let dup = &ids[0];
            let dup_j = header_line(dup, MAX_JOURNAL_VERSION);
            prop_assert!(matches!(
                builder.add_world(dup, dup_j.as_bytes()),
                Err(GrowthError::DuplicateWorld(ref found)) if found == dup
            ));

            // Malformed new world is rejected without mutating the builder.
            let bad_id = "zzz-malformed-world";
            let bad_j = format!("{}not-json\n", header_line(bad_id, MAX_JOURNAL_VERSION));
            prop_assert!(matches!(
                builder.add_world(bad_id, bad_j.as_bytes()),
                Err(GrowthError::Malformed { ref world_id, line: 2 }) if world_id == bad_id
            ), "expected Malformed {{ line: 2 }}");

            let view = builder.finish();
            let actual_ids: Vec<String> = view.worlds.iter().map(|w| w.world_id.clone()).collect();
            prop_assert_eq!(actual_ids, expected_sorted);
            for id in &ids {
                prop_assert!(view.world(id).is_some());
            }
            prop_assert!(view.world(bad_id).is_none());
        }
    }

    #[test]
    fn json_round_trip_and_schema_version_gate(
        key_bytes in any::<[u8; 32]>(),
        world_id in valid_world_id_strategy(),
        built_at_ms in any::<u64>(),
        other_version in (0_u32..100).prop_filter("must differ from current schema", |v| *v != GROWTH_SCHEMA_VERSION),
    ) {
        let author = encode_lower_hex(&key_bytes);
        let mut journal = header_line(&world_id, MAX_JOURNAL_VERSION);
        journal.push_str(&issued_line(1, "alice", Some(BASE_DAY_MS + 500)));
        journal.push_str(&issued_line(2, "bob", None));

        if let Ok(mut builder) = GrowthBuilder::new(&author, built_at_ms) {
            prop_assert!(builder.add_world(&world_id, journal.as_bytes()).is_ok());
            let view = builder.finish();
            let json_res = view.to_json();
            prop_assert!(json_res.is_ok());
            if let Ok(json) = json_res {
                prop_assert_eq!(AuthorGrowth::from_json(&json), Some(view));

                // Wrong schema_version is rejected.
                if let Ok(mut parsed) = serde_json::from_str::<serde_json::Value>(&json) {
                    parsed["schema_version"] = serde_json::json!(other_version);
                    if let Ok(mutated) = serde_json::to_string(&parsed) {
                        prop_assert!(AuthorGrowth::from_json(&mutated).is_none());
                    }
                }

                // Unknown field is rejected by #[serde(deny_unknown_fields)].
                if let Ok(mut parsed) = serde_json::from_str::<serde_json::Value>(&json) {
                    parsed["unexpected_field"] = serde_json::json!(true);
                    if let Ok(mutated) = serde_json::to_string(&parsed) {
                        prop_assert!(AuthorGrowth::from_json(&mutated).is_none());
                    }
                }
            }
        }
    }

    #[test]
    fn journal_header_and_version_validation(
        key_bytes in any::<[u8; 32]>(),
        expected_id in valid_world_id_strategy(),
        valid_version in 1_u32..=MAX_JOURNAL_VERSION,
        too_high_version in (MAX_JOURNAL_VERSION + 1)..=(MAX_JOURNAL_VERSION + 100),
    ) {
        let author = encode_lower_hex(&key_bytes);

        // Empty journal -> MissingHeader.
        if let Ok(mut b) = GrowthBuilder::new(&author, BASE_DAY_MS) {
            prop_assert!(matches!(
                b.add_world(&expected_id, b"".as_slice()),
                Err(GrowthError::MissingHeader { ref world_id }) if world_id == &expected_id
            ), "expected MissingHeader");
        }

        // First entry is Issued instead of Created -> MissingHeader.
        if let Ok(mut b) = GrowthBuilder::new(&author, BASE_DAY_MS) {
            let no_hdr = issued_line(1, "v", Some(BASE_DAY_MS));
            prop_assert!(matches!(
                b.add_world(&expected_id, no_hdr.as_bytes()),
                Err(GrowthError::MissingHeader { ref world_id }) if world_id == &expected_id
            ), "expected MissingHeader");
        }

        // Mismatched world_id -> WrongWorld.
        if let Ok(mut b) = GrowthBuilder::new(&author, BASE_DAY_MS) {
            let other_id = format!("{expected_id}-other");
            let wrong = header_line(&other_id, valid_version);
            prop_assert!(matches!(
                b.add_world(&expected_id, wrong.as_bytes()),
                Err(GrowthError::WrongWorld { ref world_id, ref found })
                    if world_id == &expected_id && found == &other_id
            ), "expected WrongWorld");
        }

        // Version 0 -> UnsupportedJournalVersion.
        if let Ok(mut b) = GrowthBuilder::new(&author, BASE_DAY_MS) {
            let v0 = header_line(&expected_id, 0);
            prop_assert!(matches!(
                b.add_world(&expected_id, v0.as_bytes()),
                Err(GrowthError::UnsupportedJournalVersion { ref world_id, version: 0 })
                    if world_id == &expected_id
            ), "expected UnsupportedJournalVersion version 0");
        }

        // Version > MAX_JOURNAL_VERSION -> UnsupportedJournalVersion.
        if let Ok(mut b) = GrowthBuilder::new(&author, BASE_DAY_MS) {
            let v_hi = header_line(&expected_id, too_high_version);
            prop_assert!(matches!(
                b.add_world(&expected_id, v_hi.as_bytes()),
                Err(GrowthError::UnsupportedJournalVersion { ref world_id, version })
                    if world_id == &expected_id && version == too_high_version
            ), "expected UnsupportedJournalVersion");
        }

        // Valid version in 1..=MAX_JOURNAL_VERSION -> accepted and recorded.
        if let Ok(mut b) = GrowthBuilder::new(&author, BASE_DAY_MS) {
            let ok_j = header_line(&expected_id, valid_version);
            prop_assert!(b.add_world(&expected_id, ok_j.as_bytes()).is_ok());
            let view = b.finish();
            prop_assert_eq!(
                view.world(&expected_id).map(|w| w.journal_version),
                Some(valid_version)
            );
        }
    }
}

#[test]
fn oversized_line_is_rejected_with_line_number() {
    let author = encode_lower_hex(&[0x42_u8; 32]);
    let builder_res = GrowthBuilder::new(&author, BASE_DAY_MS);
    assert!(builder_res.is_ok(), "valid hex author should succeed");
    if let Ok(mut builder) = builder_res {
        let mut raw = header_line("big-world", MAX_JOURNAL_VERSION).into_bytes();
        raw.extend(std::iter::repeat_n(b'x', MAX_JOURNAL_LINE_BYTES + 1));
        raw.push(b'\n');

        let err = builder.add_world("big-world", raw.as_slice());
        assert!(matches!(
            err,
            Err(GrowthError::OversizedLine { ref world_id, line: 2 }) if world_id == "big-world"
        ));
    }
}

#[test]
fn crlf_blank_line_currently_triggers_malformed_audit_pin() {
    let author = encode_lower_hex(&[0x11_u8; 32]);
    let builder_res = GrowthBuilder::new(&author, BASE_DAY_MS);
    assert!(builder_res.is_ok(), "valid hex author should succeed");
    if let Ok(mut builder) = builder_res {
        let raw = format!("{}\r\n", header_line("crlf-world", MAX_JOURNAL_VERSION));
        let err = builder.add_world("crlf-world", raw.as_bytes());
        assert!(matches!(
            err,
            Err(GrowthError::Malformed { ref world_id, line: 2 }) if world_id == "crlf-world"
        ));
    }
}
