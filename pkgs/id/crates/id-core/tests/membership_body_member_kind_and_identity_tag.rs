#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use cbor_core::Value;
use id_core::membership::body::{BodyError, TAG, VERSION, decode_body};

fn wrap_remove(member: Value<'static>) -> Vec<u8> {
    Value::Array(vec![
        Value::TextString(TAG.into()),
        Value::Unsigned(VERSION),
        Value::TextString("remove".into()),
        Value::Array(vec![member]),
    ])
    .encode()
}

fn tagged_bytes(tag: u8, payload_len: usize) -> Vec<u8> {
    let mut out = vec![tag];
    out.extend(std::iter::repeat_n(0x42_u8, payload_len));
    out
}

#[test]
fn contradictory_member_kind_and_identity_tag_are_rejected() {
    let ind_with_group_tag = Value::Array(vec![
        Value::Unsigned(0),
        Value::ByteString(tagged_bytes(1, 32).into()),
    ]);
    assert!(matches!(
        decode_body(&wrap_remove(ind_with_group_tag)),
        Err(BodyError::Shape(_))
    ));

    let grp_with_key_tag = Value::Array(vec![
        Value::Unsigned(1),
        Value::ByteString(tagged_bytes(0, 32).into()),
    ]);
    assert!(matches!(
        decode_body(&wrap_remove(grp_with_key_tag)),
        Err(BodyError::Shape(_))
    ));
}

#[test]
fn bad_member_kind_identity_tag_length_and_type_are_rejected() {
    let cases = vec![
        Value::Array(vec![
            Value::Unsigned(2),
            Value::ByteString(tagged_bytes(0, 32).into()),
        ]),
        Value::Array(vec![
            Value::Unsigned(0),
            Value::ByteString(tagged_bytes(2, 32).into()),
        ]),
        Value::Array(vec![
            Value::Unsigned(0),
            Value::ByteString(Vec::new().into()),
        ]),
        Value::Array(vec![
            Value::Unsigned(0),
            Value::ByteString(tagged_bytes(0, 31).into()),
        ]),
        Value::Array(vec![
            Value::Unsigned(0),
            Value::ByteString(tagged_bytes(0, 33).into()),
        ]),
        Value::Array(vec![
            Value::Unsigned(0),
            Value::TextString("not-bytes".into()),
        ]),
        Value::Array(vec![Value::Unsigned(0)]),
    ];

    for member in cases {
        assert!(matches!(
            decode_body(&wrap_remove(member)),
            Err(BodyError::Shape(_))
        ));
    }
}
