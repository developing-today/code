#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_core::typed_value` canonical wire codec,
//! tag-scoped equality, no-coercion accessors, `CodecProfile` criticality,
//! and tuple depth bounds (Refs #10203).

use std::error::Error;

use id_core::typed_value::{
    CodecProfile, FORMAT_VERSION, MAX_TUPLE_DEPTH, PROFILE_V1, TYPE_BYTES, TYPE_INTEGER,
    TYPE_NULL, TYPE_TEXT, TYPE_TUPLE, TypeId, TypeName, TypedValue, ValueError,
};

#[test]
fn builtins_round_trip_canonically_and_never_coerce_across_tags() {
    let null_val = TypedValue::null();
    let bytes_val = TypedValue::bytes(vec![0x00, 0x01, 0xFF]);
    let text_val = TypedValue::text("1");
    let int_val = TypedValue::integer(1);
    let tuple_val = TypedValue::tuple(&[
        null_val.clone(),
        bytes_val.clone(),
        text_val.clone(),
        int_val.clone(),
    ]);

    assert!(null_val.is_null() && null_val.is_builtin() && null_val.payload_len() == 0);
    assert!(bytes_val.is_bytes() && bytes_val.as_bytes().unwrap() == [0x00, 0x01, 0xFF]);
    assert!(text_val.is_text() && text_val.as_text().unwrap() == "1");
    assert!(int_val.is_integer() && int_val.as_integer().unwrap() == 1);
    assert!(tuple_val.is_tuple() && tuple_val.as_tuple().unwrap().len() == 4);

    // Identical payload bytes under distinct tags are unequal.
    let raw_one = TypedValue::bytes(1i64.to_be_bytes().to_vec());
    assert_ne!(raw_one, int_val);
    assert_ne!(TypedValue::bytes(b"1".to_vec()), text_val);

    // No silent coercion across typed accessors.
    assert_eq!(
        int_val.as_text(),
        Err(ValueError::WrongType {
            expected: "text",
            found: TYPE_INTEGER.to_owned(),
        })
    );
    assert_eq!(
        text_val.as_integer(),
        Err(ValueError::WrongType {
            expected: "integer",
            found: TYPE_TEXT.to_owned(),
        })
    );
    assert_eq!(
        null_val.as_bytes(),
        Err(ValueError::WrongType {
            expected: "bytes",
            found: TYPE_NULL.to_owned(),
        })
    );
    assert_eq!(
        bytes_val.as_tuple(),
        Err(ValueError::WrongType {
            expected: "tuple",
            found: TYPE_BYTES.to_owned(),
        })
    );

    // Canonical encode/decode round-trip.
    for val in [&null_val, &bytes_val, &text_val, &int_val, &tuple_val] {
        let encoded = val.encode();
        assert_eq!(encoded[0], FORMAT_VERSION);
        let decoded = TypedValue::decode(&encoded).unwrap();
        assert_eq!(&decoded, val);
        assert_eq!(decoded.encode(), encoded);
    }

    assert_eq!(TypeId::registered(TYPE_TUPLE).name.as_registered(), Some(TYPE_TUPLE));
    assert_eq!(TypeId::registered(TYPE_TUPLE).name.as_code(), None);
    assert_eq!(TypeId::code(99).name.as_code(), Some(99));
    assert_eq!(TypeId::code(99).name.as_registered(), None);
    assert_eq!(TypeId::code(99).name_string(), "code(99)");
}

