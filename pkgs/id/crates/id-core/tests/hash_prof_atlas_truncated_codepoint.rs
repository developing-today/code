#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{HashProfile, IdShapeError};

#[test]
fn atlas_digest_state_finish_rejects_incomplete_trailing_utf8_sequence() {
    let verifier = ProfileDispatch::default()
        .resolve(HashProfile::AtlasChunkSha256Utf8)
        .unwrap();
    let mut state = verifier.start();
    // First two bytes of 3-byte Euro sign [0xE2, 0x82] with no final byte
    state.update(&[0xe2, 0x82]).unwrap();
    let err = state.finish().unwrap_err();
    assert!(matches!(
        err,
        IdShapeError::InvalidProfileParameters {
            profile: HashProfile::AtlasChunkSha256Utf8,
            ..
        }
    ));
}
