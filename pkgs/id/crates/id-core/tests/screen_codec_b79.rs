#![cfg(feature = "world-state")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::screen_codec::{
    SCREEN_CODEC_VERSION, SCREEN_CODEC_VERSION_COMPRESSED, ScreenCodecError, ViewPatchFrame,
    decode_patch, decode_view_patch, encode_patch, encode_view_patch,
    encode_view_patch_compressed,
};
use id_core::world_presentation::{ScreenCell, ScreenPatch, ScreenSurface};

fn cell(ch: &str) -> ScreenCell {
    ScreenCell {
        symbol: ch.to_owned(),
        fg: 0,
        bg: 0,
        bold: false,
        columns: 1,
        token: None,
    }
}

#[test]
fn patch_and_view_patch_frames_round_trip_uncompressed_and_compressed() {
    let prev = ScreenSurface::from_cells(2, 1, vec![cell("a"), cell("b")]).unwrap();
    let next = ScreenSurface::from_cells(2, 1, vec![cell("a"), cell("Z")]).unwrap();
    let patch = ScreenPatch::diff(&prev, &next).unwrap();

    let encoded = encode_patch(&patch).unwrap();
    assert_eq!(encoded[0], SCREEN_CODEC_VERSION);
    assert_eq!(decode_patch(&encoded).unwrap(), patch);

    let frame = ViewPatchFrame {
        sequence: 5,
        view_revision: 12,
        base_view_revision: Some(11),
        resume_token: Some("tok-12".to_owned()),
        patch,
    };
    let raw = encode_view_patch(&frame).unwrap();
    assert_eq!(decode_view_patch(&raw).unwrap(), frame);

    let compressed = encode_view_patch_compressed(&frame).unwrap();
    assert_eq!(compressed[0], SCREEN_CODEC_VERSION_COMPRESSED);
    assert_eq!(decode_view_patch(&compressed).unwrap(), frame);
}

#[test]
fn rejects_unsupported_version_and_trailing_bytes() {
    assert!(matches!(
        decode_patch(&[99, 0]),
        Err(ScreenCodecError::UnsupportedVersion(99))
    ));

    let prev = ScreenSurface::from_cells(1, 1, vec![cell("x")]).unwrap();
    let next = ScreenSurface::from_cells(1, 1, vec![cell("y")]).unwrap();
    let patch = ScreenPatch::diff(&prev, &next).unwrap();
    let mut bad = encode_patch(&patch).unwrap();
    bad.push(0xfe);
    assert!(matches!(decode_patch(&bad), Err(ScreenCodecError::TrailingBytes)));
}
