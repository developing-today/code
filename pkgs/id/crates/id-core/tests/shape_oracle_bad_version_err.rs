#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::id_shape::{ID_SHAPE_VERSION, Id, IdShape, IdShapeError};

#[test]
fn parse_bytes_rejects_unsupported_shape_version() {
    let err = Id::parse_bytes(&[IdShape::Content.tag(), ID_SHAPE_VERSION + 1]).unwrap_err();
    assert_eq!(
        err,
        IdShapeError::UnsupportedVersion {
            shape: IdShape::Content,
            version: ID_SHAPE_VERSION + 1,
        }
    );
}
