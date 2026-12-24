#![cfg(feature = "world-state")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::screen_codec::{
    COMPRESSION_NONE, SCREEN_CODEC_VERSION_COMPRESSED, ViewPatchFrame, decode_view_patch,
    encode_view_patch,
};
use id_core::world_presentation::ScreenPatch;
use serde::Serialize;
use serde_bytes::ByteBuf;

#[derive(Serialize)]
struct V2Envelope {
    version: u8,
    compression: u8,
    payload: ByteBuf,
}

#[test]
fn v2_envelope_with_compression_none_decodes_inner_v1_frame() {
    let frame = ViewPatchFrame {
        sequence: 9,
        view_revision: 4,
        base_view_revision: Some(3),
        resume_token: None,
        patch: ScreenPatch {
            version: 1,
            width: 10,
            height: 5,
            runs: Vec::new(),
        },
    };
    let raw = encode_view_patch(&frame).unwrap();
    let env = rmp_serde::to_vec_named(&V2Envelope {
        version: SCREEN_CODEC_VERSION_COMPRESSED,
        compression: COMPRESSION_NONE,
        payload: ByteBuf::from(raw),
    })
    .unwrap();
    assert_eq!(decode_view_patch(&env).unwrap(), frame);
}
