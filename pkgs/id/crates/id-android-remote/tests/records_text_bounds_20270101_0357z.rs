//! Additive integration tests for `id_android_remote::records` and
//! `id_android_remote::text_input` (Refs #30665, #29615).
//!
//! Covers `records_frame` trimming and control-character/size guards, `records_page`
//! deterministic sorting, row caps, ellipsis truncation, and Android bridge JSON
//! omission, alongside `RemoteKey`, `key_frame`, `text_frame`, and `resize_frame`
//! boundary contracts.

use id_android_remote::check_client_frame;
use id_android_remote::records::{
    MAX_PREFIX_BYTES, MAX_RECORD_ROWS, RecordRow, RecordsPage, records_frame, records_page,
};
use id_android_remote::text_input::{
    MAX_GRID_COLUMNS, MAX_GRID_ROWS, MAX_TEXT_BYTES, RemoteKey, key_frame, resize_frame,
    text_frame,
};
use serde_json::{Map, Value, json};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn records_frame_and_page_enforce_trimming_sorting_caps_and_sanitization() -> TestResult {
    // Blank prefix/after are omitted cleanly.
    let minimal = records_frame("cap-0357z", Some("   "), Some("  "))?;
    assert_eq!(minimal, json!({"type": "records", "capability": "cap-0357z"}));
    assert_eq!(check_client_frame(&minimal)?, "records");

    // Exact MAX_PREFIX_BYTES is accepted after trimming; +1 and control bytes are rejected.
    let max_prefix = "x".repeat(MAX_PREFIX_BYTES);
    let bounded = records_frame("cap-0357z", Some(&format!(" {max_prefix} ")), Some(" c/9 "))?;
    assert_eq!(bounded["prefix"], max_prefix);
    assert_eq!(bounded["after"], "c/9");
    assert_eq!(check_client_frame(&bounded)?, "records");

    let oversized = "x".repeat(MAX_PREFIX_BYTES + 1);
    assert!(records_frame("cap-0357z", Some(&oversized), None).is_err());
    assert!(records_frame("cap-0357z", None, Some(&oversized)).is_err());
    assert!(records_frame("cap-0357z", Some("bad\r\nkey"), None).is_err());
    assert!(records_frame("cap-0357z", None, Some("bad\tcursor")).is_err());

    // Deterministic lexicographic sort and control-byte sanitization.
    let reply = json!({
        "type": "records",
        "sequence": 42,
        "next_after": "z/end",
        "records": {
            "z/num": 7,
            "a/msg": "ok\x1b[0m\tnow",
            "m/flag": false
        }
    });
    let page: RecordsPage = records_page(&reply, Some("  a/  "))?;
    assert_eq!(page.sequence, 42);
    assert_eq!(page.prefix.as_deref(), Some("a/"));
    assert_eq!(page.next_after.as_deref(), Some("z/end"));
    assert_eq!(page.hidden, 0);
    assert_eq!(
        page.rows,
        vec![
            RecordRow {
                key: "a/msg".to_owned(),
                value: "ok [0m now".to_owned(),
            },
            RecordRow {
                key: "m/flag".to_owned(),
                value: "false".to_owned(),
            },
            RecordRow {
                key: "z/num".to_owned(),
                value: "7".to_owned(),
            },
        ]
    );

    // Row cap enforcement, hidden counter, and ellipsis truncation.
    let mut overflow = Map::new();
    for idx in 0..(MAX_RECORD_ROWS + 5) {
        overflow.insert(format!("k/{idx:04}"), Value::String("q".repeat(240)));
    }
    let capped = records_page(
        &json!({"type": "records", "sequence": 43, "records": Value::Object(overflow)}),
        None,
    )?;
    assert_eq!(capped.rows.len(), MAX_RECORD_ROWS);
    assert_eq!(capped.hidden, 5);
    assert!(capped.rows[0].value.ends_with('…'));
    let wire_json = serde_json::to_value(&capped)?;
    assert!(wire_json.get("prefix").is_none());
    assert!(wire_json.get("next_after").is_none());
    Ok(())
}

#[test]
fn text_input_keys_paste_and_resize_frames_enforce_bounds() -> TestResult {
    let key_cases = [
        (0, RemoteKey::Enter, "0d"),
        (1, RemoteKey::Backspace, "7f"),
        (2, RemoteKey::Tab, "09"),
        (3, RemoteKey::Escape, "1b"),
        (4, RemoteKey::ArrowUp, "1b5b41"),
        (5, RemoteKey::ArrowDown, "1b5b42"),
        (6, RemoteKey::ArrowRight, "1b5b43"),
        (7, RemoteKey::ArrowLeft, "1b5b44"),
    ];
    for (code, key, expected_hex) in key_cases {
        assert_eq!(RemoteKey::from_code(code), Some(key));
        let frame = key_frame(key)?;
        assert_eq!(frame["type"], "input");
        assert_eq!(frame["data_hex"], expected_hex);
    }
    assert_eq!(RemoteKey::from_code(-1), None);
    assert_eq!(RemoteKey::from_code(8), None);

    // Paste text bounds.
    assert!(text_frame("").is_err());
    let max_paste = "p".repeat(MAX_TEXT_BYTES);
    let ok_paste = text_frame(&max_paste)?;
    assert_eq!(ok_paste["type"], "paste");
    assert_eq!(ok_paste["text"], max_paste);
    assert!(text_frame(&"p".repeat(MAX_TEXT_BYTES + 1)).is_err());

    // Resize grid bounds.
    assert!(resize_frame(0, 24).is_err());
    assert!(resize_frame(80, 0).is_err());
    assert!(resize_frame(MAX_GRID_COLUMNS + 1, 24).is_err());
    assert!(resize_frame(80, MAX_GRID_ROWS + 1).is_err());

    let ok_resize = resize_frame(MAX_GRID_COLUMNS, MAX_GRID_ROWS)?;
    assert_eq!(ok_resize["type"], "resize");
    assert_eq!(ok_resize["cols"], MAX_GRID_COLUMNS);
    assert_eq!(ok_resize["rows"], MAX_GRID_ROWS);
    Ok(())
}
