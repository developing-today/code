//! Contract tests for `WANTS_PROTOCOL.md` §2 (`## 2. Enforced Limits`).
//!
//! Verifies all §2.1 framing/subscription/event constants, all §2.2
//! provider-specific limits and derived arithmetic invariants, client provider
//! manifest bounds, `UNKNOWN_CAP_USAGE_KEY` aggregation, and exact boundary
//! enforcement across `result_event`, `parse_loc_watch_interval_ms`,
//! `validate_schedule_recurrence`, `validate_schedule_id`, `validate_kv_key`,
//! `validate_blob_hash`, and `DeviceManifest`.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_MANIFEST, CLIENT_FILE_READ_NAME,
    CLIENT_NOTIFY_MANIFEST, CLIENT_NOTIFY_NAME, CLIENT_PROVIDER_NAMESPACE, CapError, CapLedger,
    CapUsage, DEVICE_MANIFEST_VERSION, Decision, DeviceManifest, HTTP_FETCH_RATE_WINDOW_MS,
    MAX_ARGS_BYTES, MAX_BLOB_BYTES, MAX_BLOB_ENCODED_BYTES, MAX_BLOB_ID_BYTES,
    MAX_BLOB_TOTAL_BYTES, MAX_BLOBS, MAX_CHAT_HISTORY_LINES, MAX_CLIENT_FILE_READ_BYTES,
    MAX_CLIENT_NOTIFY_RESPONSE_BYTES, MAX_EVENT_BYTES, MAX_HTTP_FETCH_BURST,
    MAX_HTTP_FETCH_REDIRECTS, MAX_HTTP_FETCH_RESPONSE_BYTES, MAX_HTTP_FETCH_TIMEOUT_MS,
    MAX_HTTP_FETCH_URL_BYTES, MAX_KV_ENTRIES, MAX_KV_KEY_BYTES, MAX_KV_TOTAL_BYTES,
    MAX_KV_VALUE_BYTES, MAX_LOC_WATCHES, MAX_NAME_BYTES, MAX_NOTIFY_BURST, MAX_PENDING_FORMS,
    MAX_PENDING_SCHEDULES, MAX_RECORDS_PAGE_BYTES, MAX_RECORDS_RESULT_PAGE_BYTES,
    MAX_SCHEDULE_FIRES_PER_WAKEUP, MAX_SCHEDULE_HORIZON_DAYS, MAX_SCHEDULE_HORIZON_MS,
    MAX_SCHEDULE_ID_BYTES, MAX_SCHEDULE_RECURRENCES, MAX_SELECTED_RECORD_ID_BYTES,
    MAX_SELECTED_RECORDS, MAX_TICK_INTERVALS, MAX_WANTS_BYTES, MAX_WANTS_ENTRIES,
    MIN_LOC_WATCH_INTERVAL_MS, NOTIFY_RATE_WINDOW_MS, ProviderBound, ProviderSide,
    RESULT_EVENT_ENVELOPE_BYTES, UNKNOWN_CAP_USAGE_KEY, WANTS_VERSION,
    parse_loc_watch_interval_ms, result_event, validate_blob_hash, validate_kv_key,
    validate_schedule_id, validate_schedule_recurrence,
};
use serde_json::json;

#[test]
fn section2_1_framing_and_protocol_constants_match_spec() {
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
fn section2_2_provider_limits_and_derived_arithmetic_invariants_match_spec() {
    assert_eq!(MAX_CHAT_HISTORY_LINES, 64);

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

    assert_eq!(MAX_KV_KEY_BYTES, 256);
    assert_eq!(MAX_KV_VALUE_BYTES, 8_192);
    assert_eq!(MAX_KV_ENTRIES, 1_024);
    assert_eq!(MAX_KV_TOTAL_BYTES, 65_536);

    assert_eq!(MAX_BLOB_ID_BYTES, 64);
    assert_eq!(MAX_BLOB_BYTES, 4_096);
    assert_eq!(MAX_BLOB_ENCODED_BYTES, 5_464);
    assert_eq!(MAX_BLOB_ENCODED_BYTES, 4 * MAX_BLOB_BYTES.div_ceil(3));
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
    assert_eq!(
        MAX_RECORDS_RESULT_PAGE_BYTES,
        MAX_EVENT_BYTES - RESULT_EVENT_ENVELOPE_BYTES
    );
    assert_eq!(MAX_RECORDS_PAGE_BYTES, 786_432);
    assert_eq!(MAX_SELECTED_RECORDS, 64);
    assert_eq!(MAX_SELECTED_RECORD_ID_BYTES, 256);

    assert_eq!(DEVICE_MANIFEST_VERSION, 1);
    assert_eq!(MAX_CLIENT_FILE_READ_BYTES, 32_768);
    assert_eq!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES, 1_024);
}

