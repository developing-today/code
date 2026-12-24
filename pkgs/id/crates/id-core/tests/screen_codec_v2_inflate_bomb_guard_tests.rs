#![cfg(feature = "world-state")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::screen_codec::{
    COMPRESSION_DEFLATE, MAX_SCREEN_FRAME_BYTES, SCREEN_CODEC_VERSION_COMPRESSED, ScreenCodecError,
    decode_view_patch,
};
use serde::Serialize;
use serde_bytes::ByteBuf;
use std::io::Write as _;

#[derive(Serialize)]
struct V2Envelope {
    version: u8,
    compression: u8,
    payload: ByteBuf,
}

#[test]
fn inflate_bomb_exceeding_frame_limit_is_rejected_as_too_large() {
    let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
    let zeros = vec![0u8; MAX_SCREEN_FRAME_BYTES + 1024];
    enc.write_all(&zeros).unwrap();
    let deflated = enc.finish().unwrap();
    assert!(deflated.len() < MAX_SCREEN_FRAME_BYTES);

    let env = rmp_serde::to_vec_named(&V2Envelope {
        version: SCREEN_CODEC_VERSION_COMPRESSED,
        compression: COMPRESSION_DEFLATE,
        payload: ByteBuf::from(deflated),
    })
    .unwrap();
    assert!(matches!(
        decode_view_patch(&env),
        Err(ScreenCodecError::TooLarge)
    ));
}
