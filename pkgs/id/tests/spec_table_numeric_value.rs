//! Spec-derived test table: `numeric_value` canonical normalization,
//! distinct numeric kinds, canonical wire round-trip, `from_f64` rules,
//! and strict decoder rejection matrix.
//!
//! Workstream: #20793 (Epic #20785; Refs #10228).
//! Source contract: `pkgs/id/crates/id-core/src/numeric_value.rs:1-938`.
//!
//! Coverage statement:
//! - Covered: Decimal factor-of-10 stripping, BinaryFloat factor-of-2
//!   stripping, zero canonicalization (sign and exponent collapse), kind
//!   non-coercion, wire header constants and round-trip idempotence,
//!   `from_f64` finite and non-finite (`NaN`, `+-inf`) contracts, and
//!   decoder rejections (`Truncated`, `UnknownVersion`, `UnknownKind`,
//!   `BadSign`, `NegativeZero`, `LeadingZero`, `TrailingBytes`, and
//!   `ResourceLimit`).
//! - Not covered: total cross-value ordering (covered in `numeric_order`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::numeric_value::{
    BigInt, KIND_BINARY_FLOAT, KIND_DECIMAL, KIND_INTEGER, NumericError, NumericLimits,
    NumericValue, PAYLOAD_VERSION, SIGN_NEGATIVE, SIGN_NON_NEGATIVE, TYPE_NUMERIC,
};

#[test]
fn spec_table_numeric_canonicalization_and_distinct_kinds() {
    assert_eq!(TYPE_NUMERIC, "id-value/numeric/v1");
    assert_eq!(PAYLOAD_VERSION, 0x01);
    assert_eq!(KIND_INTEGER, 0x00);
    assert_eq!(KIND_DECIMAL, 0x01);
    assert_eq!(KIND_BINARY_FLOAT, 0x02);

    // Decimal strips trailing factors of 10 into exponent10.
    let d1 = NumericValue::decimal(&BigInt::from_i64(1200), &BigInt::from_i64(-3));
    let d2 = NumericValue::decimal(&BigInt::from_i64(12), &BigInt::from_i64(-1));
    assert_eq!(d1, d2);
    assert!(d1.is_decimal());
    assert!(!d1.is_integer());

    // BinaryFloat strips trailing factors of 2 into exponent2.
    let b1 = NumericValue::binary_float(false, &BigInt::from_i64(12), &BigInt::from_i64(0))
        .expect("binary_float");
    let b2 = NumericValue::binary_float(false, &BigInt::from_i64(3), &BigInt::from_i64(2))
        .expect("binary_float");
    assert_eq!(b1, b2);
    assert!(b1.is_binary_float());

    // Signed or exponent-carrying zeros collapse to canonical +0 with exp 0.
    let dz1 = NumericValue::decimal(&BigInt::zero(), &BigInt::from_i64(7));
    let dz2 = NumericValue::decimal(&BigInt::zero(), &BigInt::zero());
    assert_eq!(dz1, dz2);
    assert!(dz1.is_zero());
    assert!(!dz1.is_negative());

    let bz1 = NumericValue::binary_float(true, &BigInt::zero(), &BigInt::from_i64(-3))
        .expect("binary_float");
    let bz2 =
        NumericValue::binary_float(false, &BigInt::zero(), &BigInt::zero()).expect("binary_float");
    assert_eq!(bz1, bz2);
    assert!(bz1.is_zero());
    assert!(!bz1.is_negative());

    // Kinds never coerce into one another.
    let one_i = NumericValue::integer(BigInt::from_i64(1));
    let one_d = NumericValue::decimal(&BigInt::from_i64(1), &BigInt::zero());
    let one_b = NumericValue::binary_float(false, &BigInt::from_i64(1), &BigInt::zero())
        .expect("binary_float");
    assert_ne!(one_i, one_d);
    assert_ne!(one_i, one_b);
    assert_ne!(one_d, one_b);
    assert_eq!(one_i.kind_tag(), KIND_INTEGER);
    assert_eq!(one_d.kind_tag(), KIND_DECIMAL);
    assert_eq!(one_b.kind_tag(), KIND_BINARY_FLOAT);
}

