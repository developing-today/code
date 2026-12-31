//! Integration tests for `id_android_remote::records` (Refs #30665).

use id_android_remote::check_client_frame;
use id_android_remote::records::{
    MAX_PREFIX_BYTES, MAX_RECORD_ROWS, RecordRow, RecordsPage, records_frame, records_page,
};
use serde_json::{Map, Value, json};

#[test]
fn records_frame_trims_omits_blank_and_enforces_prefix_limits() {
    let blank_opts = records_frame("cap-1", Some("   "), Some(""));
    assert!(blank_opts.is_ok());
    if let Ok(frame) = blank_opts {
        assert_eq!(frame["type"], "records");
        assert_eq!(frame["capability"], "cap-1");
        assert!(frame.get("prefix").is_none());
        assert!(frame.get("after").is_none());
        assert_eq!(check_client_frame(&frame).ok().as_deref(), Some("records"));
    }

    let trimmed = records_frame("cap-1", Some("  cfg/  "), Some("  cfg/a  "));
    assert!(trimmed.is_ok());
    if let Ok(frame) = trimmed {
        assert_eq!(frame["prefix"], "cfg/");
        assert_eq!(frame["after"], "cfg/a");
        assert_eq!(check_client_frame(&frame).ok().as_deref(), Some("records"));
    }

    let exact_max = "k".repeat(MAX_PREFIX_BYTES);
    assert!(records_frame("cap-1", Some(&exact_max), None).is_ok());

    let over_max = "k".repeat(MAX_PREFIX_BYTES + 1);
    assert!(records_frame("cap-1", Some(&over_max), None).is_err());
    assert!(records_frame("cap-1", Some("bad\nprefix"), None).is_err());
    assert!(records_frame("cap-1", None, Some("bad\tcursor")).is_err());
}

#[test]
fn records_page_sorts_sanitizes_formats_json_and_truncates_long_values() {
    let long_val = "v".repeat(205);
    let reply = json!({
        "type": "records",
        "sequence": 42,
        "records": {
            "z/num": 7,
            "a/str": "hello\x07\nworld",
            "m/long": long_val,
        },
        "next_after": "z/num",
    });

    let expected_long = format!("{}…", "v".repeat(200));
    assert_eq!(
        records_page(&reply, Some("  a/  ")).ok(),
        Some(RecordsPage {
            sequence: 42,
            prefix: Some("a/".to_owned()),
            rows: vec![
                RecordRow {
                    key: "a/str".to_owned(),
                    value: "hello  world".to_owned(),
                },
                RecordRow {
                    key: "m/long".to_owned(),
                    value: expected_long,
                },
                RecordRow {
                    key: "z/num".to_owned(),
                    value: "7".to_owned(),
                },
            ],
            hidden: 0,
            next_after: Some("z/num".to_owned()),
        })
    );
}

#[test]
fn records_page_caps_rows_at_max_record_rows_and_rejects_malformed_replies() {
    let mut map = Map::new();
    for i in 0..MAX_RECORD_ROWS + 7 {
        map.insert(format!("k-{i:03}"), Value::from(i as u64));
    }
    let reply = json!({
        "type": "records",
        "sequence": 9,
        "records": Value::Object(map),
    });

    let page = records_page(&reply, Some("   "));
    assert!(page.is_ok());
    if let Ok(page) = page {
        assert_eq!(page.prefix, None);
        assert_eq!(page.rows.len(), MAX_RECORD_ROWS);
        assert_eq!(page.hidden, 7);
        assert_eq!(page.rows[0].key, "k-000");
    }

    assert!(records_page(&json!({"type": "records", "records": {}}), None).is_err());
    assert!(
        records_page(
            &json!({"type": "records", "sequence": 1, "records": []}),
            None
        )
        .is_err()
    );
}