#[test]
fn client_provider_manifests_bind_declared_section2_limits() {
    assert_eq!(CLIENT_CATALOG_ENTRIES.len(), 2);
    assert!(CLIENT_FILE_READ_NAME.starts_with(CLIENT_PROVIDER_NAMESPACE));
    assert!(CLIENT_NOTIFY_NAME.starts_with(CLIENT_PROVIDER_NAMESPACE));

    assert_eq!(CLIENT_FILE_READ_MANIFEST.side, ProviderSide::Client);
    assert_eq!(CLIENT_FILE_READ_MANIFEST.side_contract_violation(), None);
    assert_eq!(
        CLIENT_FILE_READ_MANIFEST.bounds,
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::ResponseBytes(MAX_CLIENT_FILE_READ_BYTES),
        ]
    );

    assert_eq!(CLIENT_NOTIFY_MANIFEST.side, ProviderSide::Client);
    assert_eq!(CLIENT_NOTIFY_MANIFEST.side_contract_violation(), None);
    assert_eq!(
        CLIENT_NOTIFY_MANIFEST.bounds,
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::ResponseBytes(MAX_CLIENT_NOTIFY_RESPONSE_BYTES),
        ]
    );
}

#[test]
fn result_event_enforces_exact_max_event_bytes_boundary() {
    let probe = result_event("r1", Ok(json!("")));
    let exact_payload_len = MAX_EVENT_BYTES - probe.len();

    let exact_event = result_event("r1", Ok(json!("a".repeat(exact_payload_len))));
    assert_eq!(exact_event.len(), MAX_EVENT_BYTES);
    assert!(exact_event.contains(r#""ok":true"#));

    let oversize_event = result_event("r1", Ok(json!("a".repeat(exact_payload_len + 1))));
    assert!(oversize_event.len() <= MAX_EVENT_BYTES);
    assert_eq!(
        oversize_event,
        r#"{"cap":"result","error":"result_too_large","id":"r1","ok":false}"#
    );
}

#[test]
fn unknown_cap_usage_key_bounds_ledger_usage_map_cardinality() {
    let mut ledger = CapLedger::new(BTreeSet::new(), true);
    for idx in 0..8 {
        let name = format!("guest.unknown.{idx}");
        assert_eq!(ledger.decide(&name), Decision::Deny(CapError::unknown()));
    }
    assert_eq!(ledger.usage().len(), 1);
    assert_eq!(
        ledger.usage().get(UNKNOWN_CAP_USAGE_KEY),
        Some(&CapUsage {
            allowed: 0,
            denied: 8,
        })
    );
}

#[test]
fn loc_watch_interval_and_schedule_recurrence_boundaries() {
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch"),
        Ok(MIN_LOC_WATCH_INTERVAL_MS)
    );
    assert_eq!(
        parse_loc_watch_interval_ms(&format!("loc.watch:{MIN_LOC_WATCH_INTERVAL_MS}")),
        Ok(MIN_LOC_WATCH_INTERVAL_MS)
    );
    assert_eq!(
        parse_loc_watch_interval_ms(&format!("loc.watch:{}", MIN_LOC_WATCH_INTERVAL_MS - 1))
            .err()
            .map(|err| err.code()),
        Some("bad_args")
    );

    assert!(validate_schedule_recurrence(None, None).is_ok());
    assert!(validate_schedule_recurrence(Some(1), Some(2)).is_ok());
    assert!(
        validate_schedule_recurrence(
            Some(MAX_SCHEDULE_HORIZON_MS),
            Some(MAX_SCHEDULE_RECURRENCES),
        )
        .is_ok()
    );

    assert!(validate_schedule_recurrence(Some(0), Some(2)).is_err());
    assert!(validate_schedule_recurrence(Some(MAX_SCHEDULE_HORIZON_MS + 1), Some(2)).is_err());
    assert!(validate_schedule_recurrence(Some(1), Some(1)).is_err());
    assert!(validate_schedule_recurrence(Some(1), Some(MAX_SCHEDULE_RECURRENCES + 1)).is_err());
    assert!(validate_schedule_recurrence(Some(1_000), None).is_err());
    assert!(validate_schedule_recurrence(None, Some(2)).is_err());
}

#[test]
fn schedule_id_kv_key_blob_hash_and_device_manifest_version_boundaries() {
    assert!(validate_schedule_id(&"s".repeat(MAX_SCHEDULE_ID_BYTES)).is_ok());
    assert!(validate_schedule_id(" ~").is_ok());
    assert!(validate_schedule_id("").is_err());
    assert!(validate_schedule_id(&"s".repeat(MAX_SCHEDULE_ID_BYTES + 1)).is_err());
    assert!(validate_schedule_id("bad\x1fid").is_err());
    assert!(validate_schedule_id("bad\x7fid").is_err());

    assert!(validate_kv_key(&"k".repeat(MAX_KV_KEY_BYTES)).is_ok());
    assert!(validate_kv_key(" ~").is_ok());
    assert!(validate_kv_key("").is_err());
    assert!(validate_kv_key(&"k".repeat(MAX_KV_KEY_BYTES + 1)).is_err());
    assert!(validate_kv_key("bad\nkey").is_err());
    assert!(validate_kv_key("bad\x7fkey").is_err());

    assert!(validate_blob_hash(&"a".repeat(MAX_BLOB_ID_BYTES)).is_ok());
    assert!(validate_blob_hash(&"0".repeat(MAX_BLOB_ID_BYTES)).is_ok());
    assert!(validate_blob_hash(&"a".repeat(MAX_BLOB_ID_BYTES - 1)).is_err());
    assert!(validate_blob_hash(&"a".repeat(MAX_BLOB_ID_BYTES + 1)).is_err());
    assert!(validate_blob_hash(&"A".repeat(MAX_BLOB_ID_BYTES)).is_err());
    assert!(validate_blob_hash(&"g".repeat(MAX_BLOB_ID_BYTES)).is_err());

    assert_eq!(
        DeviceManifest::requested_version(&json!({})),
        Ok(DEVICE_MANIFEST_VERSION)
    );
    assert_eq!(
        DeviceManifest::requested_version(&json!({"v": DEVICE_MANIFEST_VERSION})),
        Ok(DEVICE_MANIFEST_VERSION)
    );
    assert_eq!(
        DeviceManifest::requested_version(&json!({"v": DEVICE_MANIFEST_VERSION + 1}))
            .err()
            .map(|err| err.code()),
        Some("bad_args")
    );
    assert_eq!(
        DeviceManifest::requested_version(&json!({"v": 0}))
            .err()
            .map(|err| err.code()),
        Some("bad_args")
    );

    let valid_manifest = json!({
        "manifest": {"v": DEVICE_MANIFEST_VERSION},
        "display": {},
        "input": {},
        "sensors": {},
        "audio": {},
        "network": {},
    });
    assert!(DeviceManifest::from_json(&valid_manifest).is_ok());

    let bad_manifest = json!({
        "manifest": {"v": DEVICE_MANIFEST_VERSION + 1},
        "display": {},
        "input": {},
        "sensors": {},
        "audio": {},
        "network": {},
    });
    assert_eq!(
        DeviceManifest::from_json(&bad_manifest)
            .err()
            .map(|err| err.code()),
        Some("bad_args")
    );
}
