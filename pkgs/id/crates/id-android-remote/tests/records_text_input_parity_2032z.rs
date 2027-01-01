//! Integration tests for `id-android-remote` records pagination and text/key/grid
//! input parity with the web, TUI, and native shells (`#30665`, `#29615`, `#1831`).

use id_android_remote::{
    records::{
        MAX_PREFIX_BYTES, MAX_RECORD_ROWS, RecordRow, RecordsPage, records_frame, records_page,
    },
    text_input::{
        MAX_GRID_COLUMNS, MAX_GRID_ROWS, MAX_TEXT_BYTES, RemoteKey, grid_for_surface, key_frame,
        resize_frame, text_frame,
    },
};
use serde_json::{Map, Value, json};

#[test]
fn records_frame_trims_and_omits_blank_prefix_and_cursor() {
    let base = match records_frame("cap-1", None, Some("   ")) {
        Ok(frame) => frame,
        Err(err) => {
            assert!(false, "expected valid base records frame: {err}");
            return;
        }
    };
    assert_eq!(base, json!({ "type": "records", "capability": "cap-1" }));

    let paged = match records_frame("cap-1", Some("  items/ "), Some(" items/042 ")) {
        Ok(frame) => frame,
        Err(err) => {
            assert!(false, "expected valid paged records frame: {err}");
            return;
        }
    };
    assert_eq!(paged["type"], "records");
    assert_eq!(paged["capability"], "cap-1");
    assert_eq!(paged["prefix"], "items/");
    assert_eq!(paged["after"], "items/042");
}

#[test]
fn records_frame_enforces_single_line_and_byte_bounds() {
    let exact = "k".repeat(MAX_PREFIX_BYTES);
    assert!(records_frame("cap", Some(&exact), Some(&exact)).is_ok());

    let over = "k".repeat(MAX_PREFIX_BYTES + 1);
    assert!(records_frame("cap", Some(&over), None).is_err());
    assert!(records_frame("cap", None, Some(&over)).is_err());

    for bad in ["line1\nline2", "tab\there", "cr\rvalue", "nul\0value"] {
        assert!(records_frame("cap", Some(bad), None).is_err());
        assert!(records_frame("cap", None, Some(bad)).is_err());
    }
}

#[test]
fn records_page_sorts_keys_sanitizes_control_chars_and_formats_json_values() {
    let reply = json!({
        "type": "records",
        "sequence": 42,
        "next_after": "z/next",
        "records": {
            "b/num": 99,
            "a/text": "hello\u{1b}[31m\nworld",
            "c/obj": { "ok": true, "n": [1, 2] },
            "d/null": null
        }
    });

    let page: RecordsPage = match records_page(&reply, Some("  a/  ")) {
        Ok(page) => page,
        Err(err) => {
            assert!(false, "expected valid records page: {err}");
            return;
        }
    };

    assert_eq!(page.sequence, 42);
    assert_eq!(page.prefix.as_deref(), Some("a/"));
    assert_eq!(page.next_after.as_deref(), Some("z/next"));
    assert_eq!(page.hidden, 0);
    assert_eq!(
        page.rows,
        vec![
            RecordRow {
                key: "a/text".to_owned(),
                value: "hello [31m world".to_owned(),
            },
            RecordRow {
                key: "b/num".to_owned(),
                value: "99".to_owned(),
            },
            RecordRow {
                key: "c/obj".to_owned(),
                value: "{\"n\":[1,2],\"ok\":true}".to_owned(),
            },
            RecordRow {
                key: "d/null".to_owned(),
                value: "null".to_owned(),
            },
        ]
    );
}

#[test]
fn records_page_caps_rows_tracks_hidden_and_truncates_long_values() {
    let mut records = Map::new();
    for idx in 0..(MAX_RECORD_ROWS + 7) {
        records.insert(format!("rec/{idx:04}"), Value::String("v".repeat(250)));
    }
    let reply = json!({
        "type": "records",
        "sequence": 11,
        "records": records
    });

    let page = match records_page(&reply, Some("   ")) {
        Ok(page) => page,
        Err(err) => {
            assert!(false, "expected bounded records page: {err}");
            return;
        }
    };

    assert_eq!(page.sequence, 11);
    assert_eq!(page.prefix, None);
    assert_eq!(page.next_after, None);
    assert_eq!(page.rows.len(), MAX_RECORD_ROWS);
    assert_eq!(page.hidden, 7);
    assert_eq!(page.rows[0].key, "rec/0000");
    assert!(page.rows[0].value.ends_with('…'));
    assert_eq!(page.rows[0].value.chars().count(), 201);

    // Missing sequence or non-object records must fail cleanly.
    assert!(records_page(&json!({ "type": "records", "records": {} }), None).is_err());
    assert!(
        records_page(
            &json!({ "type": "records", "sequence": 1, "records": [] }),
            None
        )
        .is_err()
    );
}

