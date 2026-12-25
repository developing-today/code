#![cfg(feature = "world-state")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::screen_codec::{
    COMPRESSION_DEFLATE, SCREEN_CODEC_VERSION_COMPRESSED, ScreenCodecError, decode_view_patch,
};
use serde::Serialize;
use serde_bytes::ByteBuf;

#[derive(Serialize)]
struct V2Envelope {
    version: u8,
    compression: u8,
    payload: ByteBuf,
}

#[test]
fn v2_envelope_rejects_unknown_compression_and_corrupt_deflate() {
    let unknown = rmp_serde::to_vec_named(&V2Envelope {
        version: SCREEN_CODEC_VERSION_COMPRESSED,
        compression: 99,
        payload: ByteBuf::from(vec![1, 2, 3]),
    })
    .unwrap();
    assert!(matches!(
        decode_view_patch(&unknown),
        Err(ScreenCodecError::UnsupportedCompression(99))
    ));

    let corrupt = rmp_serde::to_vec_named(&V2Envelope {
        version: SCREEN_CODEC_VERSION_COMPRESSED,
        compression: COMPRESSION_DEFLATE,
        payload: ByteBuf::from(vec![0xff, 0xff, 0xff, 0xff]),
    })
    .unwrap();
    assert!(matches!(
        decode_view_patch(&corrupt),
        Err(ScreenCodecError::Compression(_))
    ));
}
