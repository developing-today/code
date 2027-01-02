//! Contract tests for `id_android_remote::text_input` (developing-today/code#29615).
//!
//! Verifies `text_frame` UTF-8 byte bounds, `RemoteKey` code/byte/hex parity
//! with native/TUI shells, `resize_frame` dimension validation, and
//! `grid_for_surface` flooring, clamping, and non-finite input guards.

use anyhow::Result;
use id_android_remote::check_client_frame;
use id_android_remote::text_input::{
    MAX_GRID_COLUMNS, MAX_GRID_ROWS, MAX_TEXT_BYTES, RemoteKey, grid_for_surface, key_frame,
    resize_frame, text_frame,
};

#[test]
fn text_frame_enforces_utf8_byte_bounds_and_contract_validity() -> Result<()> {
    let ascii = text_frame("hello roc")?;
    assert_eq!(check_client_frame(&ascii)?, "paste");
    assert_eq!(ascii["type"], "paste");
    assert_eq!(ascii["text"], "hello roc");

    // 4-byte UTF-8 character repeated to fill exact MAX_TEXT_BYTES (4096).
    let exact_utf8 = "\u{1f600}".repeat(MAX_TEXT_BYTES / 4);
    assert_eq!(exact_utf8.len(), MAX_TEXT_BYTES);
    let exact_frame = text_frame(&exact_utf8)?;
    assert_eq!(check_client_frame(&exact_frame)?, "paste");
    assert_eq!(exact_frame["text"], exact_utf8);

    assert!(text_frame("").is_err());
    let over = format!("{exact_utf8}a");
    assert_eq!(over.len(), MAX_TEXT_BYTES + 1);
    assert!(text_frame(&over).is_err());
    Ok(())
}

#[test]
fn remote_key_codes_bytes_and_input_frames_match_native_shell_parity() -> Result<()> {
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
        let key = RemoteKey::from_code(code)
            .ok_or_else(|| anyhow::anyhow!("missing RemoteKey for code {code}"))?;
        assert_eq!(key, expected_key);
        assert_eq!(key.bytes(), expected_bytes);

        let frame = key_frame(key)?;
        assert_eq!(check_client_frame(&frame)?, "input");
        assert_eq!(frame["type"], "input");
        assert_eq!(frame["data_hex"], expected_hex);
    }

    for invalid in [i32::MIN, -1, 8, 99, i32::MAX] {
        assert_eq!(RemoteKey::from_code(invalid), None);
    }
    Ok(())
}

#[test]
fn resize_frame_and_grid_for_surface_enforce_clamping_and_finite_inputs() -> Result<()> {
    let min_resize = resize_frame(1, 1)?;
    assert_eq!(check_client_frame(&min_resize)?, "resize");
    assert_eq!(min_resize["width"], 1);
    assert_eq!(min_resize["height"], 1);

    let max_resize = resize_frame(MAX_GRID_COLUMNS, MAX_GRID_ROWS)?;
    assert_eq!(check_client_frame(&max_resize)?, "resize");
    assert_eq!(max_resize["width"], MAX_GRID_COLUMNS);
    assert_eq!(max_resize["height"], MAX_GRID_ROWS);

    for (cols, rows) in [
        (0, 1),
        (1, 0),
        (0, 0),
        (MAX_GRID_COLUMNS + 1, 1),
        (1, MAX_GRID_ROWS + 1),
    ] {
        assert!(
            resize_frame(cols, rows).is_err(),
            "expected error for {cols}x{rows}"
        );
    }

    assert_eq!(grid_for_surface(1080.0, 1920.0, 18.0, 32.0), Some((60, 60)));
    assert_eq!(grid_for_surface(5.0, 5.0, 50.0, 50.0), Some((1, 1)));
    assert_eq!(
        grid_for_surface(1e9, 1e9, 1.0, 1.0),
        Some((MAX_GRID_COLUMNS, MAX_GRID_ROWS))
    );

    for bad in [0.0_f32, -0.5, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(grid_for_surface(bad, 100.0, 10.0, 10.0), None);
        assert_eq!(grid_for_surface(100.0, bad, 10.0, 10.0), None);
        assert_eq!(grid_for_surface(100.0, 100.0, bad, 10.0), None);
        assert_eq!(grid_for_surface(100.0, 100.0, 10.0, bad), None);
    }
    Ok(())
}
