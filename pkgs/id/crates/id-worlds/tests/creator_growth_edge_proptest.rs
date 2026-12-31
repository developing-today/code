//! Deep edge-case property-based tests for [`id_worlds::creator_growth`].
//!
//! Exercises multi-day cumulative retention across day gaps and out-of-order
//! timestamps, blank-line and torn-tail accounting, transactional rollback on
//! malformed/wrong-world/unsupported-version/oversized journals, multi-world
//! lexicographical ordering, and strict `AuthorGrowth::from_json` rejection.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;

use id_worlds::creator_growth::{
    AuthorGrowth, BucketCount, GROWTH_SCHEMA_VERSION, GrowthBuilder, GrowthError,
    RETENTION_MIN_BUCKET,
};
use id_worlds::creator_index::MAX_JOURNAL_LINE_BYTES;
use id_worlds::creator_placement::DAY_MS;
use id_worlds::world::MAX_JOURNAL_VERSION;
use proptest::prelude::*;
use serde_json::json;

const DAY_ZERO: u64 = 1_794_873_600_000;

fn encode_hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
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
        "participant": {
            "id": participant_id,
            "display_name": format!("edge-visitor-{participant_id}")
        },
        "digest": "ef".repeat(32),
        "scopes": 1,
    });
    if let Some(ts) = at {
        entry["issued_at"] = json!(ts);
    }
    format!("{entry}\n")
}

