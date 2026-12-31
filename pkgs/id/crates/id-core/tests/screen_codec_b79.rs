#![cfg(feature = "world-state")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::screen_codec::{
    SCREEN_CODEC_VERSION, ScreenCodecError, ViewPatchFrame, decode_patch, decode_view_patch,
    encode_patch, encode_view_patch, encode_view_patch_compressed,
};
use id_core::world_presentation::{ScreenCell, ScreenPatch, ScreenSurface};

fn cell(ch: &str) -> ScreenCell {
    ScreenCell {
        symbol: ch.to_owned(),
        fg: 0,
        bg: 0,
        bold: false,
        italic: false,
        strike: false,
        dim: false,
        opacity: None,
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
    // Current wire form (screen_codec.rs + its golden vector): a named
    // MessagePack map {version, patch} — byte 0 is the 0x82 map header and
    // the version value sits after the "version" key at offset 9, it is
    // not the first byte.
    assert_eq!(encoded[9], SCREEN_CODEC_VERSION);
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
    // Current contract (encode_view_patch_compressed doc + production's
    // screen_codec_compressed_small_noop test): compression is emitted
    // only when the version-2 envelope is smaller; a small frame like
    // this one comes back byte-identical to the plain version-1 frame.
    assert_eq!(compressed, raw);
    assert_eq!(decode_view_patch(&compressed).unwrap(), frame);
}

#[test]
fn rejects_unsupported_version_and_trailing_bytes() {
    let prev = ScreenSurface::from_cells(1, 1, vec![cell("x")]).unwrap();
    let next = ScreenSurface::from_cells(1, 1, vec![cell("y")]).unwrap();
    let patch = ScreenPatch::diff(&prev, &next).unwrap();

    // [99, 0] is not a versioned envelope at all (Invalid under the
    // MessagePack contract); an unsupported-version error is reached by
    // mutating a valid frame's version value (offset 9, as in
    // production's own screen_codec tests).
    let mut unsupported = encode_patch(&patch).unwrap();
    unsupported[9] = 99;
    assert!(matches!(
        decode_patch(&unsupported),
        Err(ScreenCodecError::UnsupportedVersion(99))
    ));

    let mut bad = encode_patch(&patch).unwrap();
    bad.push(0xfe);
    assert!(matches!(
        decode_patch(&bad),
        Err(ScreenCodecError::TrailingBytes)
    ));
}
