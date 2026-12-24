#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile, IdShapeError};

#[test]
fn verify_bytes_rejects_mismatched_content_with_digest_mismatch() {
    let id = ContentId::of_bytes(HashProfile::RawBlake3_256, b"expected").unwrap();
    let err = ProfileDispatch::default()
        .verify_bytes(&id, b"tampered")
        .unwrap_err();
    assert_eq!(err.rejection(), Some(&IdShapeError::DigestMismatch));
}
