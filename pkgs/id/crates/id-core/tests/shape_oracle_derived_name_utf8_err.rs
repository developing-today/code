#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::id_shape::{DerivedId, DerivedKind, IdShapeError};

#[test]
fn derived_name_rejects_invalid_utf8_while_numeric_accepts_raw_bytes() {
    let err = DerivedId::new(DerivedKind::Name, vec![0xff, 0xfe]).unwrap_err();
    assert!(matches!(err, IdShapeError::Malformed { .. }));

    let ok = DerivedId::new(DerivedKind::Numeric, vec![0xff, 0xfe]);
    assert!(ok.is_ok());
}
