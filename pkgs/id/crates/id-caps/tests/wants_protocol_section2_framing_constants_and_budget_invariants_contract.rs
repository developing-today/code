//! Contract tests locking `WANTS_PROTOCOL.md` Section 2 (`## 2. Enforced Limits`,
//! subsections `2.1` and `2.2`) against `id_caps::world_caps`.
//!
//! Covers all 44 documented constants, their cross-constant arithmetic invariants,
//! `parse_wants` exact boundary enforcement, `result_event` `MAX_EVENT_BYTES`
//! truncation/replacement, `CapLedger` unknown-capability usage bucketing under
//! `UNKNOWN_CAP_USAGE_KEY`, and provider validator bounds (`schedule.*`, `kv.*`,
//! `blob.*`).

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CLIENT_PROVIDER_NAMESPACE, CapError, CapLedger, DEVICE_MANIFEST_VERSION, Decision,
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
    RESULT_EVENT_ENVELOPE_BYTES, Subscription, UNKNOWN_CAP_USAGE_KEY, WANTS_VERSION, parse_wants,
    result_event, validate_blob_hash, validate_kv_key, validate_schedule_id,
    validate_schedule_recurrence,
};
use serde_json::{Value, json};

#[test]
fn section2_1_document_subscription_and_framing_constants_match_spec() {
    assert_eq!(WANTS_VERSION, 1);
    assert_eq!(MAX_WANTS_BYTES, 65_536);
    assert_eq!(MAX_WANTS_ENTRIES, 64);
    assert_eq!(MAX_NAME_BYTES, 64);
    assert_eq!(MAX_ARGS_BYTES, 8_192);
    assert_eq!(MAX_EVENT_BYTES, 65_536);
    assert_eq!(MAX_PENDING_FORMS, 64);
    assert_eq!(MAX_TICK_INTERVALS, 4);
    assert_eq!(MAX_LOC_WATCHES, 4);
    assert_eq!(MIN_LOC_WATCH_INTERVAL_MS, 5_000);
    assert_eq!(UNKNOWN_CAP_USAGE_KEY, "<unknown>");
    assert_eq!(CLIENT_PROVIDER_NAMESPACE, "client.");
}

#[test]
fn section2_2_provider_constants_and_derived_budget_invariants_match_spec() {
    // chat.history
    assert_eq!(MAX_CHAT_HISTORY_LINES, 64);

    // schedule.*
    assert_eq!(MAX_PENDING_SCHEDULES, 64);
    assert_eq!(MAX_SCHEDULE_ID_BYTES, 64);
    assert_eq!(MAX_SCHEDULE_HORIZON_DAYS, 30);
    assert_eq!(MAX_SCHEDULE_HORIZON_MS, 2_592_000_000);
    assert_eq!(
        MAX_SCHEDULE_HORIZON_MS,
        MAX_SCHEDULE_HORIZON_DAYS * 86_400_000
    );
    assert_eq!(MAX_SCHEDULE_FIRES_PER_WAKEUP, 64);
    assert_eq!(MAX_SCHEDULE_RECURRENCES, 1_024);

    // kv.*
    assert_eq!(MAX_KV_KEY_BYTES, 256);
    assert_eq!(MAX_KV_VALUE_BYTES, 8_192);
    assert_eq!(MAX_KV_ENTRIES, 1_024);
    assert_eq!(MAX_KV_TOTAL_BYTES, 65_536);
    assert_eq!(MAX_KV_TOTAL_BYTES, 8 * MAX_KV_VALUE_BYTES);

    // blob.*
    assert_eq!(MAX_BLOB_ID_BYTES, 64);
    assert_eq!(MAX_BLOB_BYTES, 4_096);
    assert_eq!(MAX_BLOB_ENCODED_BYTES, 5_464);
    assert_eq!(MAX_BLOB_ENCODED_BYTES, 4 * ((MAX_BLOB_BYTES + 2) / 3));
    assert_eq!(MAX_BLOBS, 256);
    assert_eq!(MAX_BLOB_TOTAL_BYTES, 262_144);
    assert_eq!(MAX_BLOB_TOTAL_BYTES, 64 * MAX_BLOB_BYTES);

    // http.fetch & notify
    assert_eq!(MAX_HTTP_FETCH_URL_BYTES, 2_048);
    assert_eq!(MAX_HTTP_FETCH_RESPONSE_BYTES, 32_768);
    assert_eq!(MAX_HTTP_FETCH_REDIRECTS, 3);
    assert_eq!(MAX_HTTP_FETCH_TIMEOUT_MS, 10_000);
    assert_eq!(MAX_HTTP_FETCH_BURST, 10);
    assert_eq!(HTTP_FETCH_RATE_WINDOW_MS, 60_000);
    assert_eq!(MAX_NOTIFY_BURST, 5);
    assert_eq!(NOTIFY_RATE_WINDOW_MS, 60_000);

    // records.read & session records
    assert_eq!(RESULT_EVENT_ENVELOPE_BYTES, 1_024);
    assert_eq!(MAX_RECORDS_RESULT_PAGE_BYTES, 64_512);
    assert_eq!(
        MAX_RECORDS_RESULT_PAGE_BYTES,
        MAX_EVENT_BYTES - RESULT_EVENT_ENVELOPE_BYTES
    );
    assert_eq!(MAX_RECORDS_PAGE_BYTES, 786_432);
    assert!(MAX_RECORDS_PAGE_BYTES > MAX_EVENT_BYTES);
    assert_eq!(MAX_SELECTED_RECORDS, 64);
    assert_eq!(MAX_SELECTED_RECORD_ID_BYTES, 256);

    // device.info & client.*
    assert_eq!(DEVICE_MANIFEST_VERSION, 1);
    assert_eq!(MAX_CLIENT_FILE_READ_BYTES, 32_768);
    assert_eq!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES, 1_024);
    assert!(MAX_CLIENT_FILE_READ_BYTES <= MAX_EVENT_BYTES);
    assert!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES <= MAX_EVENT_BYTES);
}