proptest! {
    #[test]
    fn multi_day_cumulative_retention_and_out_of_order_timestamps(
        author_bytes in any::<[u8; 32]>(),
        events in prop::collection::vec(
            (1_u64..=14_u64, prop::option::of((0_u64..=6_u64, 0_u64..DAY_MS)), any::<bool>()),
            1..=45,
        ),
        add_torn_tail in any::<bool>(),
    ) {
        let author = encode_hex_lower(&author_bytes);
        let mut journal = header_line("edge-world", MAX_JOURNAL_VERSION);
        let mut expected_joins_by_day: BTreeMap<u64, u64> = BTreeMap::new();
        let mut expected_keys_by_day: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
        let mut expected_undated = 0_u64;

        for &(pid, maybe_time, insert_blank) in &events {
            if insert_blank {
                journal.push('\n');
            }
            let at = maybe_time.map(|(day_idx, offset)| {
                let day_start = DAY_ZERO.saturating_add(day_idx.saturating_mul(DAY_MS));
                let count = expected_joins_by_day.entry(day_start).or_default();
                *count = count.saturating_add(1);
                expected_keys_by_day.entry(day_start).or_default().insert(pid);
                day_start.saturating_add(offset)
            });
            if at.is_none() {
                expected_undated = expected_undated.saturating_add(1);
            }
            journal.push_str(&issued_line(pid, at));
        }

        let terminated_len = u64::try_from(journal.len())
            .map_err(|e| TestCaseError::fail(format!("len conversion: {e}")))?;
        if add_torn_tail {
            journal.push_str("{\"entry\":\"issued\",\"truncated\":true");
        }

        let mut builder = GrowthBuilder::new(&author, DAY_ZERO)
            .map_err(|e| TestCaseError::fail(format!("builder::new failed: {e}")))?;
        builder
            .add_world("edge-world", Cursor::new(journal.as_bytes()))
            .map_err(|e| TestCaseError::fail(format!("add_world failed: {e}")))?;
        let growth = builder.finish();
        let wg = growth
            .world("edge-world")
            .ok_or_else(|| TestCaseError::fail("missing edge-world"))?;

        let event_count = u64::try_from(events.len())
            .map_err(|e| TestCaseError::fail(format!("event count conversion: {e}")))?;
        prop_assert_eq!(wg.torn_tail, add_torn_tail);
        prop_assert_eq!(wg.journal_bytes, terminated_len);
        prop_assert_eq!(wg.journal_entries, event_count.saturating_add(1));
        prop_assert_eq!(wg.journal_version, MAX_JOURNAL_VERSION);
        prop_assert_eq!(wg.undated_joins, expected_undated);
        prop_assert_eq!(wg.total_joins, event_count);

        let mut seen: BTreeSet<u64> = BTreeSet::new();
        prop_assert_eq!(wg.buckets.len(), expected_keys_by_day.len());
        for (bucket, (day_start, day_keys)) in wg.buckets.iter().zip(expected_keys_by_day.iter()) {
            prop_assert_eq!(bucket.day_start_ms, *day_start);
            prop_assert_eq!(bucket.day_start_ms % DAY_MS, 0);
            let expected_joins = expected_joins_by_day.get(day_start).copied().unwrap_or(0);
            prop_assert_eq!(bucket.joins, expected_joins);
            let returning = u64::try_from(day_keys.intersection(&seen).count())
                .map_err(|e| TestCaseError::fail(format!("returning count conversion: {e}")))?;
            let expected_returning = if returning < RETENTION_MIN_BUCKET {
                BucketCount::BelowThreshold
            } else {
                BucketCount::Reported(returning)
            };
            prop_assert_eq!(bucket.returning, expected_returning);
            seen.extend(day_keys.iter().copied());
        }

        let json = growth
            .to_json()
            .map_err(|e| TestCaseError::fail(format!("to_json failed: {e}")))?;
        prop_assert!(!json.contains("edge-visitor-"));
        prop_assert_eq!(AuthorGrowth::from_json(&json), Some(growth));
    }

    #[test]
    fn multi_world_lexicographical_ordering_and_transactional_error_isolation(
        author_bytes in any::<[u8; 32]>(),
        world_ids in prop::collection::btree_set("[a-z][a-z0-9_-]{1,10}", 2..=5),
        bad_version_offset in 1_u32..=20_u32,
        leading_blanks in 0_usize..=4_usize,
    ) {
        let author = encode_hex_lower(&author_bytes);
        let mut builder = GrowthBuilder::new(&author, DAY_ZERO)
            .map_err(|e| TestCaseError::fail(format!("builder::new failed: {e}")))?;

        let ids: Vec<String> = world_ids.iter().rev().cloned().collect();
        for wid in &ids {
            let mut j = header_line(wid, 1);
            j.push_str(&issued_line(1, Some(DAY_ZERO)));
            builder
                .add_world(wid, Cursor::new(j.as_bytes()))
                .map_err(|e| TestCaseError::fail(format!("add_world({wid}) failed: {e}")))?;
        }

        // Unsupported version 0 and > MAX_JOURNAL_VERSION must fail without mutating builder.
        let zero_ver = header_line("bad-zero", 0);
        // Hoisted: prop_assert! stringifies its condition as a format
        // string, so a struct pattern's braces break it.
        let zero_ver_rejected = matches!(
            builder.add_world("bad-zero", Cursor::new(zero_ver.as_bytes())),
            Err(GrowthError::UnsupportedJournalVersion { version: 0, .. })
        );
        prop_assert!(zero_ver_rejected);
        let high_ver_num = MAX_JOURNAL_VERSION.saturating_add(bad_version_offset);
        let high_ver = header_line("bad-high", high_ver_num);
        let high_ver_rejected = matches!(
            builder.add_world("bad-high", Cursor::new(high_ver.as_bytes())),
            Err(GrowthError::UnsupportedJournalVersion { version, .. }) if version == high_ver_num
        );
        prop_assert!(high_ver_rejected);

        // Empty and torn-tail-only journals must fail with MissingHeader.
        let empty_rejected = matches!(
            builder.add_world("empty-world", Cursor::new(b"".as_slice())),
            Err(GrowthError::MissingHeader { .. })
        );
        prop_assert!(empty_rejected);
        let torn_rejected = matches!(
            builder.add_world("torn-only", Cursor::new(b"{\"entry\":\"created\"".as_slice())),
            Err(GrowthError::MissingHeader { .. })
        );
        prop_assert!(torn_rejected);

        // Malformed line reports exact 1-based line number including blank lines.
        let mut bad_lines = header_line("malformed-world", 1);
        for _ in 0..leading_blanks {
            bad_lines.push('\n');
        }
        bad_lines.push_str("not-valid-json\n");
        let expected_line = u64::try_from(leading_blanks.saturating_add(2))
            .map_err(|e| TestCaseError::fail(format!("line conversion: {e}")))?;
        let malformed_rejected = matches!(
            builder.add_world("malformed-world", Cursor::new(bad_lines.as_bytes())),
            Err(GrowthError::Malformed { line, .. }) if line == expected_line
        );
        prop_assert!(malformed_rejected);

        // Finished view contains only the valid worlds in ascending lexicographical order.
        let growth = builder.finish();
        let actual_ids: Vec<String> = growth.worlds.iter().map(|w| w.world_id.clone()).collect();
        let expected_ids: Vec<String> = world_ids.into_iter().collect();
        prop_assert_eq!(actual_ids, expected_ids);
        prop_assert!(growth.world("malformed-world").is_none());
        prop_assert!(growth.world("bad-zero").is_none());
    }

    #[test]
    fn from_json_rejects_unknown_fields_and_invalid_payloads(
        author_bytes in any::<[u8; 32]>(),
        garbage in "[^\\{\\}\\[\\]]{1,24}",
    ) {
        let author = encode_hex_lower(&author_bytes);
        let mut builder = GrowthBuilder::new(&author, DAY_ZERO)
            .map_err(|e| TestCaseError::fail(format!("builder::new failed: {e}")))?;
        let mut j = header_line("strict-world", 1);
        j.push_str(&issued_line(1, Some(DAY_ZERO)));
        builder
            .add_world("strict-world", Cursor::new(j.as_bytes()))
            .map_err(|e| TestCaseError::fail(format!("add_world failed: {e}")))?;
        let growth = builder.finish();
        let encoded = growth
            .to_json()
            .map_err(|e| TestCaseError::fail(format!("to_json failed: {e}")))?;

        // Unknown top-level field rejected.
        let mut top_extra: serde_json::Value = serde_json::from_str(&encoded)
            .map_err(|e| TestCaseError::fail(format!("parse json: {e}")))?;
        top_extra["extra"] = json!(true);
        prop_assert!(AuthorGrowth::from_json(&top_extra.to_string()).is_none());

        // Unknown world-level field rejected.
        let mut world_extra: serde_json::Value = serde_json::from_str(&encoded)
            .map_err(|e| TestCaseError::fail(format!("parse json: {e}")))?;
        world_extra["worlds"][0]["extra"] = json!(1);
        prop_assert!(AuthorGrowth::from_json(&world_extra.to_string()).is_none());

        // Unknown bucket-level field rejected.
        let mut bucket_extra: serde_json::Value = serde_json::from_str(&encoded)
            .map_err(|e| TestCaseError::fail(format!("parse json: {e}")))?;
        bucket_extra["worlds"][0]["buckets"][0]["extra"] = json!("x");
        prop_assert!(AuthorGrowth::from_json(&bucket_extra.to_string()).is_none());

        // Missing or wrong-typed schema_version rejected.
        let mut no_ver: serde_json::Value = serde_json::from_str(&encoded)
            .map_err(|e| TestCaseError::fail(format!("parse json: {e}")))?;
        if let Some(obj) = no_ver.as_object_mut() {
            obj.remove("schema_version");
        }
        prop_assert!(AuthorGrowth::from_json(&no_ver.to_string()).is_none());

        let mut str_ver: serde_json::Value = serde_json::from_str(&encoded)
            .map_err(|e| TestCaseError::fail(format!("parse json: {e}")))?;
        str_ver["schema_version"] = json!(GROWTH_SCHEMA_VERSION.to_string());
        prop_assert!(AuthorGrowth::from_json(&str_ver.to_string()).is_none());

        // Non-JSON garbage rejected.
        prop_assert!(AuthorGrowth::from_json(&garbage).is_none());
    }
}

