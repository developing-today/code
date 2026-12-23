#![cfg(feature = "world-state")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::screen_codec::{MAX_SCREEN_FRAME_BYTES, ScreenCodecError, decode_patch, encode_patch};
use id_core::world_presentation::ScreenPatch;

#[test]
fn decode_patch_rejects_oversized_invalid_trailing_and_bad_version() {
    let oversized = vec![0u8; MAX_SCREEN_FRAME_BYTES + 1];
    assert!(matches!(
        decode_patch(&oversized),
        Err(ScreenCodecError::TooLarge)
    ));
    assert!(matches!(
        decode_patch(&[0xc1]),
        Err(ScreenCodecError::Invalid(_))
    ));

    let patch = ScreenPatch {
        version: 1,
        width: 2,
        height: 1,
        runs: Vec::new(),
    };
    let mut trailing = encode_patch(&patch).unwrap();
    trailing.push(0xc0);
    assert!(matches!(
        decode_patch(&trailing),
        Err(ScreenCodecError::TrailingBytes)
    ));

    let mut bad_ver = encode_patch(&patch).unwrap();
    bad_ver[9] = 9;
    assert!(matches!(
        decode_patch(&bad_ver),
        Err(ScreenCodecError::UnsupportedVersion(9))
    ));
}
