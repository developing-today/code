//! Integration tests for Android remote-drive text, key, and grid frames (Refs #29615).

use std::error::Error;

use id_android_remote::text_input::{
    MAX_GRID_COLUMNS, MAX_GRID_ROWS, MAX_TEXT_BYTES, RemoteKey, grid_for_surface, key_frame,
    resize_frame, text_frame,
};

#[test]
fn text_frame_respects_utf8_byte_bound_and_rejects_empty_and_overflow() -> Result<(), Box<dyn Error>>
{
    let frame = text_frame("look north")?;
    assert_eq!(frame["type"], "paste");
    assert_eq!(frame["text"], "look north");

    let at_bound = "é".repeat(MAX_TEXT_BYTES / 2);
    assert_eq!(at_bound.len(), MAX_TEXT_BYTES);
    let max_frame = text_frame(&at_bound)?;
    assert_eq!(max_frame["type"], "paste");
    assert_eq!(max_frame["text"], at_bound);

    assert!(text_frame("").is_err());

    let overflow = format!("{at_bound}x");
    assert_eq!(overflow.len(), MAX_TEXT_BYTES + 1);
    let err = match text_frame(&overflow) {
        Ok(_) => return Err("expected overflow text_frame to fail".into()),
        Err(err) => err.to_string(),
    };
    assert!(err.contains("4097 bytes"), "unexpected error: {err}");
    Ok(())
}

#[test]
fn remote_key_codes_round_trip_to_terminal_hex_frames() -> Result<(), Box<dyn Error>> {
    let cases = [
        (0, RemoteKey::Enter, "0d"),
        (1, RemoteKey::Backspace, "7f"),
        (2, RemoteKey::Tab, "09"),
        (3, RemoteKey::Escape, "1b"),
        (4, RemoteKey::ArrowUp, "1b5b41"),
        (5, RemoteKey::ArrowDown, "1b5b42"),
        (6, RemoteKey::ArrowRight, "1b5b43"),
        (7, RemoteKey::ArrowLeft, "1b5b44"),
    ];

    for (code, expected_key, expected_hex) in cases {
        let Some(key) = RemoteKey::from_code(code) else {
            return Err(format!("missing RemoteKey for code {code}").into());
        };
        assert_eq!(key, expected_key);
        let frame = key_frame(key)?;
        assert_eq!(frame["type"], "input");
        assert_eq!(frame["data_hex"], expected_hex);
    }

    assert!(RemoteKey::from_code(-1).is_none());
    assert!(RemoteKey::from_code(8).is_none());
    Ok(())
}

#[test]
fn resize_frame_and_grid_for_surface_enforce_contract_bounds() -> Result<(), Box<dyn Error>> {
    let min_frame = resize_frame(1, 1)?;
    assert_eq!(min_frame["type"], "resize");
    assert_eq!(min_frame["width"], 1);
    assert_eq!(min_frame["height"], 1);

    let max_frame = resize_frame(MAX_GRID_COLUMNS, MAX_GRID_ROWS)?;
    assert_eq!(max_frame["width"], MAX_GRID_COLUMNS);
    assert_eq!(max_frame["height"], MAX_GRID_ROWS);

    assert!(resize_frame(0, 24).is_err());
    assert!(resize_frame(80, 0).is_err());
    assert!(resize_frame(MAX_GRID_COLUMNS + 1, 24).is_err());
    assert!(resize_frame(80, MAX_GRID_ROWS + 1).is_err());

    assert_eq!(grid_for_surface(800.0, 480.0, 10.0, 20.0), Some((80, 24)));
    assert_eq!(grid_for_surface(2.0, 3.0, 10.0, 20.0), Some((1, 1)));
    assert_eq!(
        grid_for_surface(1_000_000.0, 1_000_000.0, 1.0, 1.0),
        Some((MAX_GRID_COLUMNS, MAX_GRID_ROWS))
    );
    assert_eq!(grid_for_surface(0.0, 480.0, 10.0, 20.0), None);
    assert_eq!(grid_for_surface(800.0, -1.0, 10.0, 20.0), None);
    assert_eq!(grid_for_surface(f32::NAN, 480.0, 10.0, 20.0), None);
    assert_eq!(grid_for_surface(800.0, f32::INFINITY, 10.0, 20.0), None);
    Ok(())
}
