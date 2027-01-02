//! Contract tests for `id_android_remote::text_input` bounds, keys, and grid mapping.
//!
//! Refs #29615.

use id_android_remote::text_input::{
    MAX_GRID_COLUMNS, MAX_GRID_ROWS, MAX_TEXT_BYTES, RemoteKey, grid_for_surface, key_frame,
    resize_frame, text_frame,
};

#[test]
fn constants_and_remote_key_codes_are_stable() {
    assert_eq!(MAX_TEXT_BYTES, 4096);
    assert_eq!(MAX_GRID_COLUMNS, 500);
    assert_eq!(MAX_GRID_ROWS, 200);

    let cases = [
        (0, RemoteKey::Enter, b"\r".as_slice(), "0d"),
        (1, RemoteKey::Backspace, &[0x7f], "7f"),
        (2, RemoteKey::Tab, b"\t".as_slice(), "09"),
        (3, RemoteKey::Escape, &[0x1b], "1b"),
        (4, RemoteKey::ArrowUp, b"\x1b[A".as_slice(), "1b5b41"),
        (5, RemoteKey::ArrowDown, b"\x1b[B".as_slice(), "1b5b42"),
        (6, RemoteKey::ArrowRight, b"\x1b[C".as_slice(), "1b5b43"),
        (7, RemoteKey::ArrowLeft, b"\x1b[D".as_slice(), "1b5b44"),
    ];
    for (code, expected_key, expected_bytes, expected_hex) in cases {
        assert_eq!(RemoteKey::from_code(code), Some(expected_key));
        assert_eq!(expected_key.bytes(), expected_bytes);
        let frame = key_frame(expected_key).ok();
        assert_eq!(
            frame
                .as_ref()
                .and_then(|f| f.get("type"))
                .and_then(|v| v.as_str()),
            Some("input")
        );
        assert_eq!(
            frame
                .as_ref()
                .and_then(|f| f.get("data_hex"))
                .and_then(|v| v.as_str()),
            Some(expected_hex)
        );
    }
    assert_eq!(RemoteKey::from_code(-1), None);
    assert_eq!(RemoteKey::from_code(8), None);
}

#[test]
fn text_and_resize_frames_enforce_contract_bounds() {
    assert!(text_frame("").is_err());
    let at_max = "x".repeat(MAX_TEXT_BYTES);
    assert!(text_frame(&at_max).is_ok());
    let over_max = "x".repeat(MAX_TEXT_BYTES + 1);
    assert!(text_frame(&over_max).is_err());

    assert!(resize_frame(1, 1).is_ok());
    assert!(resize_frame(MAX_GRID_COLUMNS, MAX_GRID_ROWS).is_ok());
    assert!(resize_frame(0, 10).is_err());
    assert!(resize_frame(10, 0).is_err());
    assert!(resize_frame(MAX_GRID_COLUMNS + 1, 10).is_err());
    assert!(resize_frame(10, MAX_GRID_ROWS + 1).is_err());
}

#[test]
fn grid_for_surface_clamps_and_rejects_non_positive_or_non_finite() {
    assert_eq!(grid_for_surface(1080.0, 1500.0, 22.5, 50.0), Some((48, 30)));
    assert_eq!(grid_for_surface(8.0, 8.0, 16.0, 16.0), Some((1, 1)));
    assert_eq!(
        grid_for_surface(1e9, 1e9, 1.0, 1.0),
        Some((MAX_GRID_COLUMNS, MAX_GRID_ROWS))
    );
    for invalid in [0.0, -5.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(grid_for_surface(invalid, 100.0, 10.0, 10.0), None);
        assert_eq!(grid_for_surface(100.0, 100.0, invalid, 10.0), None);
    }
}