#[test]
fn section2_1_parse_wants_enforces_exact_byte_and_entry_boundaries() {
    // Exact MAX_WANTS_BYTES accepted; MAX_WANTS_BYTES + 1 rejected.
    let prefix = "{\"v\":1}";
    let exact_pad = " ".repeat(MAX_WANTS_BYTES - prefix.len());
    let exact_doc = format!("{prefix}{exact_pad}");
    assert_eq!(exact_doc.len(), MAX_WANTS_BYTES);
    assert!(parse_wants(&exact_doc).is_ok());

    let over_doc = format!("{exact_doc} ");
    assert_eq!(over_doc.len(), MAX_WANTS_BYTES + 1);
    assert!(parse_wants(&over_doc).is_err());

    // Exact MAX_WANTS_ENTRIES requests accepted; MAX_WANTS_ENTRIES + 1 rejected.
    let ok_reqs: Vec<Value> = (0..MAX_WANTS_ENTRIES)
        .map(|i| json!({"id": format!("r{i}"), "cap": "time.now"}))
        .collect();
    assert!(parse_wants(&json!({"v": 1, "requests": ok_reqs}).to_string()).is_ok());

    let mut over_reqs = ok_reqs;
    over_reqs.push(json!({"id": "r_extra", "cap": "time.now"}));
    assert!(parse_wants(&json!({"v": 1, "requests": over_reqs}).to_string()).is_err());

    // Exact MAX_NAME_BYTES on request id, cap, and subscribe entry accepted; +1 rejected.
    let max_name = "a".repeat(MAX_NAME_BYTES);
    let over_name = "a".repeat(MAX_NAME_BYTES + 1);
    assert!(
        parse_wants(
            &json!({
                "v": 1,
                "subscribe": [max_name],
                "requests": [{"id": max_name, "cap": max_name}]
            })
            .to_string()
        )
        .is_ok()
    );
    assert!(parse_wants(&json!({"v": 1, "subscribe": [over_name]}).to_string()).is_err());
    assert!(
        parse_wants(
            &json!({"v": 1, "requests": [{"id": over_name, "cap": "time.now"}]}).to_string()
        )
        .is_err()
    );
    assert!(
        parse_wants(&json!({"v": 1, "requests": [{"id": "r0", "cap": over_name}]}).to_string())
            .is_err()
    );

    // Exact MAX_ARGS_BYTES serialized object accepted; +1 rejected.
    let overhead = "{\"k\":\"\"}".len();
    let ok_args = json!({"k": "x".repeat(MAX_ARGS_BYTES - overhead)});
    assert_eq!(ok_args.to_string().len(), MAX_ARGS_BYTES);
    assert!(
        parse_wants(
            &json!({"v": 1, "requests": [{"id": "r0", "cap": "chat.say", "args": ok_args}]})
                .to_string()
        )
        .is_ok()
    );

    let over_args = json!({"k": "x".repeat(MAX_ARGS_BYTES - overhead + 1)});
    assert_eq!(over_args.to_string().len(), MAX_ARGS_BYTES + 1);
    assert!(
        parse_wants(
            &json!({"v": 1, "requests": [{"id": "r0", "cap": "chat.say", "args": over_args}]})
                .to_string()
        )
        .is_err()
    );
}

