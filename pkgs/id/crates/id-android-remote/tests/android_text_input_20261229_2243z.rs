//! Contract tests for `id_android_remote::text_input` covering `RemoteKey`
//! JNI codes and terminal byte encoding, `text_frame` UTF-8 byte limits,
//! `resize_frame` grid bounds, and `grid_for_surface` clamping.
//!
//! Refs #29615.

use anyhow::Result;
use id_android_remote::text_input::{
    MAX_GRID_COLUMNS, MAX_GRID_ROWS, MAX_TEXT_BYTES, RemoteKey, grid_for_surface, key_frame,
    resize_frame, text_frame,
};
use serde_json::json;

#[test]
fn remote_key_codes_and_terminal_byte_frames_match_native_shell_contract() -> Result<()> {
    let expected = [
        (0, RemoteKey::Enter, b"\r".as_slice(), "0d"),
        (1, RemoteKey::Backspace, &[0x7f], "7f"),
        (2, RemoteKey::Tab, b"\t".as_slice(), "09"),
        (3, RemoteKey::Escape, &[0x1b], "1b"),
        (4, RemoteKey::ArrowUp, b"\x1b[A".as_slice(), "1b5b41"),
        (5, RemoteKey::ArrowDown, b"\x1b[B".as_slice(), "1b5b42"),
        (6, RemoteKey::ArrowRight, b"\x1b[C".as_slice(), "1b5b43"),
        (7, RemoteKey::ArrowLeft, b"\x1b[D".as_slice(), "1b5b44"),
    ];

    for (code, expected_key, expected_bytes, expected_hex) in expected {
        assert_eq!(RemoteKey::from_code(code), Some(expected_key));
        assert_eq!(expected_key.bytes(), expected_bytes);
        let frame = key_frame(expected_key)?;
        assert_eq!(frame, json!({ "type": "input", "data_hex": expected_hex }));
    }

    assert_eq!(RemoteKey::from_code(-1), None);
    assert_eq!(RemoteKey::from_code(8), None);
    assert_eq!(RemoteKey::from_code(i32::MAX), None);
    Ok(())
}

#[test]
fn text_frame_enforces_non_empty_and_utf8_byte_ceiling() -> Result<()> {
    assert!(text_frame("").is_err());

    let simple = text_frame("hello android")?;
    assert_eq!(simple, json!({ "type": "paste", "text": "hello android" }));

    // 4-byte UTF-8 emoji: 1024 chars = 4096 bytes (exact MAX_TEXT_BYTES).
    let exact = "\u{1F680}".repeat(MAX_TEXT_BYTES / 4);
    assert_eq!(exact.len(), MAX_TEXT_BYTES);
    let exact_frame = text_frame(&exact)?;
    assert_eq!(exact_frame["type"], json!("paste"));
    assert_eq!(exact_frame["text"], json!(exact));

    let over = format!("{exact}!");
    assert_eq!(over.len(), MAX_TEXT_BYTES + 1);
    assert!(text_frame(&over).is_err());
    Ok(())
}

#[test]
fn resize_frame_and_grid_for_surface_enforce_contract_bounds() -> Result<()> {
    let min_grid = resize_frame(1, 1)?;
    assert_eq!(
        min_grid,
        json!({ "type": "resize", "width": 1, "height": 1 })
    );

    let max_grid = resize_frame(MAX_GRID_COLUMNS, MAX_GRID_ROWS)?;
    assert_eq!(
        max_grid,
        json!({ "type": "resize", "width": MAX_GRID_COLUMNS, "height": MAX_GRID_ROWS })
    );

    for (cols, rows) in [
        (0, 1),
        (1, 0),
        (MAX_GRID_COLUMNS + 1, 1),
        (1, MAX_GRID_ROWS + 1),
    ] {
        assert!(resize_frame(cols, rows).is_err());
    }

    assert_eq!(grid_for_surface(900.0, 1200.0, 15.0, 30.0), Some((60, 40)));
    assert_eq!(grid_for_surface(8.0, 8.0, 32.0, 32.0), Some((1, 1)));
    assert_eq!(
        grid_for_surface(1e7, 1e7, 1.0, 1.0),
        Some((MAX_GRID_COLUMNS, MAX_GRID_ROWS))
    );

    for invalid in [0.0, -4.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(grid_for_surface(invalid, 500.0, 10.0, 20.0), None);
        assert_eq!(grid_for_surface(500.0, invalid, 10.0, 20.0), None);
        assert_eq!(grid_for_surface(500.0, 500.0, invalid, 20.0), None);
        assert_eq!(grid_for_surface(500.0, 500.0, 10.0, invalid), None);
    }
    Ok(())
}
