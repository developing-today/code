#![forbid(unsafe_code)]
//! Integration contract tests for `id_android_remote::text_input` (#29615).
//!
//! Refs #29615

use id_android_remote::check_client_frame;
use id_android_remote::text_input::{
    MAX_GRID_COLUMNS, MAX_GRID_ROWS, MAX_TEXT_BYTES, RemoteKey, grid_for_surface, key_frame,
    resize_frame, text_frame,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn text_frame_validates_utf8_and_max_byte_boundary() -> TestResult {
    assert_eq!(MAX_TEXT_BYTES, 4096);

    let hello = text_frame("hello world 🌍")?;
    assert_eq!(hello["type"], "paste");
    assert_eq!(hello["text"], "hello world 🌍");
    assert_eq!(check_client_frame(&hello)?, "paste");

    let ascii_bound = "a".repeat(MAX_TEXT_BYTES);
    assert_eq!(ascii_bound.len(), MAX_TEXT_BYTES);
    assert!(text_frame(&ascii_bound).is_ok());

    let multibyte_bound = "é".repeat(MAX_TEXT_BYTES / 2);
    assert_eq!(multibyte_bound.len(), MAX_TEXT_BYTES);
    assert!(text_frame(&multibyte_bound).is_ok());

    assert!(text_frame("").is_err());
    let over_bound = format!("{ascii_bound}!");
    assert!(text_frame(&over_bound).is_err());
    Ok(())
}

#[test]
fn remote_key_codes_and_key_frames_match_terminal_bytes() -> TestResult {
    let cases = [
        (0, RemoteKey::Enter, b"\r".as_slice(), "0d"),
        (1, RemoteKey::Backspace, &[0x7f][..], "7f"),
        (2, RemoteKey::Tab, b"\t".as_slice(), "09"),
        (3, RemoteKey::Escape, &[0x1b][..], "1b"),
        (4, RemoteKey::ArrowUp, b"\x1b[A".as_slice(), "1b5b41"),
        (5, RemoteKey::ArrowDown, b"\x1b[B".as_slice(), "1b5b42"),
        (6, RemoteKey::ArrowRight, b"\x1b[C".as_slice(), "1b5b43"),
        (7, RemoteKey::ArrowLeft, b"\x1b[D".as_slice(), "1b5b44"),
    ];

    for (code, expected_key, expected_bytes, expected_hex) in cases {
        let decoded = RemoteKey::from_code(code);
        assert_eq!(decoded, Some(expected_key));
        assert_eq!(expected_key.bytes(), expected_bytes);

        let frame = key_frame(expected_key)?;
        assert_eq!(frame["type"], "input");
        assert_eq!(frame["data_hex"], expected_hex);
        assert_eq!(check_client_frame(&frame)?, "input");
    }

    for invalid in [-1, 8, 99, i32::MIN, i32::MAX] {
        assert_eq!(RemoteKey::from_code(invalid), None);
    }
    Ok(())
}

#[test]
fn resize_frame_enforces_contract_grid_limits() -> TestResult {
    assert_eq!(MAX_GRID_COLUMNS, 500);
    assert_eq!(MAX_GRID_ROWS, 200);

    for (cols, rows) in [(1, 1), (80, 24), (MAX_GRID_COLUMNS, MAX_GRID_ROWS)] {
        let frame = resize_frame(cols, rows)?;
        assert_eq!(frame["type"], "resize");
        assert_eq!(frame["width"].as_u64(), Some(u64::from(cols)));
        assert_eq!(frame["height"].as_u64(), Some(u64::from(rows)));
        assert_eq!(check_client_frame(&frame)?, "resize");
    }

    for (cols, rows) in [
        (0, 0),
        (0, 24),
        (80, 0),
        (MAX_GRID_COLUMNS + 1, 24),
        (80, MAX_GRID_ROWS + 1),
    ] {
        assert!(resize_frame(cols, rows).is_err());
    }
    Ok(())
}

#[test]
fn grid_for_surface_clamps_valid_layouts_and_rejects_unmeasured_values() {
    assert_eq!(grid_for_surface(1080.0, 1500.0, 22.5, 50.0), Some((48, 30)));
    assert_eq!(grid_for_surface(100.0, 100.0, 30.0, 30.0), Some((3, 3)));
    assert_eq!(grid_for_surface(8.0, 8.0, 24.0, 24.0), Some((1, 1)));
    assert_eq!(
        grid_for_surface(1e9, 1e9, 1.0, 1.0),
        Some((MAX_GRID_COLUMNS, MAX_GRID_ROWS))
    );

    for bad in [0.0, -0.5, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(grid_for_surface(bad, 100.0, 10.0, 10.0), None);
        assert_eq!(grid_for_surface(100.0, bad, 10.0, 10.0), None);
        assert_eq!(grid_for_surface(100.0, 100.0, bad, 10.0), None);
        assert_eq!(grid_for_surface(100.0, 100.0, 10.0, bad), None);
    }
}
