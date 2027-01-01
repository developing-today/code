//! Integration tests for `id_android_remote::text_input` (Refs #29615).

use anyhow::Result;
use id_android_remote::text_input::{
    MAX_GRID_COLUMNS, MAX_GRID_ROWS, MAX_TEXT_BYTES, RemoteKey, grid_for_surface, key_frame,
    resize_frame, text_frame,
};
use serde_json::json;

#[test]
fn remote_key_codes_bytes_and_input_frames_match_contract() -> Result<()> {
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
        assert_eq!(RemoteKey::from_code(code), Some(expected_key));
        assert_eq!(expected_key.bytes(), expected_bytes);
        let frame = key_frame(expected_key)?;
        assert_eq!(frame, json!({ "type": "input", "data_hex": expected_hex }));
    }

    assert_eq!(RemoteKey::from_code(-1), None);
    assert_eq!(RemoteKey::from_code(8), None);
    assert_eq!(RemoteKey::from_code(i32::MAX), None);
    Ok(())
}

#[test]
fn text_frame_enforces_non_empty_and_utf8_byte_limit() -> Result<()> {
    assert!(text_frame("").is_err());

    let short = text_frame("hello world")?;
    assert_eq!(short, json!({ "type": "paste", "text": "hello world" }));

    let exact = "a".repeat(MAX_TEXT_BYTES);
    let exact_frame = text_frame(&exact)?;
    assert_eq!(exact_frame["type"], "paste");
    assert_eq!(exact_frame["text"].as_str(), Some(exact.as_str()));

    let too_long = "a".repeat(MAX_TEXT_BYTES + 1);
    assert!(text_frame(&too_long).is_err());
    Ok(())
}

#[test]
fn resize_frame_and_grid_for_surface_enforce_contract_bounds() -> Result<()> {
    assert_eq!(
        resize_frame(1, 1)?,
        json!({ "type": "resize", "width": 1, "height": 1 })
    );
    assert_eq!(
        resize_frame(MAX_GRID_COLUMNS, MAX_GRID_ROWS)?,
        json!({ "type": "resize", "width": MAX_GRID_COLUMNS, "height": MAX_GRID_ROWS })
    );

    assert!(resize_frame(0, 24).is_err());
    assert!(resize_frame(80, 0).is_err());
    assert!(resize_frame(MAX_GRID_COLUMNS + 1, 24).is_err());
    assert!(resize_frame(80, MAX_GRID_ROWS + 1).is_err());

    // Normal surface floors pixel ratios cleanly.
    assert_eq!(
        grid_for_surface(1080.0, 2400.0, 12.0, 24.0),
        Some((90, 100))
    );
    // Sub-cell surface clamps up to 1x1.
    assert_eq!(grid_for_surface(5.0, 5.0, 12.0, 24.0), Some((1, 1)));
    // Huge surface clamps down to contract maxima.
    assert_eq!(
        grid_for_surface(100_000.0, 100_000.0, 1.0, 1.0),
        Some((MAX_GRID_COLUMNS, MAX_GRID_ROWS))
    );

    // Non-positive or non-finite dimensions return None before layout.
    assert_eq!(grid_for_surface(0.0, 100.0, 10.0, 20.0), None);
    assert_eq!(grid_for_surface(100.0, -1.0, 10.0, 20.0), None);
    assert_eq!(grid_for_surface(100.0, 100.0, 0.0, 20.0), None);
    assert_eq!(grid_for_surface(f32::NAN, 100.0, 10.0, 20.0), None);
    assert_eq!(grid_for_surface(100.0, f32::INFINITY, 10.0, 20.0), None);
    Ok(())
}
