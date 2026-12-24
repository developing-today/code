#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_groups::encryption::welcome` (Refs #10192).

use id_core::frames::MAX_FRAME_BYTES;
use id_groups::encryption::welcome::{
    CHUNK_HEADER_BYTES, CHUNK_PAYLOAD_BYTES, MAX_WELCOME_BYTES, Reassembly, WelcomeError,
};

#[test]
fn welcome_chunk_constants_respect_frame_cap() {
    assert_eq!(CHUNK_HEADER_BYTES, 256);
    assert_eq!(CHUNK_PAYLOAD_BYTES, MAX_FRAME_BYTES - CHUNK_HEADER_BYTES);
    assert_eq!(MAX_WELCOME_BYTES, 64 * MAX_FRAME_BYTES);
    assert!(CHUNK_PAYLOAD_BYTES > 0);
}

#[test]
fn empty_reassembly_finish_is_incomplete() {
    let reassembly = Reassembly::default();
    assert!(matches!(
        reassembly.finish(),
        Err(WelcomeError::Incomplete {
            received: 0,
            total: 0
        })
    ));
}

#[test]
fn welcome_error_variants_format_clearly() {
    let small = WelcomeError::FrameTooSmall(128);
    assert!(small.to_string().contains("128"));
    let enc = WelcomeError::Encode("bad bytes".to_owned());
    assert!(enc.to_string().contains("bad bytes"));
    let dec = WelcomeError::Decode("truncated".to_owned());
    assert!(dec.to_string().contains("truncated"));
}
