//! Contract tests for `id_android_remote::text_input` (#29615).

use id_android_remote::text_input::{
    MAX_GRID_COLUMNS, MAX_GRID_ROWS, MAX_TEXT_BYTES, RemoteKey, grid_for_surface, key_frame,
    resize_frame, text_frame,
};
use serde_json::json;

#[test]
fn remote_key_codes_and_key_frame_hex_match_native_shell_bytes() {
    let expected = [
        (0, RemoteKey::Enter, b"\r".as_slice(), "0d"),
        (1, RemoteKey::Backspace, &[0x7f][..], "7f"),
        (2, RemoteKey::Tab, b"\t".as_slice(), "09"),
        (3, RemoteKey::Escape, &[0x1b][..], "1b"),
        (4, RemoteKey::ArrowUp, b"\x1b[A".as_slice(), "1b5b41"),
        (5, RemoteKey::ArrowDown, b"\x1b[B".as_slice(), "1b5b42"),
        (6, RemoteKey::ArrowRight, b"\x1b[C".as_slice(), "1b5b43"),
        (7, RemoteKey::ArrowLeft, b"\x1b[D".as_slice(), "1b5b44"),
    ];

    for (code, key, bytes, hex) in expected {
        assert_eq!(RemoteKey::from_code(code), Some(key));
        assert_eq!(key.bytes(), bytes);
        let built = key_frame(key);
        assert!(built.is_ok());
        if let Ok(frame) = built {
            assert_eq!(frame, json!({ "type": "input", "data_hex": hex }));
        }
    }

    for invalid_code in [-1, 8, i32::MIN, i32::MAX] {
        assert_eq!(RemoteKey::from_code(invalid_code), None);
    }
}

#[test]
fn text_frame_enforces_non_empty_and_exact_utf8_byte_bound() {
    assert!(text_frame("").is_err());

    let ascii = text_frame("open door");
    assert!(ascii.is_ok());
    if let Ok(frame) = ascii {
        assert_eq!(frame, json!({ "type": "paste", "text": "open door" }));
    }

    // Exact 4096-byte UTF-8 boundary (2-byte 'é' repeated 2048 times).
    let at_limit = "é".repeat(MAX_TEXT_BYTES / 2);
    assert_eq!(at_limit.len(), MAX_TEXT_BYTES);
    assert!(text_frame(&at_limit).is_ok());

    let over_limit = format!("{at_limit}!");
    assert_eq!(over_limit.len(), MAX_TEXT_BYTES + 1);
    let err = text_frame(&over_limit);
    assert!(err.is_err());
    if let Err(e) = err {
        assert!(e.to_string().contains("4097 bytes"));
    }
}

#[test]
fn resize_frame_enforces_grid_bounds() {
    let min_grid = resize_frame(1, 1);
    assert!(min_grid.is_ok());
    if let Ok(frame) = min_grid {
        assert_eq!(frame, json!({ "type": "resize", "width": 1, "height": 1 }));
    }

    let max_grid = resize_frame(MAX_GRID_COLUMNS, MAX_GRID_ROWS);
    assert!(max_grid.is_ok());
    if let Ok(frame) = max_grid {
        assert_eq!(
            frame,
            json!({
                "type": "resize",
                "width": MAX_GRID_COLUMNS,
                "height": MAX_GRID_ROWS
            })
        );
    }

    for (cols, rows) in [
        (0, 1),
        (1, 0),
        (0, 0),
        (MAX_GRID_COLUMNS + 1, 1),
        (1, MAX_GRID_ROWS + 1),
        (u16::MAX, u16::MAX),
    ] {
        assert!(resize_frame(cols, rows).is_err(), "{cols}x{rows}");
    }
}

#[test]
fn grid_for_surface_floors_clamps_and_rejects_non_positive_or_non_finite() {
    assert_eq!(grid_for_surface(1080.0, 1920.0, 22.5, 48.0), Some((48, 40)));
    assert_eq!(grid_for_surface(5.0, 5.0, 20.0, 20.0), Some((1, 1)));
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
}
