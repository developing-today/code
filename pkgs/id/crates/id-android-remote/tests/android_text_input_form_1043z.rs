//! Integration contract tests for `id-android-remote` text/key/resize input
//! frames and empty form-tracker behavior (`Refs #1831`, `Refs #26044`,
//! `Refs #29663`).

use id_android_remote::form::{FormTracker, presented_form};
use id_android_remote::text_input::{
    MAX_GRID_COLUMNS, MAX_GRID_ROWS, MAX_TEXT_BYTES, RemoteKey, key_frame, resize_frame,
    text_frame,
};
use serde_json::json;

#[test]
fn remote_key_codes_and_terminal_byte_sequences_are_pinned() {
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
        assert!(key_frame(key).is_ok());
    }
    assert_eq!(RemoteKey::from_code(-1), None);
    assert_eq!(RemoteKey::from_code(8), None);
}

#[test]
fn text_and_resize_frames_enforce_bounds_and_form_tracker_starts_empty() {
    assert_eq!(MAX_TEXT_BYTES, 4096);
    assert_eq!(MAX_GRID_COLUMNS, 500);
    assert_eq!(MAX_GRID_ROWS, 200);

    assert!(text_frame("hello android").is_ok());
    assert!(text_frame(&"x".repeat(MAX_TEXT_BYTES + 1)).is_err());

    assert!(resize_frame(80, 24).is_ok());
    assert!(resize_frame(0, 24).is_err());
    assert!(resize_frame(80, 0).is_err());
    assert!(resize_frame(MAX_GRID_COLUMNS + 1, 24).is_err());
    assert!(resize_frame(80, MAX_GRID_ROWS + 1).is_err());

    assert!(presented_form(&json!({})).is_none());
    let tracker = FormTracker::default();
    assert!(tracker.active(None).is_none());
}
