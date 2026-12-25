#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::id_shape::{ContentId, HashProfile, IdShapeError};

#[test]
fn content_id_verify_detects_tampering_by_recomputation() {
    let cid = ContentId::of_bytes(HashProfile::RawBlake3_256, b"authentic").unwrap();
    assert!(cid.verify(b"authentic").is_ok());
    assert_eq!(cid.verify(b"forged"), Err(IdShapeError::DigestMismatch));
}
