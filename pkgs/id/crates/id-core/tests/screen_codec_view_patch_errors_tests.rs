//! ABI drift audit (2026-12-28T20:11:12Z, base a1583d1e9f37): pure Rust
//! integration test suite exercising pkgs/id/crates/id-core/src/screen_codec.rs
//! with zero FFI symbols, host shims, or Roc platform bindings; no drift against
//! pkgs/id/examples/roc-world/ABI.md, pkgs/id/examples/roc-web-wasm/ABI.md, or
//! pkgs/id/examples/roc-stdio/platform.roc. (Refs #20792, Refs #20785)
#![cfg(feature = "world-state")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::screen_codec::{
    MAX_SCREEN_FRAME_BYTES, ScreenCodecError, ViewPatchFrame, decode_view_patch, encode_view_patch,
};
use id_core::world_presentation::ScreenPatch;

#[test]
fn decode_view_patch_rejects_bad_versions_trailing_and_oversized() {
    let frame = ViewPatchFrame {
        sequence: 1,
        view_revision: 1,
        base_view_revision: None,
        resume_token: None,
        patch: ScreenPatch {
            version: 1,
            width: 4,
            height: 2,
            runs: Vec::new(),
        },
    };
    let raw = encode_view_patch(&frame).unwrap();

    let mut bad_ver = raw.clone();
    bad_ver[9] = 4;
    assert!(matches!(
        decode_view_patch(&bad_ver),
        Err(ScreenCodecError::UnsupportedVersion(4))
    ));

    let mut mistyped_v2 = raw.clone();
    mistyped_v2[9] = 2;
    assert!(matches!(
        decode_view_patch(&mistyped_v2),
        Err(ScreenCodecError::Invalid(_))
    ));

    let mut trailing = raw;
    trailing.push(0xc0);
    assert!(matches!(
        decode_view_patch(&trailing),
        Err(ScreenCodecError::TrailingBytes)
    ));

    let too_big = vec![0u8; MAX_SCREEN_FRAME_BYTES + 1];
    assert!(matches!(
        decode_view_patch(&too_big),
        Err(ScreenCodecError::TooLarge)
    ));
}
