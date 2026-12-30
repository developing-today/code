//! Section 2 (`Enforced Limits`) contract tests binding
//! `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md` to `id_caps::world_caps`.
//!
//! Verifies:
//! - row-by-row numeric parity between the Section 2 Markdown table in
//!   `WANTS_PROTOCOL.md` and the live `world_caps` constants,
//! - all provider-level limit constants and derived bounds in `world_caps` and
//!   `world_caps::client`,
//! - exact boundary and property-based checks for `validate_schedule_recurrence`,
//!   `validate_schedule_id`, `validate_kv_key`, and `validate_blob_hash`.

use std::collections::BTreeMap;

use id_caps::world_caps::{
    HTTP_FETCH_RATE_WINDOW_MS, MAX_ARGS_BYTES, MAX_BLOB_BYTES, MAX_BLOB_ENCODED_BYTES,
    MAX_BLOB_ID_BYTES, MAX_BLOB_TOTAL_BYTES, MAX_BLOBS, MAX_CHAT_HISTORY_LINES,
    MAX_CLIENT_FILE_READ_BYTES, MAX_CLIENT_NOTIFY_RESPONSE_BYTES, MAX_EVENT_BYTES,
    MAX_HTTP_FETCH_BURST, MAX_HTTP_FETCH_REDIRECTS, MAX_HTTP_FETCH_RESPONSE_BYTES,
    MAX_HTTP_FETCH_TIMEOUT_MS, MAX_HTTP_FETCH_URL_BYTES, MAX_KV_ENTRIES, MAX_KV_KEY_BYTES,
    MAX_KV_TOTAL_BYTES, MAX_KV_VALUE_BYTES, MAX_LOC_WATCHES, MAX_NAME_BYTES, MAX_NOTIFY_BURST,
    MAX_PENDING_FORMS, MAX_PENDING_SCHEDULES, MAX_RECORDS_PAGE_BYTES,
    MAX_RECORDS_RESULT_PAGE_BYTES, MAX_SCHEDULE_FIRES_PER_WAKEUP, MAX_SCHEDULE_HORIZON_DAYS,
    MAX_SCHEDULE_HORIZON_MS, MAX_SCHEDULE_ID_BYTES, MAX_SCHEDULE_RECURRENCES,
    MAX_SELECTED_RECORD_ID_BYTES, MAX_SELECTED_RECORDS, MAX_TICK_INTERVALS, MAX_WANTS_BYTES,
    MAX_WANTS_ENTRIES, MIN_LOC_WATCH_INTERVAL_MS, NOTIFY_RATE_WINDOW_MS,
    RESULT_EVENT_ENVELOPE_BYTES, WANTS_VERSION, validate_blob_hash, validate_kv_key,
    validate_schedule_id, validate_schedule_recurrence,
};
use proptest::prelude::*;

const WANTS_PROTOCOL_MD: &str = include_str!("../WANTS_PROTOCOL.md");

fn section_2_slice(doc: &str) -> Option<&str> {
    let start_heading = "## 2. Enforced Limits";
    let end_heading = "## 3. Response Events and Error Codes";
    let start = doc.find(start_heading)?;
    let rest = &doc[start + start_heading.len()..];
    let end = rest.find(end_heading)?;
    Some(&rest[..end])
}

fn parse_section_2_limit_table(section: &str) -> Result<BTreeMap<&str, u64>, String> {
    let mut rows = BTreeMap::new();
    for line in section.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('|') || !trimmed.ends_with('|') {
            continue;
        }
        let cols: Vec<&str> = trimmed
            .trim_matches('|')
            .split('|')
            .map(str::trim)
            .collect();
        if cols.len() != 3 {
            continue;
        }
        if cols[0] == "Constant" || cols[0].chars().all(|c| c == '-' || c == ':' || c == ' ') {
            continue;
        }
        let name = cols[0]
            .strip_prefix('`')
            .and_then(|s| s.strip_suffix('`'))
            .ok_or_else(|| format!("expected backticked constant name, got {:?}", cols[0]))?;
        let raw_val = cols[1]
            .strip_prefix('`')
            .and_then(|s| s.strip_suffix('`'))
            .ok_or_else(|| {
                format!(
                    "expected backticked numeric value for {name}, got {:?}",
                    cols[1]
                )
            })?;
        let val = raw_val
            .parse::<u64>()
            .map_err(|err| format!("failed parsing numeric value {raw_val:?} for {name}: {err}"))?;
        if rows.insert(name, val).is_some() {
            return Err(format!("duplicate constant {name} in Section 2 table"));
        }
    }
    Ok(rows)
}

