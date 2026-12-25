#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::id_shape::{ID_SHAPE_VERSION, Id, IdShapeError};

#[test]
fn parse_bytes_rejects_unknown_shape_tag() {
    let err = Id::parse_bytes(&[0xfe, ID_SHAPE_VERSION]).unwrap_err();
    assert_eq!(err, IdShapeError::UnsupportedShape { tag: 0xfe });
}