#[test]
fn spec_table_numeric_wire_round_trip() {
    let huge = BigInt::parse("1234567890123456789012345678901234567890").unwrap();
    let table: Vec<(&str, NumericValue, u8)> = vec![
        (
            "int_zero",
            NumericValue::integer(BigInt::zero()),
            KIND_INTEGER,
        ),
        (
            "int_neg_one",
            NumericValue::integer(BigInt::from_i64(-1)),
            KIND_INTEGER,
        ),
        ("int_huge", NumericValue::integer(huge), KIND_INTEGER),
        (
            "dec_positive",
            NumericValue::decimal(&BigInt::from_i64(1200), &BigInt::from_i64(-3)),
            KIND_DECIMAL,
        ),
        (
            "dec_negative",
            NumericValue::decimal(&BigInt::from_i64(-5), &BigInt::from_i64(-2)),
            KIND_DECIMAL,
        ),
        (
            "bin_positive",
            NumericValue::binary_float(false, &BigInt::from_i64(3), &BigInt::from_i64(2))
                .expect("binary_float"),
            KIND_BINARY_FLOAT,
        ),
        (
            "bin_negative",
            NumericValue::binary_float(true, &BigInt::from_i64(9), &BigInt::from_i64(-2))
                .expect("binary_float"),
            KIND_BINARY_FLOAT,
        ),
    ];

    for (label, value, expected_kind) in table {
        let encoded = value.encode();
        assert_eq!(encoded[0], PAYLOAD_VERSION, "{label}: version byte");
        assert_eq!(encoded[1], expected_kind, "{label}: kind byte");
        let decoded = NumericValue::decode(&encoded).unwrap();
        assert_eq!(decoded, value, "{label}: value round trip");
        assert_eq!(decoded.encode(), encoded, "{label}: byte round trip");
    }
}

#[test]
fn spec_table_numeric_from_f64_rules() {
    for (label, bad) in [
        ("nan", f64::NAN),
        ("pos_inf", f64::INFINITY),
        ("neg_inf", f64::NEG_INFINITY),
    ] {
        let err = NumericValue::from_f64(bad).unwrap_err();
        assert_eq!(err, NumericError::NonFinite, "{label}: error");
        assert_eq!(err.code(), "malformed", "{label}: code");
    }

    let pos_zero = NumericValue::from_f64(0.0).unwrap();
    let neg_zero = NumericValue::from_f64(-0.0).unwrap();
    assert_eq!(pos_zero, neg_zero);
    assert!(pos_zero.is_zero() && !pos_zero.is_negative());

    let one_half = NumericValue::from_f64(1.5).unwrap();
    assert_eq!(
        one_half,
        NumericValue::binary_float(false, &BigInt::from_i64(3), &BigInt::from_i64(-1))
            .expect("binary_float")
    );
    let neg_2_25 = NumericValue::from_f64(-2.25).unwrap();
    assert_eq!(
        neg_2_25,
        NumericValue::binary_float(true, &BigInt::from_i64(9), &BigInt::from_i64(-2))
            .expect("binary_float")
    );
}

#[test]
fn spec_table_numeric_decoder_rejection_matrix() {
    let mut with_trailing = NumericValue::integer(BigInt::from_i64(7)).encode();
    with_trailing.push(0x00);

    let malformed_cases: Vec<(&str, Vec<u8>)> = vec![
        ("empty_truncated", vec![]),
        (
            "unknown_version",
            vec![
                0x02,
                KIND_INTEGER,
                SIGN_NON_NEGATIVE,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
            ],
        ),
        ("unknown_kind", vec![PAYLOAD_VERSION, 0x09]),
        (
            "bad_sign",
            vec![PAYLOAD_VERSION, KIND_INTEGER, 0x02, 0, 0, 0, 0, 0, 0, 0, 0],
        ),
        (
            "negative_zero",
            vec![
                PAYLOAD_VERSION,
                KIND_INTEGER,
                SIGN_NEGATIVE,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
            ],
        ),
        (
            "leading_zero_magnitude",
            vec![
                PAYLOAD_VERSION,
                KIND_INTEGER,
                SIGN_NON_NEGATIVE,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                2,
                0x00,
                0x01,
            ],
        ),
        ("trailing_bytes", with_trailing),
    ];

    for (label, bytes) in malformed_cases {
        let err = NumericValue::decode(&bytes).unwrap_err();
        assert_eq!(
            err.code(),
            "malformed",
            "{label}: expected malformed ({err:?})"
        );
    }

    // Operational decode budget rejects with code "resource_limit".
    let two_byte_int = NumericValue::integer(BigInt::from_i64(0x0100)).encode();
    let err = NumericValue::decode_with(
        &two_byte_int,
        NumericLimits {
            max_magnitude_bytes: 1,
        },
    )
    .unwrap_err();
    assert_eq!(err.code(), "resource_limit");
    assert!(matches!(
        err,
        NumericError::ResourceLimit {
            len: 2,
            limit: 1,
            ..
        }
    ));
}
