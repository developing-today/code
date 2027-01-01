//! Integration regression tests for `id_android_remote::records` (`Refs #30665`).
//!
//! Covers `records_frame` query construction, trimming, control-character and
//! byte-length guards, `records_page` deterministic sorting, value formatting,
//! control-character sanitization, truncation ellipsis, row caps, and serde output.

use id_android_remote::check_client_frame;
use id_android_remote::records::{
    MAX_PREFIX_BYTES, MAX_RECORD_ROWS, RecordRow, RecordsPage, records_frame, records_page,
};
use serde_json::{Map, Value, json};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn records_frame_trims_omits_blank_fields_and_passes_contract() -> TestResult {
    let minimal = records_frame("cap-1", Some("   "), None)?;
    assert_eq!(minimal, json!({"type": "records", "capability": "cap-1"}));
    assert_eq!(check_client_frame(&minimal)?, "records");

    let exact_prefix = "p".repeat(MAX_PREFIX_BYTES);
    let bounded = records_frame("cap-2", Some(&format!("  {exact_prefix}  ")), Some(" k/1 "))?;
    assert_eq!(bounded["prefix"], exact_prefix);
    assert_eq!(bounded["after"], "k/1");
    assert_eq!(check_client_frame(&bounded)?, "records");
    Ok(())
}

#[test]
fn records_frame_rejects_control_chars_and_oversized_prefix_or_cursor() {
    assert!(records_frame("cap", Some("line1\nline2"), None).is_err());
    assert!(records_frame("cap", Some("tab\there"), None).is_err());
    assert!(records_frame("cap", None, Some("bad\x00cursor")).is_err());

    let too_long = "k".repeat(MAX_PREFIX_BYTES + 1);
    assert!(records_frame("cap", Some(&too_long), None).is_err());
    assert!(records_frame("cap", None, Some(&too_long)).is_err());
}

#[test]
fn records_page_sorts_keys_sanitizes_controls_and_formats_json_values() -> TestResult {
    let reply = json!({
        "type": "records",
        "sequence": 19,
        "next_after": "z/cursor",
        "records": {
            "z/bool": true,
            "a/text": "hello\x1b[31mworld\t!",
            "m/obj": {"count": 4, "tags": ["x"]},
            "b/null": null,
        }
    });

    let page: RecordsPage = records_page(&reply, Some("  a/  "))?;
    assert_eq!(page.sequence, 19);
    assert_eq!(page.prefix.as_deref(), Some("a/"));
    assert_eq!(page.next_after.as_deref(), Some("z/cursor"));
    assert_eq!(page.hidden, 0);
    assert_eq!(
        page.rows,
        vec![
            RecordRow {
                key: "a/text".to_owned(),
                value: "hello [31mworld !".to_owned(),
            },
            RecordRow {
                key: "b/null".to_owned(),
                value: "null".to_owned(),
            },
            RecordRow {
                key: "m/obj".to_owned(),
                value: "{\"count\":4,\"tags\":[\"x\"]}".to_owned(),
            },
            RecordRow {
                key: "z/bool".to_owned(),
                value: "true".to_owned(),
            },
        ]
    );
    Ok(())
}

#[test]
fn records_page_caps_rows_tracks_hidden_truncates_long_text_and_skips_none_fields() -> TestResult {
    let mut map = Map::new();
    for idx in 0..(MAX_RECORD_ROWS + 7) {
        map.insert(format!("rec/{idx:04}"), Value::String("v".repeat(250)));
    }
    let reply = json!({
        "type": "records",
        "sequence": 88,
        "records": Value::Object(map),
    });

    let page = records_page(&reply, Some("   "))?;
    assert_eq!(page.sequence, 88);
    assert_eq!(page.prefix, None);
    assert_eq!(page.next_after, None);
    assert_eq!(page.rows.len(), MAX_RECORD_ROWS);
    assert_eq!(page.hidden, 7);
    assert!(page.rows[0].value.ends_with('…'));
    assert_eq!(page.rows[0].value.chars().count(), 201);

    // Optional None fields must be omitted when serialized for Android bridge JSON.
    let serialized = serde_json::to_value(&page)?;
    assert!(serialized.get("prefix").is_none());
    assert!(serialized.get("next_after").is_none());
    assert_eq!(serialized["hidden"], 7);
    Ok(())
}

#[test]
fn records_page_rejects_missing_or_wrong_typed_sequence_or_records() {
    assert!(records_page(&json!({"type": "records", "records": {}}), None).is_err());
    assert!(
        records_page(
            &json!({"type": "records", "sequence": -1, "records": {}}),
            None
        )
        .is_err()
    );
    assert!(records_page(&json!({"type": "records", "sequence": 1}), None).is_err());
    assert!(
        records_page(
            &json!({"type": "records", "sequence": 1, "records": []}),
            None
        )
        .is_err()
    );
}
