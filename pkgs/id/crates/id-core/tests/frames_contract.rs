#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::frames::{
    BINARY_FRAME_MARKER, Decoded, FrameBuffer, MAX_FRAME_BYTES, encode_frame, mark_binary_frame,
    unmark_binary_frame,
};

#[test]
fn frame_encode_and_incremental_buffer_decode() {
    assert_eq!(MAX_FRAME_BYTES, 1024 * 1024);
    assert_eq!(BINARY_FRAME_MARKER, 0);

    let f1 = encode_frame(b"alpha").expect("encode alpha");
    let f2 = encode_frame(b"beta").expect("encode beta");

    let mut buf = FrameBuffer::default();
    buf.push(&f1[..3]);
    assert!(buf.next_frame().is_none());
    assert_eq!(buf.buffered(), 3);

    buf.push(&f1[3..]);
    buf.push(&f2);

    assert_eq!(buf.next_frame(), Some(Decoded::Frame(b"alpha".to_vec())));
    assert_eq!(buf.next_frame(), Some(Decoded::Frame(b"beta".to_vec())));
    assert_eq!(buf.next_frame(), None);
    assert_eq!(buf.buffered(), 0);
}

#[test]
fn frame_buffer_reports_oversized_and_binary_marker_round_trip() {
    let mut buf = FrameBuffer::default();
    let too_big = u32::try_from(MAX_FRAME_BYTES).unwrap() + 1;
    buf.push(&too_big.to_be_bytes());
    assert_eq!(buf.next_frame(), Some(Decoded::Oversized));

    let marked = mark_binary_frame(b"\x01\x02\x03");
    assert_eq!(marked[0], BINARY_FRAME_MARKER);
    assert_eq!(
        unmark_binary_frame(&marked),
        Some(b"\x01\x02\x03".as_slice())
    );
    assert_eq!(unmark_binary_frame(b"plain-json"), None);
}
