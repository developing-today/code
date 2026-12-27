#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::numeric_value::{BigInt, KIND_INTEGER, NumericError, NumericValue, PAYLOAD_VERSION};

#[test]
fn rejects_bad_version_kind_sign_truncation_and_trailing_bytes() {
    assert_eq!(
        NumericValue::decode(&[]).unwrap_err(),
        NumericError::Truncated
    );
    assert_eq!(
        NumericValue::decode(&[0x99, KIND_INTEGER]).unwrap_err(),
        NumericError::UnknownVersion(0x99)
    );
    assert_eq!(
        NumericValue::decode(&[PAYLOAD_VERSION, 0x77]).unwrap_err(),
        NumericError::UnknownKind(0x77)
    );
    assert_eq!(
        NumericValue::decode(&[PAYLOAD_VERSION, KIND_INTEGER, 0x05]).unwrap_err(),
        NumericError::BadSign(0x05)
    );

    let mut trailing = NumericValue::integer(BigInt::from_i64(5)).encode();
    trailing.push(0x00);
    let err = NumericValue::decode(&trailing).unwrap_err();
    assert_eq!(err, NumericError::TrailingBytes);
    assert_eq!(err.code(), "malformed");
    assert!(!err.to_string().is_empty());
}