#[test]
fn oversized_terminated_and_unterminated_lines_fail_closed_without_mutating_builder() {
    let author = encode_hex_lower(&[0x33_u8; 32]);
    let mut builder = match GrowthBuilder::new(&author, DAY_ZERO) {
        Ok(b) => b,
        Err(err) => {
            assert!(err.to_string().is_empty(), "valid author failed: {err}");
            return;
        }
    };

    let valid_journal = header_line("keep-world", 1);
    assert!(
        builder
            .add_world("keep-world", Cursor::new(valid_journal.as_bytes()))
            .is_ok()
    );

    let mut terminated = header_line("big-term", 1).into_bytes();
    terminated.resize(
        terminated.len().saturating_add(MAX_JOURNAL_LINE_BYTES),
        b'a',
    );
    terminated.push(b'\n');
    assert!(matches!(
        builder.add_world("big-term", Cursor::new(terminated.as_slice())),
        Err(GrowthError::OversizedLine { line: 2, .. })
    ));

    let mut unterminated = header_line("big-unterm", 1).into_bytes();
    unterminated.resize(
        unterminated
            .len()
            .saturating_add(MAX_JOURNAL_LINE_BYTES)
            .saturating_add(1),
        b'b',
    );
    assert!(matches!(
        builder.add_world("big-unterm", Cursor::new(unterminated.as_slice())),
        Err(GrowthError::OversizedLine { line: 2, .. })
    ));

    let growth = builder.finish();
    assert_eq!(growth.worlds.len(), 1);
    assert!(growth.world("keep-world").is_some());
    assert!(growth.world("big-term").is_none());
    assert!(growth.world("big-unterm").is_none());
}
