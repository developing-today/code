#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::typed_value::{
    FORMAT_VERSION, MAX_TUPLE_DEPTH, PROFILE_V1, TYPE_BYTES, TYPE_INTEGER, TYPE_NULL, TYPE_TEXT,
    TYPE_TUPLE, TypedValue,
};

#[test]
fn builtin_constants_and_roundtrips_match_spec() {
    assert_eq!(FORMAT_VERSION, 0x02);
    assert_eq!(PROFILE_V1, "id-value-codec/v1");
    assert_eq!(MAX_TUPLE_DEPTH, 64);
    assert_eq!(TYPE_NULL, "id-value/null/v1");
    assert_eq!(TYPE_BYTES, "id-value/bytes/v1");
    assert_eq!(TYPE_TEXT, "id-value/text/v1");
    assert_eq!(TYPE_INTEGER, "id-value/integer/v1");
    assert_eq!(TYPE_TUPLE, "id-value/tuple/v1");

    let values = [
        TypedValue::null(),
        TypedValue::bytes(vec![0, 1, 255]),
        TypedValue::text("hello-世界"),
        TypedValue::integer(i64::MIN),
        TypedValue::integer(i64::MAX),
        TypedValue::tuple(vec![TypedValue::integer(7), TypedValue::text("ok")]),
    ];

    for val in values {
        assert!(val.type_id().is_builtin());
        let encoded = val.encode();
        let decoded = TypedValue::decode(&encoded).unwrap();
        assert_eq!(decoded, val);
        assert_eq!(decoded.encode(), encoded);
    }

    assert!(TypedValue::null().is_null());
    assert_eq!(TypedValue::bytes(vec![9]).as_bytes().unwrap(), &[9]);
    assert_eq!(TypedValue::text("abc").as_text().unwrap(), "abc");
    assert_eq!(TypedValue::integer(-42).as_integer().unwrap(), -42);
}
