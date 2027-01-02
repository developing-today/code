//! Contract tests for `id_android_remote::records` (Refs #30665).
//!
//! Exercises `records_frame` trimming, blank omission, control-character
//! rejection, and `MAX_PREFIX_BYTES` bounds, plus `records_page` sorted row
//! projection, non-string JSON rendering, control-character sanitization,
//! `MAX_RECORD_ROWS` capping/hidden counts, and malformed-reply errors without
//! unwrap/expect/panic.

use id_android_remote::records::{
    MAX_PREFIX_BYTES, MAX_RECORD_ROWS, RecordRow, records_frame, records_page,
};
use serde_json::{Map, Value, json};

#[test]
fn records_frame_trims_and_omits_blank_prefix_or_cursor() -> Result<(), String> {
    let bare = records_frame("cap-1", Some("   "), None)
        .map_err(|err| format!("bare records_frame failed: {err}"))?;
    assert_eq!(bare, json!({"type": "records", "capability": "cap-1"}));

    let bounded_prefix = "p".repeat(MAX_PREFIX_BYTES);
    let exact = records_frame(
        "cap-2",
        Some(&format!(" {bounded_prefix} ")),
        Some(" cursor-9 "),
    )
    .map_err(|err| format!("exact-bound records_frame failed: {err}"))?;
    assert_eq!(exact["type"], "records");
    assert_eq!(exact["capability"], "cap-2");
    assert_eq!(exact["prefix"], bounded_prefix);
    assert_eq!(exact["after"], "cursor-9");
    Ok(())
}

#[test]
fn records_frame_rejects_control_chars_and_oversized_prefix_or_cursor() {
    assert!(records_frame("cap", Some("bad\nprefix"), None).is_err());
    assert!(records_frame("cap", Some("bad\tprefix"), None).is_err());
    assert!(records_frame("cap", None, Some("bad\rcursor")).is_err());

    let too_long = "x".repeat(MAX_PREFIX_BYTES + 1);
    assert!(records_frame("cap", Some(&too_long), None).is_err());
    assert!(records_frame("cap", None, Some(&too_long)).is_err());
}

#[test]
fn records_page_sorts_keys_sanitizes_control_chars_and_truncates_long_values() -> Result<(), String>
{
    let long_value = "v".repeat(250);
    let reply = json!({
        "type": "records",
        "sequence": 42,
        "next_after": "z/next",
        "records": {
            "b/num": 99,
            "a/str": "hello\nworld\u{1b}[0m",
            "c/long": long_value,
            "d/obj": {"ok": true}
        }
    });

    let page = records_page(&reply, Some("  a/  "))
        .map_err(|err| format!("records_page failed: {err}"))?;
    assert_eq!(page.sequence, 42);
    assert_eq!(page.prefix.as_deref(), Some("a/"));
    assert_eq!(page.next_after.as_deref(), Some("z/next"));
    assert_eq!(page.hidden, 0);
    assert_eq!(page.rows.len(), 4);

    assert_eq!(
        page.rows[0],
        RecordRow {
            key: "a/str".to_owned(),
            value: "hello world [0m".to_owned(),
        }
    );
    assert_eq!(
        page.rows[1],
        RecordRow {
            key: "b/num".to_owned(),
            value: "99".to_owned(),
        }
    );
    assert_eq!(page.rows[2].key, "c/long");
    assert!(page.rows[2].value.ends_with('…'));
    assert_eq!(page.rows[2].value.chars().count(), 201);
    assert_eq!(
        page.rows[3],
        RecordRow {
            key: "d/obj".to_owned(),
            value: "{\"ok\":true}".to_owned(),
        }
    );
    Ok(())
}

#[test]
fn records_page_caps_rows_at_max_record_rows_and_reports_hidden_count() -> Result<(), String> {
    let mut map = Map::new();
    let total = MAX_RECORD_ROWS + 7;
    for i in 0..total {
        map.insert(format!("k/{i:04}"), Value::String(format!("val-{i}")));
    }
    let reply = json!({
        "type": "records",
        "sequence": 100,
        "records": Value::Object(map)
    });

    let page = records_page(&reply, Some("   "))
        .map_err(|err| format!("capped records_page failed: {err}"))?;
    assert_eq!(page.prefix, None);
    assert_eq!(page.next_after, None);
    assert_eq!(page.rows.len(), MAX_RECORD_ROWS);
    assert_eq!(page.hidden, 7);
    assert_eq!(page.rows[0].key, "k/0000");
    assert_eq!(
        page.rows[MAX_RECORD_ROWS - 1].key,
        format!("k/{:04}", MAX_RECORD_ROWS - 1)
    );
    Ok(())
}

#[test]
fn records_page_rejects_missing_sequence_or_non_object_records() {
    let missing_seq = json!({"type": "records", "records": {}});
    assert!(records_page(&missing_seq, None).is_err());

    let negative_seq = json!({"type": "records", "sequence": -1, "records": {}});
    assert!(records_page(&negative_seq, None).is_err());

    let array_records = json!({"type": "records", "sequence": 1, "records": []});
    assert!(records_page(&array_records, None).is_err());
}
