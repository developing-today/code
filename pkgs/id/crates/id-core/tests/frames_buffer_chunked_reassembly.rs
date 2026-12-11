#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::frames::{Decoded, FrameBuffer, encode_frame};

#[test]
fn frame_buffer_reassembles_frame_pushed_one_byte_at_a_time() {
    let raw = encode_frame(b"chunked-body").unwrap();
    let mut buf = FrameBuffer::default();
    assert_eq!(buf.buffered(), 0);
    assert_eq!(buf.next_frame(), None);

    for (idx, &byte) in raw.iter().enumerate() {
        buf.push(&[byte]);
        if idx + 1 < raw.len() {
            assert_eq!(buf.buffered(), idx + 1);
            assert_eq!(buf.next_frame(), None);
        }
    }

    assert_eq!(
        buf.next_frame(),
        Some(Decoded::Frame(b"chunked-body".to_vec()))
    );
    assert_eq!(buf.buffered(), 0);
    assert_eq!(buf.next_frame(), None);
}
