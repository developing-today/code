//! Contract tests for `id_android_remote::records` (Refs #30665).
//!
//! Pins `MAX_RECORD_ROWS`, `MAX_PREFIX_BYTES`, `records_frame`
//! trimming/rejection, and `records_page` key sorting, page-cap
//! hiding, and missing-field rejections.

use id_android_remote::records::{
    MAX_PREFIX_BYTES, MAX_RECORD_ROWS, records_frame, records_page,
};
use serde_json::{Map, Value, json};

#[test]
fn records_bounds_constants_contract() {
    assert_eq!(MAX_RECORD_ROWS, 200);
    assert_eq!(MAX_PREFIX_BYTES, 256);
}

#[test]
fn records_frame_trims_and_rejects_control_or_oversized_values() {
    let ok = records_frame("cap", Some("  item/  "), Some("  item/a  "));
    assert!(ok.is_ok());
    if let Ok(frame) = ok {
        assert_eq!(frame["type"], "records");
        assert_eq!(frame["prefix"], "item/");
        assert_eq!(frame["after"], "item/a");
    }

    let blank = records_frame("cap", Some("   "), Some(""));
    assert!(blank.is_ok());
    if let Ok(frame) = blank {
        assert!(frame.get("prefix").is_none());
        assert!(frame.get("after").is_none());
    }

    assert!(records_frame("cap", Some("bad\nprefix"), None).is_err());
    assert!(records_frame("cap", None, Some(&"x".repeat(MAX_PREFIX_BYTES + 1))).is_err());
}

#[test]
fn records_page_sorts_keys_caps_rows_and_rejects_malformed_replies() {
    let mut map = Map::new();
    for i in (0..MAX_RECORD_ROWS + 3).rev() {
        map.insert(format!("k-{i:03}"), Value::String(format!("v-{i}")));
    }
    let reply = json!({
        "sequence": 42,
        "records": Value::Object(map),
        "next_after": "k-199",
    });

    let page = records_page(&reply, Some("  k-  "));
    assert!(page.is_ok());
    if let Ok(page) = page {
        assert_eq!(page.sequence, 42);
        assert_eq!(page.prefix.as_deref(), Some("k-"));
        assert_eq!(page.rows.len(), MAX_RECORD_ROWS);
        assert_eq!(page.hidden, 3);
        assert_eq!(page.rows[0].key, "k-000");
        assert_eq!(page.next_after.as_deref(), Some("k-199"));
    }

    assert!(records_page(&json!({"records": {}}), None).is_err());
    assert!(records_page(&json!({"sequence": 1}), None).is_err());
}
