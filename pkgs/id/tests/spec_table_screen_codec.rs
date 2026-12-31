#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived test table: `screen_codec` constants, v1/v2 patch framing,
//! semantic tag validation, view-patch compression, and fail-closed bounds (issue #20793).
//!
//! Contract in `pkgs/id/crates/id-core/src/screen_codec.rs`:
//! - Constants: `SCREEN_CODEC_VERSION = 1`, `SCREEN_CODEC_VERSION_COMPRESSED = 2`,
//!   `COMPRESSION_NONE = 0`, `COMPRESSION_DEFLATE = 1`, `MAX_SCREEN_FRAME_BYTES = 1024 * 1024`.
//! - `encode_patch` / `decode_patch` round-trip v1 `ScreenPatch` frames, reject trailing
//!   bytes (`TrailingBytes`), reject frames exceeding `MAX_SCREEN_FRAME_BYTES` (`TooLarge`),
//!   and never silently downgrade a v2 tagged frame.
//! - `encode_tagged_patch` / `decode_tagged_patch` validate `SCREEN_VERSION_TAGGED` (`2`)
//!   and every cell's semantic tag set before encoding and after decoding (`InvalidTags`).
//! - `encode_view_patch` / `encode_view_patch_compressed` / `decode_view_patch` round-trip
//!   `ViewPatchFrame`; small frames stay byte-identical to uncompressed v1 (never growing on
//!   the wire), while large repetitive frames emit a smaller v2 DEFLATE envelope that
//!   `decode_view_patch` transparently inflates and decodes.

use id_core::screen_codec::{
    COMPRESSION_DEFLATE, COMPRESSION_NONE, MAX_SCREEN_FRAME_BYTES, SCREEN_CODEC_VERSION,
    SCREEN_CODEC_VERSION_COMPRESSED, ScreenCodecError, ViewPatchFrame, decode_patch,
    decode_tagged_patch, decode_view_patch, encode_patch, encode_tagged_patch, encode_view_patch,
    encode_view_patch_compressed,
};
use id_core::world_presentation::{
    CellRun, SCREEN_VERSION_TAGGED, ScreenCell, ScreenPatch, ScreenPatchV2, StyleToken,
    TaggedCellRun, TaggedScreenCell,
};

fn sample_cell(ch: &str, token: Option<StyleToken>) -> ScreenCell {
    ScreenCell {
        symbol: ch.to_owned(),
        fg: 7,
        bg: 0,
        bold: false,
        italic: false,
        strike: false,
        dim: false,
        opacity: None,
        columns: 1,
        token,
    }
}

fn sample_v1_patch() -> ScreenPatch {
    ScreenPatch {
        version: 1,
        width: 80,
        height: 24,
        runs: vec![CellRun {
            start: 0,
            cells: vec![
                sample_cell("H", Some(StyleToken::Heading)),
                sample_cell("i", None),
            ],
        }],
    }
}

fn sample_v2_patch(version: u8, tags: Vec<String>) -> ScreenPatchV2 {
    ScreenPatchV2 {
        version,
        width: 40,
        height: 10,
        runs: vec![TaggedCellRun {
            start: 0,
            cells: vec![TaggedScreenCell {
                symbol: "A".to_owned(),
                fg: 15,
                bg: 0,
                bold: true,
                italic: false,
                strike: false,
                dim: false,
                opacity: None,
                columns: 1,
                token: Some(StyleToken::Emphasis),
                tags,
            }],
        }],
    }
}

#[test]
fn spec_table_screen_codec_constants() {
    assert_eq!(SCREEN_CODEC_VERSION, 1);
    assert_eq!(SCREEN_CODEC_VERSION_COMPRESSED, 2);
    assert_eq!(COMPRESSION_NONE, 0);
    assert_eq!(COMPRESSION_DEFLATE, 1);
    assert_eq!(MAX_SCREEN_FRAME_BYTES, 1024 * 1024);
}

#[test]
fn spec_table_screen_codec_v1_patch_roundtrip_and_fail_closed() {
    let patch = sample_v1_patch();
    let encoded = encode_patch(&patch).unwrap();
    assert_eq!(decode_patch(&encoded).unwrap(), patch);

    // Empty runs round-trip cleanly
    let empty = ScreenPatch {
        version: 1,
        width: 2,
        height: 1,
        runs: Vec::new(),
    };
    let empty_bytes = encode_patch(&empty).unwrap();
    assert_eq!(decode_patch(&empty_bytes).unwrap(), empty);

    // Trailing bytes rejected
    let mut with_trailing = encoded.clone();
    with_trailing.push(0x00);
    assert!(matches!(
        decode_patch(&with_trailing),
        Err(ScreenCodecError::TrailingBytes)
    ));

    // Oversized input rejected before decoding
    let oversized = vec![0u8; MAX_SCREEN_FRAME_BYTES + 1];
    assert!(matches!(
        decode_patch(&oversized),
        Err(ScreenCodecError::TooLarge)
    ));

    // Empty / truncated payload rejected as Invalid
    assert!(matches!(
        decode_patch(&[]),
        Err(ScreenCodecError::Invalid(_))
    ));
}

