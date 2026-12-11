#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::frames::{Decoded, FrameBuffer, MAX_FRAME_BYTES, encode_frame};

#[test]
fn frame_buffer_decodes_multiple_concatenated_frames() {
    let mut wire = Vec::new();
    wire.extend_from_slice(&encode_frame(b"first").unwrap());
    wire.extend_from_slice(&encode_frame(b"").unwrap());
    wire.extend_from_slice(&encode_frame(b"third").unwrap());

    let mut buf = FrameBuffer::default();
    buf.push(&wire);

    assert_eq!(buf.next_frame(), Some(Decoded::Frame(b"first".to_vec())));
    assert_eq!(buf.next_frame(), Some(Decoded::Frame(Vec::new())));
    assert_eq!(buf.next_frame(), Some(Decoded::Frame(b"third".to_vec())));
    assert_eq!(buf.buffered(), 0);
    assert_eq!(buf.next_frame(), None);
}

#[test]
fn frame_buffer_reports_oversized_without_waiting_for_body() {
    let mut buf = FrameBuffer::default();
    let too_big = u32::try_from(MAX_FRAME_BYTES + 1).unwrap().to_be_bytes();
    buf.push(&too_big);
    assert_eq!(buf.next_frame(), Some(Decoded::Oversized));
}
