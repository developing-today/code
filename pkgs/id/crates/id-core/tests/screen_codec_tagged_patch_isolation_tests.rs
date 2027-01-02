#![cfg(feature = "world-state")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::screen_codec::{
    MAX_SCREEN_FRAME_BYTES, ScreenCodecError, decode_tagged_patch, encode_patch,
};
use id_core::world_presentation::{CellRun, ScreenCell, ScreenPatch};

#[test]
fn decode_tagged_patch_rejects_v1_frames_oversized_and_invalid_bytes() {
    let v1 = ScreenPatch {
        version: 1,
        width: 4,
        height: 1,
        runs: vec![CellRun {
            start: 0,
            cells: vec![ScreenCell {
                symbol: "x".to_owned(),
                fg: 7,
                bg: 0,
                bold: false,
                italic: false,
                strike: false,
                dim: false,
                opacity: None,
                columns: 1,
                token: None,
            }],
        }],
    };
    let v1_bytes = encode_patch(&v1).unwrap();
    assert!(decode_tagged_patch(&v1_bytes).is_err());

    let oversized = vec![0u8; MAX_SCREEN_FRAME_BYTES + 1];
    assert!(matches!(
        decode_tagged_patch(&oversized),
        Err(ScreenCodecError::TooLarge)
    ));
    assert!(matches!(
        decode_tagged_patch(&[0xc1]),
        Err(ScreenCodecError::Invalid(_))
    ));
}