#[test]
fn section_2_markdown_table_matches_live_world_caps_constants() {
    let section = section_2_slice(WANTS_PROTOCOL_MD);
    assert!(
        section.is_some(),
        "WANTS_PROTOCOL.md must contain Section 2 and Section 3 headings"
    );
    let parsed = match section.map(parse_section_2_limit_table) {
        Some(Ok(map)) => map,
        Some(Err(err)) => {
            assert!(err.is_empty(), "failed parsing Section 2 table: {err}");
            return;
        }
        None => return,
    };

    let expected: [(&str, u64); 10] = [
        ("WANTS_VERSION", WANTS_VERSION),
        (
            "MAX_WANTS_BYTES",
            u64::try_from(MAX_WANTS_BYTES).unwrap_or(0),
        ),
        (
            "MAX_WANTS_ENTRIES",
            u64::try_from(MAX_WANTS_ENTRIES).unwrap_or(0),
        ),
        ("MAX_NAME_BYTES", u64::try_from(MAX_NAME_BYTES).unwrap_or(0)),
        ("MAX_ARGS_BYTES", u64::try_from(MAX_ARGS_BYTES).unwrap_or(0)),
        (
            "MAX_EVENT_BYTES",
            u64::try_from(MAX_EVENT_BYTES).unwrap_or(0),
        ),
        (
            "MAX_PENDING_FORMS",
            u64::try_from(MAX_PENDING_FORMS).unwrap_or(0),
        ),
        (
            "MAX_TICK_INTERVALS",
            u64::try_from(MAX_TICK_INTERVALS).unwrap_or(0),
        ),
        (
            "MAX_LOC_WATCHES",
            u64::try_from(MAX_LOC_WATCHES).unwrap_or(0),
        ),
        ("MIN_LOC_WATCH_INTERVAL_MS", MIN_LOC_WATCH_INTERVAL_MS),
    ];

    for (name, live_val) in expected {
        assert_eq!(
            parsed.get(name).copied(),
            Some(live_val),
            "Section 2 table mismatch for {name}"
        );
    }
}

#[test]
fn provider_level_limit_constants_and_derived_invariants_hold() {
    assert_eq!(MAX_CHAT_HISTORY_LINES, 64);

    assert_eq!(MAX_PENDING_SCHEDULES, 64);
    assert_eq!(MAX_SCHEDULE_ID_BYTES, 64);
    assert_eq!(MAX_SCHEDULE_HORIZON_DAYS, 30);
    assert_eq!(
        MAX_SCHEDULE_HORIZON_MS,
        MAX_SCHEDULE_HORIZON_DAYS * 24 * 60 * 60 * 1000
    );
    assert_eq!(MAX_SCHEDULE_FIRES_PER_WAKEUP, 64);
    assert_eq!(MAX_SCHEDULE_RECURRENCES, 1024);

    assert_eq!(MAX_KV_KEY_BYTES, 256);
    assert_eq!(MAX_KV_VALUE_BYTES, 8 * 1024);
    assert_eq!(MAX_KV_ENTRIES, 1024);
    assert_eq!(MAX_KV_TOTAL_BYTES, 64 * 1024);

    assert_eq!(MAX_BLOB_ID_BYTES, 64);
    assert_eq!(MAX_BLOB_BYTES, 4 * 1024);
    assert_eq!(MAX_BLOB_ENCODED_BYTES, 4 * ((MAX_BLOB_BYTES + 2) / 3));
    assert_eq!(MAX_BLOBS, 256);
    assert_eq!(MAX_BLOB_TOTAL_BYTES, 256 * 1024);

    assert_eq!(MAX_HTTP_FETCH_URL_BYTES, 2048);
    assert_eq!(MAX_HTTP_FETCH_RESPONSE_BYTES, 32 * 1024);
    assert_eq!(MAX_HTTP_FETCH_REDIRECTS, 3);
    assert_eq!(MAX_HTTP_FETCH_TIMEOUT_MS, 10_000);
    assert_eq!(MAX_HTTP_FETCH_BURST, 10);
    assert_eq!(HTTP_FETCH_RATE_WINDOW_MS, 60_000);

    assert_eq!(MAX_NOTIFY_BURST, 5);
    assert_eq!(NOTIFY_RATE_WINDOW_MS, 60_000);

    assert_eq!(MAX_RECORDS_PAGE_BYTES, 768 * 1024);
    assert_eq!(MAX_SELECTED_RECORDS, 64);
    assert_eq!(MAX_SELECTED_RECORD_ID_BYTES, 256);
    assert_eq!(RESULT_EVENT_ENVELOPE_BYTES, 1024);
    assert_eq!(
        MAX_RECORDS_RESULT_PAGE_BYTES,
        MAX_EVENT_BYTES - RESULT_EVENT_ENVELOPE_BYTES
    );

    assert_eq!(MAX_CLIENT_FILE_READ_BYTES, 32_768);
    assert_eq!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES, 1024);
}