#[test]
fn decode_rejects_bad_version_trailing_bytes_unknown_tag_empty_name_and_bad_shapes() {
    let valid = TypedValue::integer(42).encode();

    let mut bad_ver = valid.clone();
    bad_ver[0] = FORMAT_VERSION.wrapping_add(1);
    assert_eq!(
        TypedValue::decode(&bad_ver),
        Err(ValueError::BadVersion(FORMAT_VERSION.wrapping_add(1)))
    );

    let mut trailing = valid.clone();
    trailing.push(0xAA);
    assert_eq!(TypedValue::decode(&trailing), Err(ValueError::TrailingBytes));

    assert_eq!(
        TypedValue::decode(&valid[..valid.len() - 1]),
        Err(ValueError::Truncated)
    );

    // Unknown tag byte right after version + profile field.
    let mut bad_tag = vec![FORMAT_VERSION];
    bad_tag.extend_from_slice(&(PROFILE_V1.len() as u64).to_be_bytes());
    bad_tag.extend_from_slice(PROFILE_V1.as_bytes());
    bad_tag.push(0x7F);
    assert_eq!(TypedValue::decode(&bad_tag), Err(ValueError::UnknownTag(0x7F)));

    // Empty registered type name rejects.
    let empty_name = TypedValue::opaque(TypeId::registered(""), Vec::new()).encode();
    assert_eq!(TypedValue::decode(&empty_name), Err(ValueError::EmptyTypeName));

    // Malformed built-in shapes under PROFILE_V1 reject.
    let non_empty_null = TypedValue::opaque(TypeId::registered(TYPE_NULL), vec![1]).encode();
    assert_eq!(
        TypedValue::decode(&non_empty_null),
        Err(ValueError::MalformedPayload {
            type_id: TYPE_NULL.to_owned(),
        })
    );

    let short_int = TypedValue::opaque(TypeId::registered(TYPE_INTEGER), vec![0; 7]).encode();
    assert_eq!(
        TypedValue::decode(&short_int),
        Err(ValueError::MalformedPayload {
            type_id: TYPE_INTEGER.to_owned(),
        })
    );

    let bad_utf8 = TypedValue::opaque(TypeId::registered(TYPE_TEXT), vec![0xFF, 0xFE]).encode();
    assert_eq!(TypedValue::decode(&bad_utf8), Err(ValueError::InvalidUtf8));
}

#[test]
fn decode_strict_enforces_profile_boundary_and_critical_types_recursively() {
    let custom_critical = "example/critical-ext/v1";
    let custom_optional = "example/optional-ext/v1";

    let opt_val = TypedValue::opaque(TypeId::registered(custom_optional), vec![1, 2, 3]);
    let crit_val = TypedValue::opaque(TypeId::registered(custom_critical), vec![4, 5]);
    let code_val = TypedValue::opaque(TypeId::code(777), vec![9]);

    let profile = CodecProfile::new(&[custom_critical]);
    let permissive = CodecProfile::permissive();

    // Non-critical registered and numeric-code values round-trip opaque.
    assert_eq!(
        TypedValue::decode_strict(&profile, &opt_val.encode()).unwrap(),
        opt_val
    );
    assert_eq!(
        TypedValue::decode_strict(&profile, &code_val.encode()).unwrap(),
        code_val
    );

    // Critical unknown type rejects at top level and nested inside a tuple.
    let err = TypedValue::decode_strict(&profile, &crit_val.encode()).unwrap_err();
    assert_eq!(
        err,
        ValueError::UnknownCriticalType {
            type_id: custom_critical.to_owned(),
        }
    );
    assert!(err.to_string().contains(custom_critical));
    let err_obj: &dyn Error = &err;
    assert!(err_obj.source().is_none());

    let nested = TypedValue::tuple(&[TypedValue::text("ok"), crit_val.clone()]);
    assert_eq!(
        TypedValue::decode_strict(&profile, &nested.encode()),
        Err(ValueError::UnknownCriticalType {
            type_id: custom_critical.to_owned(),
        })
    );
    assert_eq!(
        TypedValue::decode_strict(&permissive, &nested.encode()).unwrap(),
        nested
    );

    // Foreign profile mismatches strict profile, even if name matches a built-in.
    let foreign = TypedValue::opaque(
        TypeId {
            profile: "other-codec/v9".to_owned(),
            name: TypeName::Registered(TYPE_INTEGER.to_owned()),
        },
        vec![1, 2],
    );
    assert!(!foreign.is_builtin());
    assert_eq!(TypedValue::decode(&foreign.encode()).unwrap(), foreign);
    assert_eq!(
        TypedValue::decode_strict(&profile, &foreign.encode()),
        Err(ValueError::ProfileMismatch {
            expected: PROFILE_V1.to_owned(),
            found: "other-codec/v9".to_owned(),
        })
    );
}

#[test]
fn tuple_nesting_respects_max_tuple_depth() {
    let mut at_limit = TypedValue::null();
    for _ in 0..MAX_TUPLE_DEPTH {
        at_limit = TypedValue::tuple(&[at_limit]);
    }
    assert_eq!(TypedValue::decode(&at_limit.encode()).unwrap(), at_limit);

    let too_deep = TypedValue::tuple(&[at_limit]);
    assert_eq!(TypedValue::decode(&too_deep.encode()), Err(ValueError::DepthLimit));
}
