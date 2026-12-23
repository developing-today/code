#![cfg(feature = "world-state")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::screen_codec::{
    ViewPatchFrame, decode_view_patch, encode_view_patch, encode_view_patch_compressed,
};
use id_core::world_presentation::ScreenPatch;

#[test]
fn small_frame_is_never_expanded_by_compression() {
    let frame = ViewPatchFrame {
        sequence: 1,
        view_revision: 1,
        base_view_revision: None,
        resume_token: None,
        patch: ScreenPatch {
            version: 1,
            width: 2,
            height: 1,
            runs: Vec::new(),
        },
    };
    let plain = encode_view_patch(&frame).unwrap();
    let compressed = encode_view_patch_compressed(&frame).unwrap();
    assert_eq!(compressed, plain);
    assert_eq!(decode_view_patch(&compressed).unwrap(), frame);
}