#[test]
fn schedule_recurrence_and_id_validators_enforce_exact_boundaries() {
    // One-shot vs partial recurrence pairs.
    assert!(validate_schedule_recurrence(None, None).is_ok());
    assert!(validate_schedule_recurrence(None, Some(2)).is_err());
    assert!(validate_schedule_recurrence(Some(1000), None).is_err());

    // Exact interval & count bounds.
    assert!(validate_schedule_recurrence(Some(1), Some(2)).is_ok());
    assert!(
        validate_schedule_recurrence(
            Some(MAX_SCHEDULE_HORIZON_MS),
            Some(MAX_SCHEDULE_RECURRENCES)
        )
        .is_ok()
    );
    assert!(validate_schedule_recurrence(Some(0), Some(2)).is_err());
    assert!(validate_schedule_recurrence(Some(MAX_SCHEDULE_HORIZON_MS + 1), Some(2)).is_err());
    assert!(validate_schedule_recurrence(Some(1000), Some(0)).is_err());
    assert!(validate_schedule_recurrence(Some(1000), Some(1)).is_err());
    assert!(validate_schedule_recurrence(Some(1000), Some(MAX_SCHEDULE_RECURRENCES + 1)).is_err());

    // Schedule ID bounds and printable ASCII rule.
    assert!(validate_schedule_id(" ").is_ok());
    assert!(validate_schedule_id(&"s".repeat(MAX_SCHEDULE_ID_BYTES)).is_ok());
    assert!(validate_schedule_id("").is_err());
    assert!(validate_schedule_id(&"s".repeat(MAX_SCHEDULE_ID_BYTES + 1)).is_err());
    assert!(validate_schedule_id("bad\nid").is_err());
    assert!(validate_schedule_id("bad\x7fid").is_err());
    assert!(validate_schedule_id("café").is_err());
}

#[test]
fn kv_key_and_blob_hash_validators_enforce_exact_boundaries() {
    assert!(validate_kv_key(" ").is_ok());
    assert!(validate_kv_key(&"k".repeat(MAX_KV_KEY_BYTES)).is_ok());
    assert!(validate_kv_key("").is_err());
    assert!(validate_kv_key(&"k".repeat(MAX_KV_KEY_BYTES + 1)).is_err());
    assert!(validate_kv_key("bad\tkey").is_err());
    assert!(validate_kv_key("bad\x1fkey").is_err());
    assert!(validate_kv_key("non-ascii-é").is_err());

    let valid_hash = "0123456789abcdef".repeat(4);
    assert_eq!(valid_hash.len(), MAX_BLOB_ID_BYTES);
    assert!(validate_blob_hash(&valid_hash).is_ok());

    assert!(validate_blob_hash(&"a".repeat(MAX_BLOB_ID_BYTES - 1)).is_err());
    assert!(validate_blob_hash(&"a".repeat(MAX_BLOB_ID_BYTES + 1)).is_err());
    assert!(validate_blob_hash(&"A".repeat(MAX_BLOB_ID_BYTES)).is_err());
    assert!(validate_blob_hash(&"g".repeat(MAX_BLOB_ID_BYTES)).is_err());
}

proptest! {
    #[test]
    fn valid_recurrences_keys_ids_and_blob_hashes_are_accepted(
        interval_ms in 1u64..=MAX_SCHEDULE_HORIZON_MS,
        count in 2u32..=MAX_SCHEDULE_RECURRENCES,
        sched_id in "[ -~]{1,64}",
        kv_key in "[ -~]{1,256}",
        blob_hex in "[0-9a-f]{64}",
    ) {
        prop_assert!(validate_schedule_recurrence(Some(interval_ms), Some(count)).is_ok());
        prop_assert!(validate_schedule_id(&sched_id).is_ok());
        prop_assert!(validate_kv_key(&kv_key).is_ok());
        prop_assert!(validate_blob_hash(&blob_hex).is_ok());
    }
}
