//! Integration contract tests for `id_android_remote::text_input`.
//!
//! Refs #29615

use id_android_remote::text_input::{
    MAX_GRID_COLUMNS, MAX_GRID_ROWS, MAX_TEXT_BYTES, RemoteKey, grid_for_surface, key_frame,
    resize_frame, text_frame,
};
use serde_json::json;

#[test]
fn remote_key_from_code_maps_exact_range() {
    let expected = [
        (0, RemoteKey::Enter, b"\r".as_slice()),
        (1, RemoteKey::Backspace, &[0x7f]),
        (2, RemoteKey::Tab, b"\t".as_slice()),
        (3, RemoteKey::Escape, &[0x1b]),
        (4, RemoteKey::ArrowUp, b"\x1b[A".as_slice()),
        (5, RemoteKey::ArrowDown, b"\x1b[B".as_slice()),
        (6, RemoteKey::ArrowRight, b"\x1b[C".as_slice()),
        (7, RemoteKey::ArrowLeft, b"\x1b[D".as_slice()),
    ];
    for (code, key, bytes) in expected {
        assert_eq!(RemoteKey::from_code(code), Some(key));
        assert_eq!(key.bytes(), bytes);
    }
    assert_eq!(RemoteKey::from_code(-1), None);
    assert_eq!(RemoteKey::from_code(8), None);
    assert_eq!(RemoteKey::from_code(i32::MAX), None);
}

#[test]
fn text_frame_enforces_empty_and_utf8_byte_bounds() {
    assert!(text_frame("").is_err());

    let ok_exact = "a".repeat(MAX_TEXT_BYTES);
    let frame = text_frame(&ok_exact);
    assert!(frame.is_ok());
    if let Ok(value) = frame {
        assert_eq!(value, json!({ "type": "paste", "text": ok_exact }));
    }

    let too_long = "a".repeat(MAX_TEXT_BYTES + 1);
    assert!(text_frame(&too_long).is_err());

    // Multi-byte UTF-8 counts bytes, not scalar values.
    let multibyte_too_long = "\u{00e9}".repeat((MAX_TEXT_BYTES / 2) + 1);
    assert!(text_frame(&multibyte_too_long).is_err());
}

#[test]
fn key_frame_encodes_lowercase_hex_bytes() {
    let cases = [
        (RemoteKey::Enter, "0d"),
        (RemoteKey::Backspace, "7f"),
        (RemoteKey::Tab, "09"),
        (RemoteKey::Escape, "1b"),
        (RemoteKey::ArrowUp, "1b5b41"),
        (RemoteKey::ArrowDown, "1b5b42"),
        (RemoteKey::ArrowRight, "1b5b43"),
        (RemoteKey::ArrowLeft, "1b5b44"),
    ];
    for (key, expected_hex) in cases {
        let frame = key_frame(key);
        assert!(frame.is_ok());
        if let Ok(value) = frame {
            assert_eq!(value, json!({ "type": "input", "data_hex": expected_hex }));
        }
    }
}

#[test]
fn resize_frame_enforces_grid_bounds() {
    assert!(resize_frame(0, 1).is_err());
    assert!(resize_frame(1, 0).is_err());
    assert!(resize_frame(MAX_GRID_COLUMNS + 1, 24).is_err());
    assert!(resize_frame(80, MAX_GRID_ROWS + 1).is_err());

    let min_frame = resize_frame(1, 1);
    assert!(min_frame.is_ok());
    if let Ok(value) = min_frame {
        assert_eq!(value, json!({ "type": "resize", "width": 1, "height": 1 }));
    }

    let max_frame = resize_frame(MAX_GRID_COLUMNS, MAX_GRID_ROWS);
    assert!(max_frame.is_ok());
    if let Ok(value) = max_frame {
        assert_eq!(
            value,
            json!({ "type": "resize", "width": MAX_GRID_COLUMNS, "height": MAX_GRID_ROWS })
        );
    }
}

#[test]
fn grid_for_surface_clamps_and_rejects_invalid_dimensions() {
    assert_eq!(grid_for_surface(0.0, 100.0, 10.0, 20.0), None);
    assert_eq!(grid_for_surface(100.0, -1.0, 10.0, 20.0), None);
    assert_eq!(grid_for_surface(100.0, 100.0, 0.0, 20.0), None);
    assert_eq!(grid_for_surface(f32::NAN, 100.0, 10.0, 20.0), None);
    assert_eq!(grid_for_surface(100.0, f32::INFINITY, 10.0, 20.0), None);

    // Floors fractional cells and clamps minimum to 1x1.
    assert_eq!(grid_for_surface(5.0, 7.0, 10.0, 20.0), Some((1, 1)));
    assert_eq!(grid_for_surface(89.9, 499.9, 10.0, 20.0), Some((8, 24)));

    // Clamps maximum to contract bounds.
    assert_eq!(
        grid_for_surface(100_000.0, 100_000.0, 1.0, 1.0),
        Some((MAX_GRID_COLUMNS, MAX_GRID_ROWS))
    );
}
