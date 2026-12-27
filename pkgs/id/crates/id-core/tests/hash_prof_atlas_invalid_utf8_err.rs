#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile, IdShapeError};

#[test]
fn atlas_verify_rejects_invalid_utf8_as_invalid_profile_parameters() {
    let id = ContentId::new(HashProfile::AtlasChunkSha256Utf8, [0x11_u8; 32]);
    let err = ProfileDispatch::default()
        .verify_bytes(&id, &[0xff, 0xfe])
        .unwrap_err();
    assert!(matches!(
        err.rejection(),
        Some(IdShapeError::InvalidProfileParameters {
            profile: HashProfile::AtlasChunkSha256Utf8,
            ..
        })
    ));
}