#[test]
fn spec_table_screen_codec_v2_tagged_patch_validation_and_isolation() {
    let valid_v2 = sample_v2_patch(
        SCREEN_VERSION_TAGGED,
        vec!["sys.heading".to_owned(), "world.title".to_owned()],
    );
    let v2_bytes = encode_tagged_patch(&valid_v2).unwrap();
    assert_eq!(decode_tagged_patch(&v2_bytes).unwrap(), valid_v2);

    // Cross-version isolation: v1 frame rejected by decode_tagged_patch, v2 rejected by decode_patch
    let v1_bytes = encode_patch(&sample_v1_patch()).unwrap();
    assert!(decode_tagged_patch(&v1_bytes).is_err());
    assert!(decode_patch(&v2_bytes).is_err());

    // Trailing bytes rejected on v2 tagged frame
    let mut v2_trailing = v2_bytes;
    v2_trailing.push(0xAA);
    assert!(matches!(
        decode_tagged_patch(&v2_trailing),
        Err(ScreenCodecError::TrailingBytes)
    ));

    // Invalid patch version rejected prior to wire encoding
    let wrong_ver = sample_v2_patch(1, vec!["sys.heading".to_owned()]);
    assert!(matches!(
        encode_tagged_patch(&wrong_ver),
        Err(ScreenCodecError::InvalidTags(_))
    ));

    // Invalid tag namespace rejected prior to wire encoding
    let bad_tag = sample_v2_patch(SCREEN_VERSION_TAGGED, vec!["invalid.namespace".to_owned()]);
    assert!(matches!(
        encode_tagged_patch(&bad_tag),
        Err(ScreenCodecError::InvalidTags(_))
    ));

    // Unsorted duplicate tags rejected prior to wire encoding
    let unsorted_tags = sample_v2_patch(
        SCREEN_VERSION_TAGGED,
        vec!["world.title".to_owned(), "sys.heading".to_owned()],
    );
    assert!(matches!(
        encode_tagged_patch(&unsorted_tags),
        Err(ScreenCodecError::InvalidTags(_))
    ));
}

#[test]
fn spec_table_screen_codec_view_patch_plain_and_compressed() {
    // Small frame: compressed output must stay byte-identical to uncompressed v1
    let small_frame = ViewPatchFrame {
        sequence: 7,
        view_revision: 3,
        base_view_revision: Some(2),
        resume_token: None,
        patch: ScreenPatch {
            version: 1,
            width: 2,
            height: 1,
            runs: Vec::new(),
        },
    };
    let plain_small = encode_view_patch(&small_frame).unwrap();
    let comp_small = encode_view_patch_compressed(&small_frame).unwrap();
    assert_eq!(comp_small, plain_small);
    assert_eq!(decode_view_patch(&plain_small).unwrap(), small_frame);

    // Large repetitive frame: compressed v2 frame must be strictly smaller and round-trip
    let repeated_cells: Vec<ScreenCell> = (0..400)
        .map(|_| sample_cell("x", Some(StyleToken::Code)))
        .collect();
    let large_frame = ViewPatchFrame {
        sequence: 42,
        view_revision: 19,
        base_view_revision: Some(18),
        resume_token: Some("tok-19".to_owned()),
        patch: ScreenPatch {
            version: 1,
            width: 80,
            height: 24,
            runs: vec![CellRun {
                start: 0,
                cells: repeated_cells,
            }],
        },
    };
    let plain_large = encode_view_patch(&large_frame).unwrap();
    let comp_large = encode_view_patch_compressed(&large_frame).unwrap();
    assert!(comp_large.len() < plain_large.len());
    assert_eq!(decode_view_patch(&plain_large).unwrap(), large_frame);
    assert_eq!(decode_view_patch(&comp_large).unwrap(), large_frame);

    // Trailing bytes on compressed frame rejected
    let mut comp_trailing = comp_large;
    comp_trailing.push(0x01);
    assert!(matches!(
        decode_view_patch(&comp_trailing),
        Err(ScreenCodecError::TrailingBytes)
    ));

    // Oversized input rejected before decoding
    let oversized = vec![0u8; MAX_SCREEN_FRAME_BYTES + 1];
    assert!(matches!(
        decode_view_patch(&oversized),
        Err(ScreenCodecError::TooLarge)
    ));
}

