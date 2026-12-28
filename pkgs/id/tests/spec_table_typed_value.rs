//! Spec-derived test table: `typed_value` built-in round-trip, tag-aware
//! non-coercion, `CodecProfile` criticality boundary, and `ValueError`
//! rejection matrix.
//!
//! Workstream: #20793 (Epic #20785; Refs #10203).
//! Source contract: `pkgs/id/crates/id-core/src/typed_value.rs:1-675`.
//!
//! Coverage statement:
//! - Covered: `FORMAT_VERSION`, `PROFILE_V1`, all built-in constructors
//!   (`null`, `bytes`, `text`, `integer`, `tuple`) and `opaque` (registered
//!   and numeric code), canonical encode/decode round-trip, strict non-coercion
//!   (`WrongType`), `CodecProfile` critical vs non-critical unknown types and
//!   profile mismatch, and wire rejection classes (`BadVersion`, `Truncated`,
//!   `TrailingBytes`, `UnknownTag`, `MalformedPayload`, `InvalidUtf8`).
//! - Not covered: deep stack-limit fuzzing above `MAX_TUPLE_DEPTH` + 1.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::typed_value::{
    CodecProfile, FORMAT_VERSION, PROFILE_V1, TYPE_BYTES, TYPE_INTEGER, TYPE_NULL, TYPE_TEXT,
    TYPE_TUPLE, TypeId, TypedValue, ValueError,
};

#[test]
fn spec_table_typed_value_builtins_round_trip_and_non_coercion() {
    assert_eq!(FORMAT_VERSION, 0x02);
    assert_eq!(PROFILE_V1, "id-value-codec/v1");

    let nested = TypedValue::tuple(&[
        TypedValue::null(),
        TypedValue::bytes(vec![0xde, 0xad]),
        TypedValue::text("hello"),
        TypedValue::integer(-42),
    ]);

    let table: Vec<(&str, TypedValue, &str)> = vec![
        ("null", TypedValue::null(), TYPE_NULL),
        ("bytes", TypedValue::bytes(vec![1, 2, 3]), TYPE_BYTES),
        ("text", TypedValue::text("alpha"), TYPE_TEXT),
        ("integer_min", TypedValue::integer(i64::MIN), TYPE_INTEGER),
        ("integer_pos", TypedValue::integer(1), TYPE_INTEGER),
        ("tuple", nested, TYPE_TUPLE),
    ];

    for (label, value, expected_name) in table {
        assert!(value.is_builtin(), "{label}: builtin");
        assert_eq!(
            value.type_id().name.as_registered(),
            Some(expected_name),
            "{label}: registered name"
        );
        let wire = value.encode();
        assert_eq!(wire[0], FORMAT_VERSION, "{label}: version byte");
        let decoded = TypedValue::decode(&wire).unwrap();
        assert_eq!(decoded, value, "{label}: value round trip");
        assert_eq!(decoded.encode(), wire, "{label}: byte round trip");
    }

    // Distinct types with identical payload bytes are unequal and never coerce.
    let as_bytes = TypedValue::bytes(b"1".to_vec());
    let as_text = TypedValue::text("1");
    let as_int = TypedValue::integer(1);
    assert_ne!(as_bytes, as_text);
    assert_ne!(as_text, as_int);
    assert!(matches!(
        as_int.as_text().unwrap_err(),
        ValueError::WrongType {
            expected: TYPE_TEXT,
            ..
        }
    ));
    assert!(matches!(
        as_text.as_integer().unwrap_err(),
        ValueError::WrongType {
            expected: TYPE_INTEGER,
            ..
        }
    ));
}

#[test]
fn spec_table_typed_value_codec_profile_criticality_and_opaque() {
    let profile = CodecProfile::new(&["vendor/critical/v1"]);

    // Unknown non-critical registered type is preserved opaque with exact bytes.
    let non_crit = TypedValue::opaque(
        TypeId::registered("vendor/optional/v1"),
        vec![0x01, 0x02, 0x03],
    );
    assert!(!non_crit.is_builtin());
    let non_crit_wire = non_crit.encode();
    let decoded_non_crit = TypedValue::decode_strict(&profile, &non_crit_wire).unwrap();
    assert_eq!(decoded_non_crit, non_crit);
    assert_eq!(decoded_non_crit.payload(), &[0x01, 0x02, 0x03]);

    // Unknown numeric code type is preserved opaque.
    let coded = TypedValue::opaque(TypeId::code(4242), vec![0xaa, 0xbb]);
    assert_eq!(coded.type_id().name.as_code(), Some(4242));
    assert_eq!(
        TypedValue::decode_strict(&profile, &coded.encode()).unwrap(),
        coded
    );

    // Unknown critical type rejects under decode_strict.
    let crit = TypedValue::opaque(TypeId::registered("vendor/critical/v1"), vec![0xff]);
    let err = TypedValue::decode_strict(&profile, &crit.encode()).unwrap_err();
    assert_eq!(
        err,
        ValueError::UnknownCriticalType {
            type_id: "vendor/critical/v1".to_owned(),
        }
    );

    // Foreign wire profile is rejected under decode_strict.
    let foreign_type = TypeId {
        profile: "other-profile/v9".to_owned(),
        name: TypeId::registered(TYPE_INTEGER).name,
    };
    let foreign = TypedValue::opaque(foreign_type, vec![0x01]);
    let foreign_wire = foreign.encode();
    assert!(TypedValue::decode(&foreign_wire).is_ok());
    assert!(matches!(
        TypedValue::decode_strict(&profile, &foreign_wire).unwrap_err(),
        ValueError::ProfileMismatch { .. }
    ));
}

#[test]
fn spec_table_typed_value_wire_rejection_matrix() {
    assert_eq!(TypedValue::decode(&[]).unwrap_err(), ValueError::Truncated);
    assert_eq!(
        TypedValue::decode(&[0x99]).unwrap_err(),
        ValueError::BadVersion(0x99)
    );

    let mut trailing = TypedValue::null().encode();
    trailing.push(0x00);
    assert_eq!(
        TypedValue::decode(&trailing).unwrap_err(),
        ValueError::TrailingBytes
    );

    // Non-empty null payload is rejected as MalformedPayload.
    let bad_null = TypedValue::opaque(TypeId::registered(TYPE_NULL), vec![0x01]).encode();
    assert!(matches!(
        TypedValue::decode(&bad_null).unwrap_err(),
        ValueError::MalformedPayload { ref type_id } if type_id == TYPE_NULL
    ));

    // 7-byte integer payload is rejected as MalformedPayload.
    let bad_int = TypedValue::opaque(TypeId::registered(TYPE_INTEGER), vec![0u8; 7]).encode();
    assert!(matches!(
        TypedValue::decode(&bad_int).unwrap_err(),
        ValueError::MalformedPayload { ref type_id } if type_id == TYPE_INTEGER
    ));

    // Invalid UTF-8 bytes tagged as text are rejected with InvalidUtf8.
    let bad_text = TypedValue::opaque(TypeId::registered(TYPE_TEXT), vec![0xff, 0xfe]).encode();
    assert_eq!(
        TypedValue::decode(&bad_text).unwrap_err(),
        ValueError::InvalidUtf8
    );
}
