#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::frames::{BINARY_FRAME_MARKER, mark_binary_frame, unmark_binary_frame};

#[test]
fn binary_frame_marker_roundtrips_empty_and_nonempty_payloads() {
    assert_eq!(BINARY_FRAME_MARKER, 0);

    let empty = mark_binary_frame(&[]);
    assert_eq!(empty, vec![0]);
    assert_eq!(unmark_binary_frame(&empty), Some(&[][..]));

    let payload = [0x00, 0x82, 0xA7, b'v'];
    let marked = mark_binary_frame(&payload);
    assert_eq!(marked[0], BINARY_FRAME_MARKER);
    assert_eq!(unmark_binary_frame(&marked), Some(&payload[..]));
}

#[test]
fn unmark_binary_frame_rejects_empty_and_json_text_frames() {
    assert_eq!(unmark_binary_frame(&[]), None);
    assert_eq!(unmark_binary_frame(br#"{"type":"ping"}"#), None);
    assert_eq!(unmark_binary_frame(b"plain"), None);
}
