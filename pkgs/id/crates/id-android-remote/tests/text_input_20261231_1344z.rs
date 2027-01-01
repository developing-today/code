//! Contract and cross-shell parity tests for `id_android_remote::text_input` (Refs #29615, Refs #1831).

use id_android_remote::check_client_frame;
use id_android_remote::text_input::{
    MAX_GRID_COLUMNS, MAX_GRID_ROWS, MAX_TEXT_BYTES, RemoteKey, grid_for_surface, key_frame,
    resize_frame, text_frame,
};

#[test]
fn remote_key_from_code_bytes_and_frames_cover_full_table() -> Result<(), String> {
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
        let Some(parsed) = RemoteKey::from_code(code) else {
            return Err(format!("expected valid RemoteKey for code {code}"));
        };
        assert_eq!(parsed, expected_key);
        assert_eq!(parsed.bytes(), expected_bytes);

        let frame = key_frame(parsed).map_err(|e| e.to_string())?;
        assert_eq!(frame["type"], "input");
        assert_eq!(frame["data_hex"], expected_hex);
        let kind = check_client_frame(&frame).map_err(|e| e.to_string())?;
        assert_eq!(kind, "input");
    }

    for invalid in [i32::MIN, -2, -1, 8, 9, 255, i32::MAX] {
        assert_eq!(RemoteKey::from_code(invalid), None);
    }
    Ok(())
}

#[test]
fn text_frame_enforces_utf8_byte_bounds_and_preserves_unicode() -> Result<(), String> {
    assert!(text_frame("").is_err());

    let multiline = "line 1\n\tline 2 — 日本語 🚀";
    let frame = text_frame(multiline).map_err(|e| e.to_string())?;
    assert_eq!(frame["type"], "paste");
    assert_eq!(frame["text"], multiline);
    assert_eq!(
        check_client_frame(&frame).map_err(|e| e.to_string())?,
        "paste"
    );

    // Exact 4096-byte boundary using 4-byte UTF-8 emoji.
    let exact_emoji = "🚀".repeat(MAX_TEXT_BYTES / 4);
    assert_eq!(exact_emoji.len(), MAX_TEXT_BYTES);
    let exact_frame = text_frame(&exact_emoji).map_err(|e| e.to_string())?;
    assert_eq!(exact_frame["text"], exact_emoji);

    // One byte over the limit must fail with the exact byte length reported.
    let over = format!("{exact_emoji}a");
    let err_msg = match text_frame(&over) {
        Ok(_) => return Err(String::from("expected over-limit text_frame to fail")),
        Err(err) => err.to_string(),
    };
    assert!(
        err_msg.contains("4097 bytes"),
        "unexpected error: {err_msg}"
    );
    Ok(())
}

#[test]
fn resize_frame_enforces_contract_grid_limits() -> Result<(), String> {
    for (cols, rows) in [(1, 1), (80, 24), (MAX_GRID_COLUMNS, MAX_GRID_ROWS)] {
        let frame = resize_frame(cols, rows).map_err(|e| e.to_string())?;
        assert_eq!(frame["type"], "resize");
        assert_eq!(frame["width"], u64::from(cols));
        assert_eq!(frame["height"], u64::from(rows));
        assert_eq!(
            check_client_frame(&frame).map_err(|e| e.to_string())?,
            "resize"
        );
    }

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
            "expected resize_frame({cols}, {rows}) to fail"
        );
    }
    Ok(())
}

#[test]
fn grid_for_surface_clamps_floors_and_feeds_valid_resize_frames() -> Result<(), String> {
    assert_eq!(grid_for_surface(1080.0, 1500.0, 22.5, 50.0), Some((48, 30)));
    assert_eq!(grid_for_surface(99.9, 59.9, 10.0, 10.0), Some((9, 5)));
    assert_eq!(grid_for_surface(0.5, 0.5, 10.0, 10.0), Some((1, 1)));
    assert_eq!(
        grid_for_surface(f32::MAX, f32::MAX, 1.0, 1.0),
        Some((MAX_GRID_COLUMNS, MAX_GRID_ROWS))
    );

    // Every valid layout result must be accepted verbatim by resize_frame.
    for dims in [
        (1080.0_f32, 1500.0_f32, 22.5_f32, 50.0_f32),
        (0.5, 0.5, 10.0, 10.0),
        (1e9, 1e9, 1.0, 1.0),
    ] {
        let Some((cols, rows)) = grid_for_surface(dims.0, dims.1, dims.2, dims.3) else {
            return Err(format!("expected Some grid for {dims:?}"));
        };
        let frame = resize_frame(cols, rows).map_err(|e| e.to_string())?;
        assert_eq!(frame["width"], u64::from(cols));
        assert_eq!(frame["height"], u64::from(rows));
    }

    // Any non-positive or non-finite parameter yields None.
    for bad in [
        0.0_f32,
        -0.0,
        -1.0,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
    ] {
        assert_eq!(grid_for_surface(bad, 100.0, 10.0, 10.0), None);
        assert_eq!(grid_for_surface(100.0, bad, 10.0, 10.0), None);
        assert_eq!(grid_for_surface(100.0, 100.0, bad, 10.0), None);
        assert_eq!(grid_for_surface(100.0, 100.0, 10.0, bad), None);
    }
    Ok(())
}