#[test]
fn text_frame_respects_utf8_byte_limit_and_rejects_empty() {
    assert!(text_frame("").is_err());

    let ascii = match text_frame("open inventory") {
        Ok(frame) => frame,
        Err(err) => {
            assert!(false, "expected valid paste frame: {err}");
            return;
        }
    };
    assert_eq!(ascii["type"], "paste");
    assert_eq!(ascii["text"], "open inventory");

    // 2-byte UTF-8 character repeated to exactly MAX_TEXT_BYTES.
    let exact_utf8 = "é".repeat(MAX_TEXT_BYTES / 2);
    assert_eq!(exact_utf8.len(), MAX_TEXT_BYTES);
    assert!(text_frame(&exact_utf8).is_ok());

    let over_utf8 = format!("{exact_utf8}a");
    assert_eq!(over_utf8.len(), MAX_TEXT_BYTES + 1);
    assert!(text_frame(&over_utf8).is_err());
}

#[test]
fn remote_key_codes_and_terminal_bytes_match_native_shell_parity() {
    let cases: [(i32, RemoteKey, &[u8], &str); 8] = [
        (0, RemoteKey::Enter, b"\r", "0d"),
        (1, RemoteKey::Backspace, &[0x7f], "7f"),
        (2, RemoteKey::Tab, b"\t", "09"),
        (3, RemoteKey::Escape, &[0x1b], "1b"),
        (4, RemoteKey::ArrowUp, b"\x1b[A", "1b5b41"),
        (5, RemoteKey::ArrowDown, b"\x1b[B", "1b5b42"),
        (6, RemoteKey::ArrowRight, b"\x1b[C", "1b5b43"),
        (7, RemoteKey::ArrowLeft, b"\x1b[D", "1b5b44"),
    ];

    for (code, expected_key, expected_bytes, expected_hex) in cases {
        assert_eq!(RemoteKey::from_code(code), Some(expected_key));
        assert_eq!(expected_key.bytes(), expected_bytes);
        let frame = match key_frame(expected_key) {
            Ok(frame) => frame,
            Err(err) => {
                assert!(false, "expected valid input frame for code {code}: {err}");
                return;
            }
        };
        assert_eq!(frame["type"], "input");
        assert_eq!(frame["data_hex"], expected_hex);
    }

    for invalid in [-1, 8, 99, i32::MIN, i32::MAX] {
        assert_eq!(RemoteKey::from_code(invalid), None);
    }
}

#[test]
fn resize_frame_enforces_contract_grid_bounds() {
    let min_grid = match resize_frame(1, 1) {
        Ok(frame) => frame,
        Err(err) => {
            assert!(false, "expected valid min resize frame: {err}");
            return;
        }
    };
    assert_eq!(min_grid["type"], "resize");
    assert_eq!(min_grid["width"].as_u64(), Some(1));
    assert_eq!(min_grid["height"].as_u64(), Some(1));

    let max_grid = match resize_frame(MAX_GRID_COLUMNS, MAX_GRID_ROWS) {
        Ok(frame) => frame,
        Err(err) => {
            assert!(false, "expected valid max resize frame: {err}");
            return;
        }
    };
    assert_eq!(
        max_grid["width"].as_u64(),
        Some(u64::from(MAX_GRID_COLUMNS))
    );
    assert_eq!(max_grid["height"].as_u64(), Some(u64::from(MAX_GRID_ROWS)));

    for (cols, rows) in [
        (0, 1),
        (1, 0),
        (0, 0),
        (MAX_GRID_COLUMNS + 1, 1),
        (1, MAX_GRID_ROWS + 1),
    ] {
        assert!(resize_frame(cols, rows).is_err());
    }
}

#[test]
fn grid_for_surface_clamps_and_rejects_invalid_measurements() {
    assert_eq!(grid_for_surface(1080.0, 1500.0, 22.5, 50.0), Some((48, 30)));
    assert_eq!(grid_for_surface(8.0, 8.0, 24.0, 32.0), Some((1, 1)));
    assert_eq!(
        grid_for_surface(1.0e9, 1.0e9, 1.0, 1.0),
        Some((MAX_GRID_COLUMNS, MAX_GRID_ROWS))
    );

    for bad in [0.0_f32, -0.5, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(grid_for_surface(bad, 100.0, 10.0, 10.0), None);
        assert_eq!(grid_for_surface(100.0, bad, 10.0, 10.0), None);
        assert_eq!(grid_for_surface(100.0, 100.0, bad, 10.0), None);
        assert_eq!(grid_for_surface(100.0, 100.0, 10.0, bad), None);
    }
}
