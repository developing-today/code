//! Contract tests pinning `WANTS_PROTOCOL.md` §2 (`Enforced Limits`):
//! - Derived arithmetic invariants across §2.1 and §2.2 constants (re-exported on `world_caps`).
//! - `validate_schedule_recurrence` and `validate_schedule_id` exact bounds, printable ASCII
//!   boundaries (`0x20..=0x7e`), and diagnostic messages.
//! - `validate_kv_key` and `validate_blob_hash` length, printable ASCII, and lowercase-hex edges.
//! - `parse_loc_watch_interval_ms` and `DeviceManifest::requested_version` floor and version edges.

use id_caps::world_caps::{
    CLIENT_PROVIDER_NAMESPACE, CapError, DEVICE_MANIFEST_VERSION, DeviceManifest,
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
    RESULT_EVENT_ENVELOPE_BYTES, UNKNOWN_CAP_USAGE_KEY, WANTS_VERSION, parse_loc_watch_interval_ms,
    validate_blob_hash, validate_kv_key, validate_schedule_id, validate_schedule_recurrence,
};

#[test]
fn section2_derived_limit_relationships_and_constants() {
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

    assert_eq!(MAX_CHAT_HISTORY_LINES, 64);
    assert_eq!(MAX_PENDING_SCHEDULES, 64);
    assert_eq!(MAX_SCHEDULE_ID_BYTES, 64);
    assert_eq!(MAX_SCHEDULE_HORIZON_DAYS, 30);
    assert_eq!(
        MAX_SCHEDULE_HORIZON_MS,
        MAX_SCHEDULE_HORIZON_DAYS * 86_400_000
    );
    assert_eq!(MAX_SCHEDULE_FIRES_PER_WAKEUP, 64);
    assert_eq!(MAX_SCHEDULE_RECURRENCES, 1_024);

    assert_eq!(MAX_KV_KEY_BYTES, 256);
    assert_eq!(MAX_KV_VALUE_BYTES, 8_192);
    assert_eq!(MAX_KV_ENTRIES, 1_024);
    assert_eq!(MAX_KV_TOTAL_BYTES, 65_536);

    assert_eq!(MAX_BLOB_ID_BYTES, 64);
    assert_eq!(MAX_BLOB_BYTES, 4_096);
    assert_eq!(MAX_BLOB_ENCODED_BYTES, 4 * ((MAX_BLOB_BYTES + 2) / 3));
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
    assert_eq!(
        MAX_RECORDS_RESULT_PAGE_BYTES,
        MAX_EVENT_BYTES - RESULT_EVENT_ENVELOPE_BYTES
    );
    assert_eq!(MAX_RECORDS_RESULT_PAGE_BYTES, 64_512);
    assert_eq!(MAX_RECORDS_PAGE_BYTES, 786_432);
    assert_eq!(MAX_SELECTED_RECORDS, 64);
    assert_eq!(MAX_SELECTED_RECORD_ID_BYTES, 256);

    assert_eq!(DEVICE_MANIFEST_VERSION, 1);
    assert_eq!(MAX_CLIENT_FILE_READ_BYTES, 32_768);
    assert_eq!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES, 1_024);
}

#[test]
fn validate_schedule_recurrence_and_id_exact_bounds_and_diagnostics() {
    assert!(validate_schedule_recurrence(None, None).is_ok());
    assert!(validate_schedule_recurrence(Some(1), Some(2)).is_ok());
    assert!(
        validate_schedule_recurrence(
            Some(MAX_SCHEDULE_HORIZON_MS),
            Some(MAX_SCHEDULE_RECURRENCES)
        )
        .is_ok()
    );

    let count_only = validate_schedule_recurrence(None, Some(2));
    assert!(count_only.is_err());
    if let Err(err) = count_only {
        assert!(format!("{err}").contains("schedule count requires interval_ms"));
    }

    let interval_only = validate_schedule_recurrence(Some(1_000), None);
    assert!(interval_only.is_err());
    if let Err(err) = interval_only {
        assert!(format!("{err}").contains("a recurring schedule requires a finite count"));
    }

    assert!(validate_schedule_recurrence(Some(0), Some(2)).is_err());
    assert!(
        validate_schedule_recurrence(Some(MAX_SCHEDULE_HORIZON_MS.saturating_add(1)), Some(2))
            .is_err()
    );
    assert!(validate_schedule_recurrence(Some(1), Some(1)).is_err());
    assert!(
        validate_schedule_recurrence(Some(1), Some(MAX_SCHEDULE_RECURRENCES.saturating_add(1)))
            .is_err()
    );

    assert!(validate_schedule_id(" ~").is_ok());
    assert!(validate_schedule_id(&"s".repeat(MAX_SCHEDULE_ID_BYTES)).is_ok());
    assert!(validate_schedule_id("").is_err());
    assert!(validate_schedule_id(&"s".repeat(MAX_SCHEDULE_ID_BYTES.saturating_add(1))).is_err());
    assert!(validate_schedule_id("bad\x1fid").is_err());
    assert!(validate_schedule_id("bad\x7fid").is_err());
}

