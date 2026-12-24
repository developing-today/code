#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use cbor_core::Value;
use id_core::membership::body::{BodyError, TAG, VERSION, decode_body};

#[test]
fn unsupported_versions_return_version_error() {
    for bad_version in [0_u64, VERSION + 1, 99] {
        let body = Value::Array(vec![
            Value::TextString(TAG.into()),
            Value::Unsigned(bad_version),
            Value::TextString("create".into()),
            Value::Array(Vec::new()),
        ])
        .encode();
        assert_eq!(decode_body(&body), Err(BodyError::Version(bad_version)));
    }
}

#[test]
fn non_unsigned_version_and_non_text_kind_return_shape_error() {
    let bad_ver_type = Value::Array(vec![
        Value::TextString(TAG.into()),
        Value::TextString("1".into()),
        Value::TextString("create".into()),
        Value::Array(Vec::new()),
    ])
    .encode();
    assert!(matches!(
        decode_body(&bad_ver_type),
        Err(BodyError::Shape(_))
    ));

    let bad_kind_type = Value::Array(vec![
        Value::TextString(TAG.into()),
        Value::Unsigned(VERSION),
        Value::Unsigned(0),
        Value::Array(Vec::new()),
    ])
    .encode();
    assert!(matches!(
        decode_body(&bad_kind_type),
        Err(BodyError::Shape(_))
    ));
}

#[test]
fn unknown_kinds_return_kind_error() {
    for kind in ["", "leave", "add", "friend.request", "CREATE"] {
        let body = Value::Array(vec![
            Value::TextString(TAG.into()),
            Value::Unsigned(VERSION),
            Value::TextString(kind.into()),
            Value::Array(Vec::new()),
        ])
        .encode();
        assert_eq!(decode_body(&body), Err(BodyError::Kind(kind.to_owned())));
    }
}
