//! Contract tests for `WANTS_PROTOCOL.md` §2 (Enforced Limits — §2.1 & §2.2):
//! - Post-deduplication `MAX_TICK_INTERVALS` (4) and `MAX_LOC_WATCHES` (4) boundaries with
//!   leading-zero / leading-`+` canonicalization
//! - Pre-deduplication `MAX_WANTS_ENTRIES` (64) on `subscribe` independently of `requests`
//! - Compact-JSON `MAX_ARGS_BYTES` (8192) ignoring raw input whitespace and exact §2.2 provider
//!   limit constant values and arithmetic relationships
//!
//! Refs #2341, #31813.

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
    RESULT_EVENT_ENVELOPE_BYTES, Subscription, UNKNOWN_CAP_USAGE_KEY, WANTS_VERSION, parse_wants,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn tick_and_loc_watch_limits_apply_after_dedup_and_canonicalization() -> TestResult {
    // 4 distinct tick intervals + canonicalized aliases (leading zero / +) and 4 distinct loc watches.
    let doc = r#"{
        "v": 1,
        "subscribe": [
            "time.tick:500", "time.tick:00500", "time.tick:+500",
            "time.tick:1000", "time.tick:2000", "time.tick:3000",
            "loc.watch", "loc.watch:5000", "loc.watch:+05000",
            "loc.watch:6000", "loc.watch:7000", "loc.watch:8000"
        ]
    }"#;
    let wants = parse_wants(doc)?;
    assert_eq!(wants.subscribe.len(), MAX_TICK_INTERVALS + MAX_LOC_WATCHES);
    assert!(wants.subscribe.contains(&Subscription::Tick(500)));
    assert!(
        wants
            .subscribe
            .contains(&Subscription::LocWatch(MIN_LOC_WATCH_INTERVAL_MS))
    );

    let five_ticks =
        r#"{"subscribe":["time.tick:1","time.tick:2","time.tick:3","time.tick:4","time.tick:5"]}"#;
    let Err(tick_err) = parse_wants(five_ticks) else {
        return Err("expected 5 distinct tick intervals to fail".into());
    };
    assert!(tick_err.to_string().contains("at most 4 tick intervals"));

    let five_locs = r#"{"subscribe":["loc.watch:5000","loc.watch:6000","loc.watch:7000","loc.watch:8000","loc.watch:9000"]}"#;
    let Err(loc_err) = parse_wants(five_locs) else {
        return Err("expected 5 distinct loc.watch intervals to fail".into());
    };
    assert!(loc_err.to_string().contains("at most 4 location watches"));
    Ok(())
}

#[test]
fn subscribe_entry_limit_is_pre_dedup_and_independent_of_requests_limit() -> TestResult {
    let dup_subs: Vec<&str> = vec!["players"; MAX_WANTS_ENTRIES];
    let reqs: Vec<serde_json::Value> = (0..MAX_WANTS_ENTRIES)
        .map(|i| serde_json::json!({"id": format!("r{i}"), "cap": "time.now"}))
        .collect();
    let ok_doc = serde_json::json!({"v": WANTS_VERSION, "subscribe": dup_subs, "requests": reqs});
    let wants = parse_wants(&ok_doc.to_string())?;
    assert_eq!(wants.subscribe.len(), 1);
    assert_eq!(wants.requests.len(), MAX_WANTS_ENTRIES);

    let over_subs: Vec<&str> = vec!["players"; MAX_WANTS_ENTRIES + 1];
    let over_doc = serde_json::json!({"subscribe": over_subs});
    let Err(err) = parse_wants(&over_doc.to_string()) else {
        return Err("expected 65 duplicate subscribe entries to fail pre-dedup".into());
    };
    assert!(
        err.to_string()
            .contains("wants has more than 64 subscriptions")
    );
    Ok(())
}

#[test]
fn args_limit_uses_compact_json_bytes_and_section2_constants_match_spec() -> TestResult {
    // Compact form is {"a":"<8184 bytes>"} => 8192 bytes exact; adding raw whitespace stays valid.
    let val = "x".repeat(MAX_ARGS_BYTES - 8);
    let padded_doc = format!(
        r#"{{"requests":[{{"id":"r0","cap":"chat.say","args":{{    "a"  :  "{val}"   }}}}]}}"#
    );
    assert!(padded_doc.len() <= MAX_WANTS_BYTES);
    let wants = parse_wants(&padded_doc)?;
    assert_eq!(wants.requests.len(), 1);

    // One more byte in compact form exceeds MAX_ARGS_BYTES (8193 > 8192).
    let over_val = "x".repeat(MAX_ARGS_BYTES - 7);
    let over_doc =
        format!(r#"{{"requests":[{{"id":"r0","cap":"chat.say","args":{{"a":"{over_val}"}}}}]}}"#);
    let Err(err) = parse_wants(&over_doc) else {
        return Err("expected 8193-byte compact args to fail".into());
    };
    assert!(err.to_string().contains("request args exceed 8192 bytes"));

    // Pin §2.1 & §2.2 exact values and arithmetic invariants.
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

    assert_eq!(MAX_CHAT_HISTORY_LINES, 64);
    assert_eq!(MAX_PENDING_SCHEDULES, 64);
    assert_eq!(MAX_SCHEDULE_ID_BYTES, 64);
    assert_eq!(MAX_SCHEDULE_HORIZON_DAYS, 30);
    assert_eq!(MAX_SCHEDULE_HORIZON_MS, 2_592_000_000);
    assert_eq!(MAX_SCHEDULE_FIRES_PER_WAKEUP, 64);
    assert_eq!(MAX_SCHEDULE_RECURRENCES, 1_024);
    assert_eq!(MAX_KV_KEY_BYTES, 256);
    assert_eq!(MAX_KV_VALUE_BYTES, 8_192);
    assert_eq!(MAX_KV_ENTRIES, 1_024);
    assert_eq!(MAX_KV_TOTAL_BYTES, 65_536);
    assert_eq!(MAX_BLOB_ID_BYTES, 64);
    assert_eq!(MAX_BLOB_BYTES, 4_096);
    assert_eq!(MAX_BLOB_ENCODED_BYTES, 5_464);
    assert_eq!(MAX_BLOBS, 256);
    assert_eq!(MAX_BLOB_TOTAL_BYTES, 262_144);
    assert_eq!(MAX_HTTP_FETCH_URL_BYTES, 2_048);
    assert_eq!(MAX_HTTP_FETCH_RESPONSE_BYTES, 32_768);
    assert_eq!(MAX_HTTP_FETCH_REDIRECTS, 3);
    assert_eq!(MAX_HTTP_FETCH_TIMEOUT_MS, 10_000);
    assert_eq!(MAX_HTTP_FETCH_BURST, 10);
    assert_eq!(HTTP_FETCH_RATE_WINDOW_MS, 60_000);
    assert_eq!(MAX_NOTIFY_BURST, 5);
    assert_eq!(NOTIFY_RATE_WINDOW_MS, 60_000);
    assert_eq!(RESULT_EVENT_ENVELOPE_BYTES, 1_024);
    assert_eq!(MAX_RECORDS_RESULT_PAGE_BYTES, 64_512);
    assert_eq!(MAX_RECORDS_PAGE_BYTES, 786_432);
    assert_eq!(MAX_SELECTED_RECORDS, 64);
    assert_eq!(MAX_SELECTED_RECORD_ID_BYTES, 256);
    assert_eq!(MAX_CLIENT_FILE_READ_BYTES, 32_768);
    assert_eq!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES, 1_024);
    Ok(())
}
