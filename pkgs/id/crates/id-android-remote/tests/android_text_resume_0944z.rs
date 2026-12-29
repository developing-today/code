//! Android JNI text/key/resize frame bounds, surface-grid clamping, and
//! transport session-drop resume classification tests for `id-android-remote`
//! (Refs #1831, Refs #29664).

use std::error::Error;
use std::time::Duration;

use id_android_remote::resume::{
    RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop,
};
use id_android_remote::text_input::{
    MAX_GRID_COLUMNS, MAX_GRID_ROWS, MAX_TEXT_BYTES, RemoteKey, grid_for_surface, key_frame,
    resize_frame, text_frame,
};

#[test]
fn remote_key_codes_and_key_frames_match_native_bridge_contract() -> Result<(), Box<dyn Error>> {
    let expected = [
        (0, RemoteKey::Enter, b"\r".as_slice(), "0d"),
        (1, RemoteKey::Backspace, &[0x7f_u8][..], "7f"),
        (2, RemoteKey::Tab, b"\t".as_slice(), "09"),
        (3, RemoteKey::Escape, &[0x1b_u8][..], "1b"),
        (4, RemoteKey::ArrowUp, b"\x1b[A".as_slice(), "1b5b41"),
        (5, RemoteKey::ArrowDown, b"\x1b[B".as_slice(), "1b5b42"),
        (6, RemoteKey::ArrowRight, b"\x1b[C".as_slice(), "1b5b43"),
        (7, RemoteKey::ArrowLeft, b"\x1b[D".as_slice(), "1b5b44"),
    ];

    for (code, key, bytes, hex) in expected {
        assert_eq!(RemoteKey::from_code(code), Some(key));
        assert_eq!(key.bytes(), bytes);
        let frame = key_frame(key)?;
        assert_eq!(frame["type"], "input");
        assert_eq!(frame["data_hex"], hex);
    }

    assert_eq!(RemoteKey::from_code(-1), None);
    assert_eq!(RemoteKey::from_code(8), None);
    Ok(())
}

#[test]
fn text_and_resize_frames_enforce_bounds_and_surface_clamping() -> Result<(), Box<dyn Error>> {
    assert!(text_frame("").is_err());

    let at_limit = "a".repeat(MAX_TEXT_BYTES);
    let ok_frame = text_frame(&at_limit)?;
    assert_eq!(ok_frame["type"], "paste");
    assert_eq!(ok_frame["text"], at_limit);

    let over_limit = "a".repeat(MAX_TEXT_BYTES + 1);
    assert!(text_frame(&over_limit).is_err());

    let min_resize = resize_frame(1, 1)?;
    assert_eq!(min_resize["type"], "resize");
    assert_eq!(min_resize["width"], 1);
    assert_eq!(min_resize["height"], 1);

    let max_resize = resize_frame(MAX_GRID_COLUMNS, MAX_GRID_ROWS)?;
    assert_eq!(max_resize["width"], MAX_GRID_COLUMNS);
    assert_eq!(max_resize["height"], MAX_GRID_ROWS);

    assert!(resize_frame(0, 24).is_err());
    assert!(resize_frame(80, 0).is_err());
    assert!(resize_frame(MAX_GRID_COLUMNS + 1, 24).is_err());
    assert!(resize_frame(80, MAX_GRID_ROWS + 1).is_err());

    assert_eq!(grid_for_surface(1080.0, 2400.0, 18.0, 36.0), Some((60, 66)));
    assert_eq!(
        grid_for_surface(100_000.0, 100_000.0, 1.0, 1.0),
        Some((MAX_GRID_COLUMNS, MAX_GRID_ROWS))
    );
    assert_eq!(grid_for_surface(0.0, 100.0, 10.0, 20.0), None);
    assert_eq!(grid_for_surface(100.0, f32::NAN, 10.0, 20.0), None);
    assert_eq!(grid_for_surface(100.0, 100.0, f32::INFINITY, 20.0), None);
    Ok(())
}

#[test]
fn session_drop_classification_and_backoff_schedule_are_stable() {
    assert_eq!(
        RESUME_BACKOFF,
        [
            Duration::from_millis(500),
            Duration::from_millis(1_000),
            Duration::from_millis(2_000),
        ]
    );

    for drop_kind in [
        SessionDropped::Receive,
        SessionDropped::Closed,
        SessionDropped::Send,
        SessionDropped::Patch,
    ] {
        let err = anyhow::Error::msg(drop_kind);
        assert!(is_session_drop(&err));
        assert!(!format!("{drop_kind}").is_empty());
    }

    let refusal = anyhow::anyhow!("unauthorized token");
    assert!(!is_session_drop(&refusal));

    let exhausted = ResumeExhausted {
        attempts: RESUME_BACKOFF.len(),
        last_error: "relay timeout".to_owned(),
    };
    let rendered = format!("{exhausted}");
    assert!(rendered.contains("3 reconnect attempts failed"));
    assert!(rendered.contains("relay timeout"));
}