fn sample_patch() -> ScreenPatch {
    ScreenPatch {
        version: 1,
        width: 80,
        height: 24,
        runs: vec![CellRun {
            start: 0,
            cells: vec![
                sample_cell("H", Some(StyleToken::Heading)),
                sample_cell("i", None),
            ],
        }],
    }
}
fn sample_tagged_patch() -> ScreenPatchV2 {
    ScreenPatchV2 {
        version: SCREEN_VERSION_TAGGED,
        width: 80,
        height: 24,
        runs: vec![TaggedCellRun {
            start: 0,
            cells: vec![
                TaggedScreenCell::new(
                    sample_cell("A", Some(StyleToken::Emphasis)),
                    vec!["world.title".to_owned()],
                )
                .unwrap(),
            ],
        }],
    }
}
#[test]
fn table_codec_constants_and_v1_patch_roundtrip() {
    assert_eq!(SCREEN_CODEC_VERSION, 1);
    assert_eq!(SCREEN_CODEC_VERSION_COMPRESSED, 2);
    assert_eq!(COMPRESSION_NONE, 0);
    assert_eq!(COMPRESSION_DEFLATE, 1);
    assert_eq!(MAX_SCREEN_FRAME_BYTES, 1024 * 1024);

    let patch = sample_patch();
    let encoded = encode_patch(&patch).unwrap();
    assert_eq!(decode_patch(&encoded).unwrap(), patch);

    // Trailing byte after valid MessagePack frame is rejected.
    let mut with_trailing = encoded.clone();
    with_trailing.push(0x00);
    assert!(matches!(
        decode_patch(&with_trailing),
        Err(ScreenCodecError::TrailingBytes)
    ));

    // Oversize input exceeding MAX_SCREEN_FRAME_BYTES is rejected before decoding.
    let oversize = vec![0u8; MAX_SCREEN_FRAME_BYTES + 1];
    assert!(matches!(
        decode_patch(&oversize),
        Err(ScreenCodecError::TooLarge)
    ));
}
#[test]
fn table_tagged_patch_v2_roundtrip_and_non_downgrade_isolation() {
    let tagged = sample_tagged_patch();
    let encoded_v2 = encode_tagged_patch(&tagged).unwrap();
    assert_eq!(decode_tagged_patch(&encoded_v2).unwrap(), tagged);

    // v1 decoder must reject v2 tagged frames (no silent tag drop).
    assert!(decode_patch(&encoded_v2).is_err());

    // v2 tagged decoder must reject v1 untagged frames.
    let encoded_v1 = encode_patch(&sample_patch()).unwrap();
    assert!(decode_tagged_patch(&encoded_v1).is_err());

    // Trailing bytes on tagged frame are rejected.
    let mut trailing_v2 = encoded_v2;
    trailing_v2.push(0xff);
    assert!(matches!(
        decode_tagged_patch(&trailing_v2),
        Err(ScreenCodecError::TrailingBytes)
    ));

    // Invalid semantic tag is rejected prior to wire encoding.
    let mut invalid_tagged = sample_tagged_patch();
    invalid_tagged.runs[0].cells[0].tags = vec!["bad tag with spaces".to_owned()];
    assert!(matches!(
        encode_tagged_patch(&invalid_tagged),
        Err(ScreenCodecError::InvalidTags(_))
    ));
}
#[test]
fn table_view_patch_plain_and_compressed_never_grow_small_frames() {
    let small_frame = ViewPatchFrame {
        sequence: 7,
        view_revision: 3,
        base_view_revision: Some(2),
        resume_token: Some("tok-3".to_owned()),
        patch: sample_patch(),
    };

    let raw = encode_view_patch(&small_frame).unwrap();
    let maybe_compressed = encode_view_patch_compressed(&small_frame).unwrap();
    assert!(
        maybe_compressed.len() <= raw.len(),
        "compressed encoding must never exceed uncompressed frame length"
    );
    assert_eq!(decode_view_patch(&raw).unwrap(), small_frame);
    assert_eq!(decode_view_patch(&maybe_compressed).unwrap(), small_frame);

    // Highly repetitive large frame compresses smaller than raw and round-trips identically.
    let repetitive_cells = vec![sample_cell("X", Some(StyleToken::Code)); 200];
    let large_frame = ViewPatchFrame {
        sequence: 42,
        view_revision: 11,
        base_view_revision: None,
        resume_token: None,
        patch: ScreenPatch {
            version: 1,
            width: 80,
            height: 24,
            runs: vec![CellRun {
                start: 0,
                cells: repetitive_cells,
            }],
        },
    };
    let large_raw = encode_view_patch(&large_frame).unwrap();
    let large_compressed = encode_view_patch_compressed(&large_frame).unwrap();
    assert!(
        large_compressed.len() < large_raw.len(),
        "repetitive large frame should emit smaller compressed v2 envelope"
    );
    assert_eq!(decode_view_patch(&large_compressed).unwrap(), large_frame);

    // Trailing byte on compressed view frame is rejected.
    let mut bad_trailing = large_compressed;
    bad_trailing.push(0x01);
    assert!(matches!(
        decode_view_patch(&bad_trailing),
        Err(ScreenCodecError::TrailingBytes)
    ));
}
