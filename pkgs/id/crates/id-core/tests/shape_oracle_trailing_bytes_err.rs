#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::id_shape::{ContentId, HashProfile, Id, IdShapeError};

#[test]
fn parse_bytes_rejects_trailing_bytes() {
    let mut bytes =
        Id::Content(ContentId::of_bytes(HashProfile::RawBlake3_256, b"a").unwrap()).to_bytes();
    bytes.push(0x00);
    let err = Id::parse_bytes(&bytes).unwrap_err();
    assert!(matches!(err, IdShapeError::Malformed { .. }));
}
