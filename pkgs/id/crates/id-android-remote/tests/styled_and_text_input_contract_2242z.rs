//! Contract tests for Android styled screen runs and text/key/resize input frames.
//!
//! Covers `id_android_remote::styled` (#29663) and `id_android_remote::text_input` (#29615)
//! without requiring JNI or a live Iroh session.

use id_android_remote::styled::{StyledRun, palette_rgb, styled_rows};
use id_android_remote::text_input::{
    MAX_GRID_COLUMNS, MAX_GRID_ROWS, MAX_TEXT_BYTES, RemoteKey, grid_for_surface, key_frame,
    resize_frame, text_frame,
};
use serde_json::{Value, json};

fn make_cell(symbol: &str, fg: u8, bg: u8, bold: bool) -> Value {
    json!({
        "symbol": symbol,
        "fg": fg,
        "bg": bg,
        "bold": bold,
        "columns": 1
    })
}

#[test]
fn palette_rgb_matches_xterm_256_system_cube_and_grayscale_ranges() {
    assert_eq!(palette_rgb(0), None);
    assert_eq!(palette_rgb(1), Some(0x80_00_00));
    assert_eq!(palette_rgb(7), Some(0xc0_c0_c0));
    assert_eq!(palette_rgb(15), Some(0xff_ff_ff));
    assert_eq!(palette_rgb(16), Some(0x00_00_00));
    assert_eq!(palette_rgb(196), Some(0xff_00_00));
    assert_eq!(palette_rgb(231), Some(0xff_ff_ff));
    assert_eq!(palette_rgb(232), Some(0x08_08_08));
    assert_eq!(palette_rgb(255), Some(0xee_ee_ee));
}

#[test]
fn styled_rows_merges_adjacent_runs_and_sanitizes_line_breaks() {
    let surface = json!({
        "kind": "screen",
        "width": 3,
        "height": 2,
        "cells": [
            make_cell("H", 9, 0, true),
            make_cell("i", 9, 0, true),
            make_cell("!", 0, 0, false),
            make_cell("a", 0, 12, false),
            make_cell("\n", 0, 12, false),
            make_cell("\r", 0, 12, false)
        ]
    });

    let Some(rows) = styled_rows(&surface) else {
        assert!(
            false,
            "expected valid screen surface to produce styled rows"
        );
        return;
    };
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0],
        vec![
            StyledRun {
                text: "Hi".to_owned(),
                fg: Some(0xff_00_00),
                bg: None,
                bold: true,
            },
            StyledRun {
                text: "!".to_owned(),
                fg: None,
                bg: None,
                bold: false,
            },
        ]
    );
    assert_eq!(
        rows[1],
        vec![StyledRun {
            text: "a  ".to_owned(),
            fg: None,
            bg: Some(0x00_00_ff),
            bold: false,
        }]
    );

    let serialized = serde_json::to_value(&rows[0][1]);
    assert!(serialized.is_ok());
    if let Ok(val) = serialized {
        assert_eq!(val, json!({ "text": "!" }));
    }
}

#[test]
fn styled_rows_rejects_non_screen_or_malformed_grids() {
    assert_eq!(styled_rows(&json!({ "kind": "widget" })), None);
    assert_eq!(
        styled_rows(&json!({ "kind": "screen", "width": 0, "height": 1, "cells": [] })),
        None
    );
    assert_eq!(
        styled_rows(&json!({
            "kind": "screen",
            "width": 2,
            "height": 1,
            "cells": [make_cell("x", 0, 0, false)]
        })),
        None
    );
    assert_eq!(
        styled_rows(&json!({
            "kind": "screen",
            "width": 1,
            "height": 1,
            "cells": [{ "symbol": "x", "fg": 256, "bg": 0, "bold": false }]
        })),
        None
    );
}

#[test]
fn remote_key_codes_and_key_frames_match_terminal_sequences() {
    let expected = [
        (0, RemoteKey::Enter, b"\r".as_slice(), "0d"),
        (1, RemoteKey::Backspace, &[0x7f], "7f"),
        (2, RemoteKey::Tab, b"\t", "09"),
        (3, RemoteKey::Escape, &[0x1b], "1b"),
        (4, RemoteKey::ArrowUp, b"\x1b[A", "1b5b41"),
        (5, RemoteKey::ArrowDown, b"\x1b[B", "1b5b42"),
        (6, RemoteKey::ArrowRight, b"\x1b[C", "1b5b43"),
        (7, RemoteKey::ArrowLeft, b"\x1b[D", "1b5b44"),
    ];
    for (code, key, bytes, hex) in expected {
        assert_eq!(RemoteKey::from_code(code), Some(key));
        assert_eq!(key.bytes(), bytes);
        let frame = key_frame(key);
        assert!(frame.is_ok());
        if let Ok(val) = frame {
            assert_eq!(val["type"], "input");
            assert_eq!(val["data_hex"], hex);
        }
    }
    assert_eq!(RemoteKey::from_code(-1), None);
    assert_eq!(RemoteKey::from_code(8), None);
}

#[test]
fn text_resize_and_grid_for_surface_enforce_contract_bounds() {
    assert!(text_frame("").is_err());
    let max_text = "a".repeat(MAX_TEXT_BYTES);
    let ok_text = text_frame(&max_text);
    assert!(ok_text.is_ok());
    if let Ok(val) = ok_text {
        assert_eq!(val["type"], "paste");
        assert_eq!(val["text"], max_text);
    }
    let too_long = "a".repeat(MAX_TEXT_BYTES + 1);
    assert!(text_frame(&too_long).is_err());

    assert!(resize_frame(0, 24).is_err());
    assert!(resize_frame(80, 0).is_err());
    assert!(resize_frame(MAX_GRID_COLUMNS + 1, 24).is_err());
    assert!(resize_frame(80, MAX_GRID_ROWS + 1).is_err());
    let ok_resize = resize_frame(80, 24);
    assert!(ok_resize.is_ok());
    if let Ok(val) = ok_resize {
        assert_eq!(val, json!({ "type": "resize", "width": 80, "height": 24 }));
    }

    assert_eq!(grid_for_surface(800.0, 480.0, 10.0, 20.0), Some((80, 24)));
    assert_eq!(
        grid_for_surface(100_000.0, 100_000.0, 1.0, 1.0),
        Some((MAX_GRID_COLUMNS, MAX_GRID_ROWS))
    );
    assert_eq!(grid_for_surface(0.0, 480.0, 10.0, 20.0), None);
    assert_eq!(grid_for_surface(f32::NAN, 480.0, 10.0, 20.0), None);
}
