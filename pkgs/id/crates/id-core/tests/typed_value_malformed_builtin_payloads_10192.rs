#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::typed_value::{
    TYPE_INTEGER, TYPE_NULL, TYPE_TEXT, TYPE_TUPLE, TypeId, TypedValue, ValueError,
};

#[test]
fn rejects_malformed_null_text_integer_and_tuple_payloads_on_decode() {
    let bad_null = TypedValue::opaque(TypeId::registered(TYPE_NULL), vec![0x01]);
    assert_eq!(
        TypedValue::decode(&bad_null.encode()).unwrap_err(),
        ValueError::MalformedPayload {
            type_id: TYPE_NULL.to_owned(),
        }
    );

    let bad_utf8 = TypedValue::opaque(TypeId::registered(TYPE_TEXT), vec![0xff, 0xfe]);
    assert_eq!(
        TypedValue::decode(&bad_utf8.encode()).unwrap_err(),
        ValueError::InvalidUtf8
    );

    let short_int = TypedValue::opaque(TypeId::registered(TYPE_INTEGER), vec![0, 1, 2, 3]);
    assert_eq!(
        TypedValue::decode(&short_int.encode()).unwrap_err(),
        ValueError::MalformedPayload {
            type_id: TYPE_INTEGER.to_owned(),
        }
    );

    // Tuple with count=0 followed by an extra trailing byte inside payload.
    let mut bad_tuple_payload = 0u64.to_be_bytes().to_vec();
    bad_tuple_payload.push(0x99);
    let bad_tuple = TypedValue::opaque(TypeId::registered(TYPE_TUPLE), bad_tuple_payload);
    assert_eq!(
        TypedValue::decode(&bad_tuple.encode()).unwrap_err(),
        ValueError::MalformedPayload {
            type_id: TYPE_TUPLE.to_owned(),
        }
    );
}
