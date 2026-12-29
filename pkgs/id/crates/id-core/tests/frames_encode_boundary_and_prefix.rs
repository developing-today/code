#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::frames::{MAX_FRAME_BYTES, encode_frame};

#[test]
fn encode_frame_writes_big_endian_length_prefix_and_payload() {
    let empty = encode_frame(b"").unwrap();
    assert_eq!(empty, [0, 0, 0, 0]);

    let hello = encode_frame(b"hello").unwrap();
    assert_eq!(&hello[..4], &5u32.to_be_bytes());
    assert_eq!(&hello[4..], b"hello");
}

#[test]
fn encode_frame_enforces_exact_max_frame_bytes_ceiling() {
    let at_cap = vec![0xAB; MAX_FRAME_BYTES];
    let encoded = encode_frame(&at_cap).unwrap();
    assert_eq!(encoded.len(), 4 + MAX_FRAME_BYTES);
    assert_eq!(
        &encoded[..4],
        &u32::try_from(MAX_FRAME_BYTES).unwrap().to_be_bytes()
    );

    let over_cap = vec![0u8; MAX_FRAME_BYTES + 1];
    assert!(encode_frame(&over_cap).is_err());
}
