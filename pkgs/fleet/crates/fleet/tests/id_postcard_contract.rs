#![cfg(feature = "id")]

use fleet::id_postcard::{
    FRAME_PREFIX_LEN, FrameError, PER_STREAM_CAP, POSTCARD_ALPN, decode_frame_exact, encode_frame,
};

#[test]
fn postcard_frame_constants_and_round_trip() {
    assert_eq!(POSTCARD_ALPN, "/iroh-meta/3");
    assert_eq!(PER_STREAM_CAP, 64 * 1024);
    assert_eq!(FRAME_PREFIX_LEN, 4);

    let payload = ("list".to_string(), 42u32);
    let frame = encode_frame(&payload);
    let decoded: (String, u32) = decode_frame_exact(&frame).expect("exact decode");
    assert_eq!(decoded, payload);
}

#[test]
fn postcard_frame_rejects_short_truncated_trailing_and_oversized() {
    assert_eq!(
        decode_frame_exact::<u32>(&[0, 1]).unwrap_err(),
        FrameError::TooShort
    );

    let mut frame = encode_frame(&99u32);
    frame.push(0x00);
    assert!(matches!(
        decode_frame_exact::<u32>(&frame).unwrap_err(),
        FrameError::TrailingBytes { .. }
    ));

    let truncated = [0, 0, 0, 10, 1, 2];
    assert_eq!(
        decode_frame_exact::<u32>(&truncated).unwrap_err(),
        FrameError::Truncated {
            declared: 10,
            present: 2
        }
    );

    let oversized = ((PER_STREAM_CAP as u32) + 1).to_be_bytes();
    assert_eq!(
        decode_frame_exact::<u32>(&oversized).unwrap_err(),
        FrameError::TooLarge {
            declared: PER_STREAM_CAP + 1,
            cap: PER_STREAM_CAP,
        }
    );
}
