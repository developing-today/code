#![cfg(feature = "world-state")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::screen_codec::{
    COMPRESSION_DEFLATE, COMPRESSION_NONE, MAX_SCREEN_FRAME_BYTES, SCREEN_CODEC_VERSION,
    SCREEN_CODEC_VERSION_COMPRESSED, ScreenCodecError,
};

#[test]
fn screen_codec_constants_and_error_display_match_spec() {
    assert_eq!(SCREEN_CODEC_VERSION, 1);
    assert_eq!(SCREEN_CODEC_VERSION_COMPRESSED, 2);
    assert_eq!(COMPRESSION_NONE, 0);
    assert_eq!(COMPRESSION_DEFLATE, 1);
    assert_eq!(MAX_SCREEN_FRAME_BYTES, 1024 * 1024);

    assert!(format!("{}", ScreenCodecError::TooLarge).contains("1 MiB"));
    assert!(format!("{}", ScreenCodecError::TrailingBytes).contains("trailing"));
    assert!(format!("{}", ScreenCodecError::UnsupportedVersion(7)).contains("7"));
    assert!(format!("{}", ScreenCodecError::UnsupportedCompression(5)).contains("5"));
    assert!(format!("{}", ScreenCodecError::InvalidTags("bad".into())).contains("bad"));
}
