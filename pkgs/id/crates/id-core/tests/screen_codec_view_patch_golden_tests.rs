#![cfg(feature = "world-state")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::screen_codec::{ViewPatchFrame, decode_view_patch, encode_view_patch};
use id_core::world_presentation::ScreenPatch;

#[test]
fn view_patch_frame_encodes_deterministically_and_roundtrips() {
    let frame = ViewPatchFrame {
        sequence: 42,
        view_revision: 5,
        base_view_revision: Some(4),
        resume_token: Some("deadbeef".to_owned()),
        patch: ScreenPatch {
            version: 1,
            width: 80,
            height: 24,
            runs: Vec::new(),
        },
    };
    let b1 = encode_view_patch(&frame).unwrap();
    let b2 = encode_view_patch(&frame).unwrap();
    assert_eq!(b1, b2);
    assert_eq!(decode_view_patch(&b1).unwrap(), frame);
}
