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
use id_core::world_presentation::{CellRun, ScreenCell, ScreenPatch, StyleToken};

#[test]
fn repetitive_large_frame_compresses_smaller_and_roundtrips() {
    let cells = vec![
        ScreenCell {
            symbol: " ".to_owned(),
            fg: 7,
            bg: 0,
            bold: false,
            italic: false,
            strike: false,
            dim: false,
            opacity: None,
            columns: 1,
            token: Some(StyleToken::Muted),
        };
        200
    ];
    let frame = ViewPatchFrame {
        sequence: 10,
        view_revision: 2,
        base_view_revision: Some(1),
        resume_token: Some("tok-10".to_owned()),
        patch: ScreenPatch {
            version: 1,
            width: 200,
            height: 1,
            runs: vec![CellRun { start: 0, cells }],
        },
    };
    let plain = encode_view_patch(&frame).unwrap();
    let compressed = encode_view_patch_compressed(&frame).unwrap();
    assert!(compressed.len() < plain.len());
    assert_eq!(decode_view_patch(&compressed).unwrap(), frame);
}
