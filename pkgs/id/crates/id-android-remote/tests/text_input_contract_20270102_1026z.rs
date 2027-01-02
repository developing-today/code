//! Contract tests for `id_android_remote::text_input` (Refs #29615).

use anyhow::Result;
use id_android_remote::check_client_frame;
use id_android_remote::text_input::{
    MAX_GRID_COLUMNS, MAX_GRID_ROWS, MAX_TEXT_BYTES, RemoteKey, grid_for_surface, key_frame,
    resize_frame, text_frame,
};
use serde_json::json;

#[test]
fn text_frame_enforces_non_empty_and_utf8_byte_bounds() -> Result<()> {
    let basic = text_frame("hello world")?;
    assert_eq!(basic, json!({"type": "paste", "text": "hello world"}));
    assert_eq!(check_client_frame(&basic)?, "paste");

    // Exact MAX_TEXT_BYTES with 4-byte UTF-8 characters.
    let exact_utf8 = "\u{1F600}".repeat(MAX_TEXT_BYTES / 4);
    assert_eq!(exact_utf8.len(), MAX_TEXT_BYTES);
    let exact_frame = text_frame(&exact_utf8)?;
    assert_eq!(check_client_frame(&exact_frame)?, "paste");

    assert!(text_frame("").is_err());
    assert!(text_frame(&format!("{exact_utf8}a")).is_err());
    Ok(())
}

#[test]
fn remote_key_codes_bytes_and_frames_match_terminal_contract() -> Result<()> {
    let table: [(i32, RemoteKey, &[u8], &str); 8] = [
        (0, RemoteKey::Enter, b"\r", "0d"),
        (1, RemoteKey::Backspace, &[0x7f], "7f"),
        (2, RemoteKey::Tab, b"\t", "09"),
        (3, RemoteKey::Escape, &[0x1b], "1b"),
        (4, RemoteKey::ArrowUp, b"\x1b[A", "1b5b41"),
        (5, RemoteKey::ArrowDown, b"\x1b[B", "1b5b42"),
        (6, RemoteKey::ArrowRight, b"\x1b[C", "1b5b43"),
        (7, RemoteKey::ArrowLeft, b"\x1b[D", "1b5b44"),
    ];

    for (code, expected_key, expected_bytes, expected_hex) in table {
        let key = RemoteKey::from_code(code)
            .ok_or_else(|| anyhow::anyhow!("expected key for code {code}"))?;
        assert_eq!(key, expected_key);
        assert_eq!(key.bytes(), expected_bytes);
        let frame = key_frame(key)?;
        assert_eq!(frame, json!({"type": "input", "data_hex": expected_hex}));
        assert_eq!(check_client_frame(&frame)?, "input");
    }

    for invalid_code in [i32::MIN, -1, 8, 99, i32::MAX] {
        assert_eq!(RemoteKey::from_code(invalid_code), None);
    }
    Ok(())
}

#[test]
fn resize_frame_validates_inclusive_grid_bounds() -> Result<()> {
    let min_grid = resize_frame(1, 1)?;
    assert_eq!(min_grid, json!({"type": "resize", "width": 1, "height": 1}));
    assert_eq!(check_client_frame(&min_grid)?, "resize");

    let max_grid = resize_frame(MAX_GRID_COLUMNS, MAX_GRID_ROWS)?;
    assert_eq!(
        max_grid,
        json!({"type": "resize", "width": MAX_GRID_COLUMNS, "height": MAX_GRID_ROWS})
    );
    assert_eq!(check_client_frame(&max_grid)?, "resize");

    for (cols, rows) in [
        (0, 0),
        (0, 1),
        (1, 0),
        (MAX_GRID_COLUMNS + 1, 1),
        (1, MAX_GRID_ROWS + 1),
        (u16::MAX, u16::MAX),
    ] {
        assert!(
            resize_frame(cols, rows).is_err(),
            "expected Err for {cols}x{rows}"
        );
    }
    Ok(())
}

#[test]
fn grid_for_surface_floors_clamps_and_rejects_non_positive_or_non_finite() {
    // Exact division and floor behavior.
    assert_eq!(grid_for_surface(1080.0, 1500.0, 22.5, 50.0), Some((48, 30)));
    assert_eq!(grid_for_surface(99.9, 59.9, 10.0, 20.0), Some((9, 2)));

    // Sub-cell surface still clamps to 1x1.
    assert_eq!(grid_for_surface(5.0, 5.0, 20.0, 30.0), Some((1, 1)));

    // Oversized surface clamps to contract maximums.
    assert_eq!(
        grid_for_surface(1e9, 1e9, 1.0, 1.0),
        Some((MAX_GRID_COLUMNS, MAX_GRID_ROWS))
    );

    // Zero, negative, NaN, and infinite dimensions yield None.
    for bad in [0.0, -0.0, -10.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(grid_for_surface(bad, 100.0, 10.0, 10.0), None);
        assert_eq!(grid_for_surface(100.0, bad, 10.0, 10.0), None);
        assert_eq!(grid_for_surface(100.0, 100.0, bad, 10.0), None);
        assert_eq!(grid_for_surface(100.0, 100.0, 10.0, bad), None);
    }
}
