#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use id_android_remote::resume::{
    RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop,
};
use id_android_remote::text_input::{
    MAX_GRID_COLUMNS, MAX_GRID_ROWS, RemoteKey, grid_for_surface, key_frame, resize_frame,
    text_frame,
};

#[test]
fn resume_backoff_and_session_drop_classification() {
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
        let err = anyhow::Error::msg("underlying io").context(drop_kind);
        assert!(is_session_drop(&err), "{drop_kind:?} must classify as drop");
        assert!(!drop_kind.to_string().is_empty());
    }

    let refusal = anyhow::anyhow!("capability refused by host");
    assert!(!is_session_drop(&refusal));

    let exhausted = ResumeExhausted {
        attempts: 3,
        last_error: "timed out".to_owned(),
    };
    assert!(exhausted.to_string().contains("3 reconnect attempts"));
}

#[test]
fn remote_key_codes_and_resize_grid_bounds() {
    let expected = [
        (0, RemoteKey::Enter, b"\r".as_slice()),
        (1, RemoteKey::Backspace, &[0x7f]),
        (2, RemoteKey::Tab, b"\t"),
        (3, RemoteKey::Escape, &[0x1b]),
        (4, RemoteKey::ArrowUp, b"\x1b[A"),
        (5, RemoteKey::ArrowDown, b"\x1b[B"),
        (6, RemoteKey::ArrowRight, b"\x1b[C"),
        (7, RemoteKey::ArrowLeft, b"\x1b[D"),
    ];
    for (code, key, bytes) in expected {
        assert_eq!(RemoteKey::from_code(code), Some(key));
        assert_eq!(key.bytes(), bytes);
        let frame = key_frame(key).unwrap();
        assert_eq!(frame["type"], "input");
    }
    assert_eq!(RemoteKey::from_code(-1), None);
    assert_eq!(RemoteKey::from_code(8), None);

    assert!(text_frame("").is_err());
    assert!(resize_frame(0, 24).is_err());
    assert!(resize_frame(80, 0).is_err());
    assert!(resize_frame(MAX_GRID_COLUMNS + 1, 24).is_err());
    assert!(resize_frame(80, MAX_GRID_ROWS + 1).is_err());
    let ok_resize = resize_frame(MAX_GRID_COLUMNS, MAX_GRID_ROWS).unwrap();
    assert_eq!(ok_resize["type"], "resize");

    assert_eq!(grid_for_surface(0.0, 100.0, 10.0, 20.0), None);
    assert_eq!(grid_for_surface(f32::NAN, 100.0, 10.0, 20.0), None);
    assert_eq!(grid_for_surface(100.0, 200.0, 0.0, 20.0), None);
    assert_eq!(
        grid_for_surface(1_000_000.0, 1_000_000.0, 1.0, 1.0),
        Some((MAX_GRID_COLUMNS, MAX_GRID_ROWS))
    );
}
