#![allow(missing_docs)]

use anyhow::Result;
use id_android_remote::check_client_frame;
use id_android_remote::text_input::{
    MAX_GRID_COLUMNS, MAX_GRID_ROWS, MAX_TEXT_BYTES, RemoteKey, grid_for_surface, key_frame,
    resize_frame, text_frame,
};

#[test]
fn remote_key_code_mapping_and_terminal_bytes_are_exhaustive() {
    let cases = [
        (0, RemoteKey::Enter, b"\r".as_slice()),
        (1, RemoteKey::Backspace, &[0x7f][..]),
        (2, RemoteKey::Tab, b"\t".as_slice()),
        (3, RemoteKey::Escape, &[0x1b][..]),
        (4, RemoteKey::ArrowUp, b"\x1b[A".as_slice()),
        (5, RemoteKey::ArrowDown, b"\x1b[B".as_slice()),
        (6, RemoteKey::ArrowRight, b"\x1b[C".as_slice()),
        (7, RemoteKey::ArrowLeft, b"\x1b[D".as_slice()),
    ];

    for (code, expected_key, expected_bytes) in cases {
        assert_eq!(RemoteKey::from_code(code), Some(expected_key));
        assert_eq!(expected_key.bytes(), expected_bytes);
    }

    for unknown in [i32::MIN, -1, 8, 99, i32::MAX] {
        assert_eq!(RemoteKey::from_code(unknown), None);
    }
}

#[test]
fn text_frame_validates_utf8_byte_boundaries_and_contract() -> Result<()> {
    let sample = text_frame("hello world \u{2728}")?;
    assert_eq!(sample["type"], "paste");
    assert_eq!(sample["text"], "hello world \u{2728}");
    assert_eq!(check_client_frame(&sample)?, "paste");

    let exact_bound = "a".repeat(MAX_TEXT_BYTES);
    let exact_frame = text_frame(&exact_bound)?;
    assert_eq!(check_client_frame(&exact_frame)?, "paste");

    let over_bound = "a".repeat(MAX_TEXT_BYTES + 1);
    let err = match text_frame(&over_bound) {
        Ok(_) => anyhow::bail!("expected over-bound text to be rejected"),
        Err(err) => err,
    };
    assert!(err.to_string().contains("4097 bytes"));
    assert!(text_frame("").is_err());
    Ok(())
}

#[test]
fn key_frame_emits_contract_valid_lowercase_hex_input() -> Result<()> {
    let expected = [
        (RemoteKey::Enter, "0d"),
        (RemoteKey::Backspace, "7f"),
        (RemoteKey::Tab, "09"),
        (RemoteKey::Escape, "1b"),
        (RemoteKey::ArrowUp, "1b5b41"),
        (RemoteKey::ArrowDown, "1b5b42"),
        (RemoteKey::ArrowRight, "1b5b43"),
        (RemoteKey::ArrowLeft, "1b5b44"),
    ];

    for (key, hex) in expected {
        let frame = key_frame(key)?;
        assert_eq!(frame["type"], "input");
        assert_eq!(frame["data_hex"], hex);
        assert_eq!(check_client_frame(&frame)?, "input");
    }
    Ok(())
}

#[test]
fn resize_frame_enforces_inclusive_grid_bounds() -> Result<()> {
    for (cols, rows) in [(1, 1), (80, 24), (MAX_GRID_COLUMNS, MAX_GRID_ROWS)] {
        let frame = resize_frame(cols, rows)?;
        assert_eq!(frame["type"], "resize");
        assert_eq!(frame["width"].as_u64(), Some(u64::from(cols)));
        assert_eq!(frame["height"].as_u64(), Some(u64::from(rows)));
        assert_eq!(check_client_frame(&frame)?, "resize");
    }

    for (cols, rows) in [
        (0, 1),
        (1, 0),
        (0, 0),
        (MAX_GRID_COLUMNS + 1, 1),
        (1, MAX_GRID_ROWS + 1),
        (u16::MAX, u16::MAX),
    ] {
        assert!(resize_frame(cols, rows).is_err());
    }
    Ok(())
}

#[test]
fn grid_for_surface_clamps_and_rejects_non_positive_or_non_finite() {
    assert_eq!(grid_for_surface(1080.0, 1500.0, 22.5, 50.0), Some((48, 30)));
    assert_eq!(grid_for_surface(1079.9, 1499.9, 22.5, 50.0), Some((47, 29)));
    assert_eq!(grid_for_surface(5.0, 5.0, 20.0, 20.0), Some((1, 1)));
    assert_eq!(
        grid_for_surface(1_000_000.0, 1_000_000.0, 1.0, 1.0),
        Some((MAX_GRID_COLUMNS, MAX_GRID_ROWS))
    );

    for invalid in [0.0, -0.0, -5.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(grid_for_surface(invalid, 100.0, 10.0, 10.0), None);
        assert_eq!(grid_for_surface(100.0, invalid, 10.0, 10.0), None);
        assert_eq!(grid_for_surface(100.0, 100.0, invalid, 10.0), None);
        assert_eq!(grid_for_surface(100.0, 100.0, 10.0, invalid), None);
    }
}