#[test]
fn section2_1_parse_wants_enforces_tick_and_loc_watch_interval_bounds() {
    let ok_ticks: Vec<String> = (1..=MAX_TICK_INTERVALS)
        .map(|i| format!("time.tick:{}", i * 1000))
        .collect();
    assert!(parse_wants(&json!({"v": 1, "subscribe": ok_ticks}).to_string()).is_ok());

    let mut over_ticks = ok_ticks;
    over_ticks.push("time.tick:9999".to_owned());
    assert!(parse_wants(&json!({"v": 1, "subscribe": over_ticks}).to_string()).is_err());

    let ok_locs: Vec<String> = (0..MAX_LOC_WATCHES)
        .map(|i| {
            format!(
                "loc.watch:{}",
                MIN_LOC_WATCH_INTERVAL_MS + (i as u64) * 1000
            )
        })
        .collect();
    let parsed = parse_wants(&json!({"v": 1, "subscribe": ok_locs}).to_string());
    assert!(parsed.is_ok());

    let mut over_locs = ok_locs;
    over_locs.push(format!("loc.watch:{}", MIN_LOC_WATCH_INTERVAL_MS + 99_000));
    assert!(parse_wants(&json!({"v": 1, "subscribe": over_locs}).to_string()).is_err());

    // Below MIN_LOC_WATCH_INTERVAL_MS parses as Subscription::Unknown rather than failing parse_wants.
    let sub_floor_spec = format!("loc.watch:{}", MIN_LOC_WATCH_INTERVAL_MS - 1);
    assert_eq!(
        Subscription::parse(&sub_floor_spec),
        Subscription::Unknown(sub_floor_spec)
    );
    assert_eq!(
        Subscription::parse(&format!("loc.watch:{MIN_LOC_WATCH_INTERVAL_MS}")),
        Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS)
    );
}

#[test]
fn section2_1_result_event_max_event_bytes_and_unknown_cap_usage_bucket() {
    // Measure exact envelope overhead for {"cap":"result","id":"r0","ok":true,"value":""}.
    let empty_event = result_event("r0", Ok(json!("")));
    let exact_payload = "z".repeat(MAX_EVENT_BYTES - empty_event.len());
    let exact_event = result_event("r0", Ok(json!(exact_payload)));
    assert_eq!(exact_event.len(), MAX_EVENT_BYTES);
    assert!(exact_event.contains("\"ok\":true"));

    let over_payload = "z".repeat(MAX_EVENT_BYTES - empty_event.len() + 1);
    let over_event = result_event("r0", Ok(json!(over_payload)));
    assert!(over_event.len() <= MAX_EVENT_BYTES);
    assert!(over_event.contains("\"ok\":false"));
    assert!(over_event.contains("\"error\":\"result_too_large\""));

    // Unknown capabilities aggregate into a single UNKNOWN_CAP_USAGE_KEY bucket.
    let mut ledger = CapLedger::new(BTreeSet::new(), true);
    for idx in 0..8 {
        let name = format!("guest.invented.cap_{idx}");
        assert_eq!(ledger.decide(&name), Decision::Deny(CapError::unknown()));
    }
    assert_eq!(ledger.usage().len(), 1);
    let bucket = ledger.usage().get(UNKNOWN_CAP_USAGE_KEY);
    assert!(bucket.is_some());
    if let Some(usage) = bucket {
        assert_eq!(usage.allowed, 0);
        assert_eq!(usage.denied, 8);
    }
}

#[test]
fn section2_2_schedule_kv_and_blob_validators_enforce_exact_bounds() {
    // Schedule recurrence bounds
    assert!(validate_schedule_recurrence(None, None).is_ok());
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
    assert!(validate_schedule_recurrence(Some(1_000), Some(1)).is_err());
    assert!(validate_schedule_recurrence(Some(1_000), Some(MAX_SCHEDULE_RECURRENCES + 1)).is_err());
    assert!(validate_schedule_recurrence(Some(1_000), None).is_err());
    assert!(validate_schedule_recurrence(None, Some(2)).is_err());

    // Schedule ID printable ASCII (0x20..=0x7e) and length 1..=MAX_SCHEDULE_ID_BYTES
    assert!(validate_schedule_id(" ~").is_ok());
    assert!(validate_schedule_id(&"s".repeat(MAX_SCHEDULE_ID_BYTES)).is_ok());
    assert!(validate_schedule_id("").is_err());
    assert!(validate_schedule_id(&"s".repeat(MAX_SCHEDULE_ID_BYTES + 1)).is_err());
    assert!(validate_schedule_id("bad\x1fid").is_err());
    assert!(validate_schedule_id("bad\x7fid").is_err());

    // KV key printable ASCII (0x20..=0x7e) and length 1..=MAX_KV_KEY_BYTES
    assert!(validate_kv_key(" ~").is_ok());
    assert!(validate_kv_key(&"k".repeat(MAX_KV_KEY_BYTES)).is_ok());
    assert!(validate_kv_key("").is_err());
    assert!(validate_kv_key(&"k".repeat(MAX_KV_KEY_BYTES + 1)).is_err());
    assert!(validate_kv_key("bad\x1fkey").is_err());
    assert!(validate_kv_key("bad\x7fkey").is_err());

    // Blob hash exactly MAX_BLOB_ID_BYTES lowercase hex
    let ok_hash = "0123456789abcdef".repeat(4);
    assert_eq!(ok_hash.len(), MAX_BLOB_ID_BYTES);
    assert!(validate_blob_hash(&ok_hash).is_ok());
    assert!(validate_blob_hash(&ok_hash.to_uppercase()).is_err());
    assert!(validate_blob_hash(&"a".repeat(MAX_BLOB_ID_BYTES - 1)).is_err());
    assert!(validate_blob_hash(&"a".repeat(MAX_BLOB_ID_BYTES + 1)).is_err());
    assert!(validate_blob_hash(&format!("{}g", "a".repeat(MAX_BLOB_ID_BYTES - 1))).is_err());
}
