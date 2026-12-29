//! Additive integration tests for `id_android_remote::text_input` UTF-8 paste
//! limits, terminal key frames, resize bounds, and surface-to-grid clamping (`#29615`).

use anyhow::{Result, bail};
use id_android_remote::check_client_frame;
use id_android_remote::text_input::{
    MAX_GRID_COLUMNS, MAX_GRID_ROWS, MAX_TEXT_BYTES, RemoteKey, grid_for_surface, key_frame,
    resize_frame, text_frame,
};

#[test]
fn paste_frame_enforces_multibyte_utf8_byte_budget() -> Result<()> {
    // 2-byte UTF-8 ('é'): 2048 chars = 4096 bytes (exact limit).
    let two_byte_exact = "\u{00e9}".repeat(MAX_TEXT_BYTES / 2);
    assert_eq!(two_byte_exact.len(), MAX_TEXT_BYTES);
    let f2 = text_frame(&two_byte_exact)?;
    assert_eq!(check_client_frame(&f2)?, "paste");

    // 3-byte UTF-8 ('€'): 1365 * 3 = 4095 bytes (within limit); +1 char = 4098 bytes (rejected).
    let three_byte_ok = "\u{20ac}".repeat(MAX_TEXT_BYTES / 3);
    assert_eq!(three_byte_ok.len(), 4095);
    let f3 = text_frame(&three_byte_ok)?;
    assert_eq!(check_client_frame(&f3)?, "paste");

    let three_byte_over = format!("{three_byte_ok}\u{20ac}");
    assert_eq!(three_byte_over.len(), 4098);
    if text_frame(&three_byte_over).is_ok() {
        bail!("expected 4098-byte UTF-8 paste to be rejected");
    }

    // 4-byte UTF-8 ('🎉'): 1024 * 4 = 4096 bytes (exact limit); +1 ASCII byte = 4097 (rejected).
    let four_byte_exact = "\u{1f389}".repeat(MAX_TEXT_BYTES / 4);
    assert_eq!(four_byte_exact.len(), MAX_TEXT_BYTES);
    let f4 = text_frame(&four_byte_exact)?;
    assert_eq!(check_client_frame(&f4)?, "paste");

    let four_byte_over = format!("{four_byte_exact}!");
    if text_frame(&four_byte_over).is_ok() {
        bail!("expected 4097-byte UTF-8 paste to be rejected");
    }

    Ok(())
}

#[test]
fn paste_frame_preserves_multiline_and_rejects_empty() -> Result<()> {
    let multiline = "line one\n\tindented line two\r\nline three";
    let frame = text_frame(multiline)?;
    assert_eq!(frame["type"], "paste");
    assert_eq!(frame["text"], multiline);
    assert_eq!(check_client_frame(&frame)?, "paste");

    if text_frame("").is_ok() {
        bail!("expected empty paste text to be rejected");
    }
    Ok(())
}

#[test]
fn remote_key_codes_round_trip_through_contract_input_frames() -> Result<()> {
    let table = [
        (0, RemoteKey::Enter, b"\r".as_slice(), "0d"),
        (1, RemoteKey::Backspace, &[0x7f][..], "7f"),
        (2, RemoteKey::Tab, b"\t".as_slice(), "09"),
        (3, RemoteKey::Escape, &[0x1b][..], "1b"),
        (4, RemoteKey::ArrowUp, b"\x1b[A".as_slice(), "1b5b41"),
        (5, RemoteKey::ArrowDown, b"\x1b[B".as_slice(), "1b5b42"),
        (6, RemoteKey::ArrowRight, b"\x1b[C".as_slice(), "1b5b43"),
        (7, RemoteKey::ArrowLeft, b"\x1b[D".as_slice(), "1b5b44"),
    ];

    for (code, expected_key, expected_bytes, expected_hex) in table {
        let Some(key) = RemoteKey::from_code(code) else {
            bail!("expected RemoteKey::from_code({code}) to succeed");
        };
        assert_eq!(key, expected_key);
        assert_eq!(key.bytes(), expected_bytes);

        let frame = key_frame(key)?;
        assert_eq!(frame["type"], "input");
        assert_eq!(frame["data_hex"], expected_hex);
        assert_eq!(check_client_frame(&frame)?, "input");
    }

    for out_of_range in [i32::MIN, -2, -1, 8, 9, 255, i32::MAX] {
        assert_eq!(RemoteKey::from_code(out_of_range), None);
    }
    Ok(())
}

#[test]
fn resize_frame_and_grid_for_surface_enforce_contract_bounds() -> Result<()> {
    // Minimum, typical phone portrait/landscape, and maximum contract dimensions.
    for (cols, rows) in [
        (1, 1),
        (48, 30),
        (120, 40),
        (MAX_GRID_COLUMNS, MAX_GRID_ROWS),
    ] {
        let frame = resize_frame(cols, rows)?;
        assert_eq!(frame["type"], "resize");
        assert_eq!(frame["width"].as_u64(), Some(u64::from(cols)));
        assert_eq!(frame["height"].as_u64(), Some(u64::from(rows)));
        assert_eq!(check_client_frame(&frame)?, "resize");
    }

    for (bad_cols, bad_rows) in [
        (0, 0),
        (0, 24),
        (80, 0),
        (MAX_GRID_COLUMNS + 1, 24),
        (80, MAX_GRID_ROWS + 1),
    ] {
        if resize_frame(bad_cols, bad_rows).is_ok() {
            bail!("expected invalid grid {bad_cols}x{bad_rows} to be rejected");
        }
    }

    // Surface measurement floors fractional cells and clamps to [1..=MAX].
    assert_eq!(grid_for_surface(1080.0, 2400.0, 20.0, 40.0), Some((54, 60)));
    assert_eq!(grid_for_surface(1079.9, 2399.9, 20.0, 40.0), Some((53, 59)));
    assert_eq!(grid_for_surface(0.5, 0.5, 16.0, 32.0), Some((1, 1)));
    assert_eq!(
        grid_for_surface(f32::MAX, f32::MAX, 1.0, 1.0),
        Some((MAX_GRID_COLUMNS, MAX_GRID_ROWS))
    );

    for bad in [0.0, -0.0, -10.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(grid_for_surface(bad, 800.0, 10.0, 20.0), None);
        assert_eq!(grid_for_surface(800.0, bad, 10.0, 20.0), None);
        assert_eq!(grid_for_surface(800.0, 800.0, bad, 20.0), None);
        assert_eq!(grid_for_surface(800.0, 800.0, 10.0, bad), None);
    }
    Ok(())
}
