#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::frames::{
    BINARY_FRAME_MARKER, Decoded, FrameBuffer, MAX_FRAME_BYTES, encode_frame, mark_binary_frame,
    read_frame_from, unmark_binary_frame, write_frame_to,
};

#[test]
fn binary_frame_marker_round_trip_and_non_binary_rejection() {
    let raw = b"binary-bytes";
    let marked = mark_binary_frame(raw);
    assert_eq!(marked[0], BINARY_FRAME_MARKER);
    assert_eq!(unmark_binary_frame(&marked), Some(raw.as_slice()));
    assert_eq!(unmark_binary_frame(b"{\"json\":true}"), None);
    assert_eq!(unmark_binary_frame(&[]), None);
}

#[test]
fn frame_buffer_decodes_chunked_frames_and_flags_oversized() {
    let wire1 = encode_frame(b"hello").unwrap();
    let wire2 = encode_frame(b"world").unwrap();

    let mut buf = FrameBuffer::default();
    buf.push(&wire1[..2]);
    assert!(buf.next_frame().is_none());
    assert_eq!(buf.buffered(), 2);

    buf.push(&wire1[2..]);
    buf.push(&wire2);
    assert_eq!(buf.next_frame(), Some(Decoded::Frame(b"hello".to_vec())));
    assert_eq!(buf.next_frame(), Some(Decoded::Frame(b"world".to_vec())));
    assert!(buf.next_frame().is_none());

    let too_big = u32::try_from(MAX_FRAME_BYTES + 1).unwrap().to_be_bytes();
    buf.push(&too_big);
    assert_eq!(buf.next_frame(), Some(Decoded::Oversized));
}

#[tokio::test]
async fn async_write_and_read_frame_round_trip_and_eof() {
    let mut wire = Vec::new();
    write_frame_to(&mut wire, b"frame-one").await.unwrap();
    write_frame_to(&mut wire, b"").await.unwrap();

    let mut cursor = wire.as_slice();
    assert_eq!(
        read_frame_from(&mut cursor).await.unwrap(),
        Some(b"frame-one".to_vec())
    );
    assert_eq!(
        read_frame_from(&mut cursor).await.unwrap(),
        Some(Vec::new())
    );
    assert_eq!(read_frame_from(&mut cursor).await.unwrap(), None);
}
