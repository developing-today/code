//! Integration tests for `id_android_remote::records` (Refs #30665).
//!
//! Verifies `records_frame` trimming, blank omission, and `MAX_PREFIX_BYTES` /
//! control-char rejection, plus `records_page` lexicographic ordering, JSON
//! rendering, sanitization, ellipsis truncation, and `MAX_RECORD_ROWS` capping.

use id_android_remote::records::{
    MAX_PREFIX_BYTES, MAX_RECORD_ROWS, RecordRow, records_frame, records_page,
};
use serde_json::{Map, Value, json};

#[test]
fn records_frame_trims_valid_bounds_and_rejects_control_or_overlong_inputs() {
    let exact_prefix = "p".repeat(MAX_PREFIX_BYTES);
    match records_frame(
        "cap.records",
        Some(exact_prefix.as_str()),
        Some("  cursor/1  "),
    ) {
        Ok(frame) => {
            assert_eq!(frame["type"], json!("records"));
            assert_eq!(frame["capability"], json!("cap.records"));
            assert_eq!(frame["prefix"], json!(exact_prefix));
            assert_eq!(frame["after"], json!("cursor/1"));
        }
        Err(err) => assert!(false, "exact MAX_PREFIX_BYTES prefix should succeed: {err}"),
    }

    // Blank prefix and after are omitted cleanly.
    match records_frame("cap.records", Some("   "), Some("\t ")) {
        Ok(frame) => {
            assert_eq!(
                frame,
                json!({"type": "records", "capability": "cap.records"})
            );
        }
        Err(err) => assert!(false, "blank optional fields should succeed: {err}"),
    }

    let overlong = "x".repeat(MAX_PREFIX_BYTES + 1);
    assert!(records_frame("cap.records", Some(&overlong), None).is_err());
    assert!(records_frame("cap.records", None, Some(&overlong)).is_err());
    assert!(records_frame("cap.records", Some("bad\nprefix"), None).is_err());
    assert!(records_frame("cap.records", None, Some("bad\x07after")).is_err());
}

#[test]
fn records_page_sorts_keys_renders_values_and_sanitizes_control_chars() {
    let reply = json!({
        "type": "records",
        "sequence": 42,
        "next_after": "z/next",
        "records": {
            "z/bool": true,
            "a/str": "hello\x07world\nline2",
            "m/obj": {"k": [1, 2]},
            "b/null": null
        }
    });

    match records_page(&reply, Some("  a/  ")) {
        Ok(page) => {
            assert_eq!(page.sequence, 42);
            assert_eq!(page.prefix.as_deref(), Some("a/"));
            assert_eq!(page.next_after.as_deref(), Some("z/next"));
            assert_eq!(page.hidden, 0);
            assert_eq!(
                page.rows,
                vec![
                    RecordRow {
                        key: "a/str".to_string(),
                        value: "hello world line2".to_string(),
                    },
                    RecordRow {
                        key: "b/null".to_string(),
                        value: "null".to_string(),
                    },
                    RecordRow {
                        key: "m/obj".to_string(),
                        value: "{\"k\":[1,2]}".to_string(),
                    },
                    RecordRow {
                        key: "z/bool".to_string(),
                        value: "true".to_string(),
                    },
                ]
            );
        }
        Err(err) => assert!(false, "records_page failed: {err}"),
    }
}

#[test]
fn records_page_caps_rows_truncates_long_values_and_rejects_malformed_frames() {
    let mut map = Map::new();
    for idx in 0..(MAX_RECORD_ROWS + 4) {
        map.insert(format!("row/{idx:04}"), json!("v".repeat(300)));
    }
    let reply = json!({
        "type": "records",
        "sequence": 9,
        "records": Value::Object(map)
    });

    match records_page(&reply, Some("  ")) {
        Ok(page) => {
            assert_eq!(page.prefix, None);
            assert_eq!(page.rows.len(), MAX_RECORD_ROWS);
            assert_eq!(page.hidden, 4);
            assert_eq!(page.next_after, None);
            assert!(page.rows[0].value.ends_with('…'));
            assert_eq!(page.rows[0].value.chars().count(), 201);
        }
        Err(err) => assert!(false, "bounded records_page failed: {err}"),
    }

    // Missing sequence, negative sequence, or non-object records must fail.
    assert!(records_page(&json!({"type": "records", "records": {}}), None).is_err());
    assert!(
        records_page(
            &json!({"type": "records", "sequence": -1, "records": {}}),
            None
        )
        .is_err()
    );
    assert!(
        records_page(
            &json!({"type": "records", "sequence": 1, "records": []}),
            None
        )
        .is_err()
    );
}