#[test]
fn validate_kv_key_and_blob_hash_exact_ascii_and_hex_edges() {
    assert!(validate_kv_key(" ").is_ok());
    assert!(validate_kv_key("~").is_ok());
    assert!(validate_kv_key(&"k".repeat(MAX_KV_KEY_BYTES)).is_ok());

    let empty_kv = validate_kv_key("");
    assert!(empty_kv.is_err());
    if let Err(err) = empty_kv {
        assert!(format!("{err}").contains("kv key must be 1 to 256 bytes"));
    }
    assert!(validate_kv_key(&"k".repeat(MAX_KV_KEY_BYTES.saturating_add(1))).is_err());

    let ctrl_kv = validate_kv_key("a\x1fb");
    assert!(ctrl_kv.is_err());
    if let Err(err) = ctrl_kv {
        assert!(format!("{err}").contains("kv key must be printable ASCII"));
    }
    assert!(validate_kv_key("a\x7fb").is_err());

    let valid_hex = "0123456789abcdef".repeat(4);
    assert_eq!(valid_hex.len(), MAX_BLOB_ID_BYTES);
    assert!(validate_blob_hash(&valid_hex).is_ok());

    let short_hex = "a".repeat(MAX_BLOB_ID_BYTES.saturating_sub(1));
    let short_err = validate_blob_hash(&short_hex);
    assert!(short_err.is_err());
    if let Err(err) = short_err {
        assert!(format!("{err}").contains("blob hash must be 64 hex characters"));
    }
    assert!(validate_blob_hash(&"a".repeat(MAX_BLOB_ID_BYTES.saturating_add(1))).is_err());

    let upper_hex = format!("A{}", "a".repeat(MAX_BLOB_ID_BYTES.saturating_sub(1)));
    let upper_err = validate_blob_hash(&upper_hex);
    assert!(upper_err.is_err());
    if let Err(err) = upper_err {
        assert!(format!("{err}").contains("blob hash must be lowercase hex"));
    }

    let non_hex = format!("g{}", "a".repeat(MAX_BLOB_ID_BYTES.saturating_sub(1)));
    assert!(validate_blob_hash(&non_hex).is_err());
}

#[test]
fn parse_loc_watch_interval_ms_and_device_manifest_version_edges() {
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch"),
        Ok(MIN_LOC_WATCH_INTERVAL_MS)
    );
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch:5000"),
        Ok(MIN_LOC_WATCH_INTERVAL_MS)
    );
    assert_eq!(parse_loc_watch_interval_ms("loc.watch:15000"), Ok(15_000));

    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch:4999"),
        Err(CapError::bad_args_with(
            "loc.watch interval below the floor"
        ))
    );
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch:abc"),
        Err(CapError::bad_args_with(
            "loc.watch interval is not a number"
        ))
    );
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watchx"),
        Err(CapError::bad_args_with("not a loc.watch spec"))
    );
    assert_eq!(
        parse_loc_watch_interval_ms("time.tick:5000"),
        Err(CapError::bad_args_with("not a loc.watch spec"))
    );

    assert_eq!(
        DeviceManifest::requested_version(&serde_json::json!({})),
        Ok(DEVICE_MANIFEST_VERSION)
    );
    assert_eq!(
        DeviceManifest::requested_version(&serde_json::json!({"v": 1})),
        Ok(DEVICE_MANIFEST_VERSION)
    );
    assert_eq!(
        DeviceManifest::requested_version(&serde_json::json!({"v": 2})),
        Err(CapError::bad_args_with(
            "unsupported device manifest version"
        ))
    );
    assert_eq!(
        DeviceManifest::requested_version(&serde_json::json!({"v": "1"})),
        Err(CapError::bad_args_with(
            "device.info v is not an unsigned integer"
        ))
    );
}
