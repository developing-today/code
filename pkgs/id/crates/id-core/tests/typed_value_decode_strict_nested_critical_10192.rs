#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::typed_value::{CodecProfile, TypeId, TypedValue, ValueError};

#[test]
fn decode_strict_recurses_into_nested_tuples_for_critical_types() {
    let profile = CodecProfile::new(&["ext/critical-leaf/v1"]);

    let nested_bad = TypedValue::tuple(vec![
        TypedValue::text("outer"),
        TypedValue::tuple(vec![
            TypedValue::integer(1),
            TypedValue::opaque(TypeId::registered("ext/critical-leaf/v1"), vec![0xaa]),
        ]),
    ]);
    assert_eq!(
        TypedValue::decode_strict(&profile, &nested_bad.encode()).unwrap_err(),
        ValueError::UnknownCriticalType {
            type_id: "ext/critical-leaf/v1".to_owned(),
        }
    );

    let nested_ok = TypedValue::tuple(vec![
        TypedValue::text("outer"),
        TypedValue::tuple(vec![
            TypedValue::opaque(TypeId::code(77), vec![0xbb]),
            TypedValue::opaque(TypeId::registered("ext/optional-leaf/v1"), vec![0xcc]),
        ]),
    ]);
    let decoded = TypedValue::decode_strict(&profile, &nested_ok.encode()).unwrap();
    assert_eq!(decoded, nested_ok);
}
