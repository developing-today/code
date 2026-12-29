//! Spec-derived test table: Type-first numeric total order & budget (issue #20793).
//!
//! Contract sources:
//! - `pkgs/id/crates/id-core/src/numeric_order.rs` (Slice A9122-numeric-order, #10245)
//! - `pkgs/id/crates/id-core/src/numeric_value.rs` (Slice A9122-numeric-encoding, #10228)
//!
//! - Values compare by stable kind tag first (`Integer < Decimal < BinaryFloat`)
//!   with zero cross-kind coercion: integer `1_000_000` sorts before decimal
//!   `-1e9`, and decimal `1e9` sorts before binary float `-1024.0`.
//! - Within each kind, negatives sort by descending absolute magnitude, zero
//!   follows all negatives, and positives sort by ascending magnitude.
//! - Canonical normalization collapses trailing ten-factors in decimals
//!   (`1200e-3 == 12e-1`), trailing two-factors in binary floats, and every
//!   signed or exponent-carrying zero to `+0`.
//! - `NumericValue::from_f64` rejects `NaN` and infinities with
//!   `NumericError::NonFinite`.
//! - `compare_with` enforces `NumericLimits::max_magnitude_bytes` on every
//!   magnitude (exponents included), returning `NumericError::ResourceLimit`
//!   whose error code is `"resource_limit"`.
//!
//! Coverage statement: covers cross-kind tag ordering, integer/decimal/binary
//! float within-kind ordering, huge-exponent magnitude ordering without
//! materializing powers of 10 or 2, canonical zero/normalization equivalence,
//! non-finite refusal, and operational byte-budget boundaries. Does not cover
//! wire-format corruption decoding (covered by `numeric_value` unit tests).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cmp::Ordering;

use id_core::numeric_order::{compare, compare_with};
use id_core::numeric_value::{
    BigInt, KIND_BINARY_FLOAT, KIND_DECIMAL, KIND_INTEGER, NumericError, NumericLimits,
    NumericValue,
};

fn bi(text: &str) -> BigInt {
    BigInt::parse(text).expect("valid decimal BigInt literal")
}

fn dec(coeff: &str, exp10: &str) -> NumericValue {
    NumericValue::decimal(&bi(coeff), &bi(exp10))
}

fn bin(negative: bool, sig: &str, exp2: &str) -> NumericValue {
    NumericValue::binary_float(negative, &bi(sig), &bi(exp2)).expect("valid binary float")
}

#[test]
fn numeric_order_type_first_kind_separation() {
    assert!(KIND_INTEGER < KIND_DECIMAL);
    assert!(KIND_DECIMAL < KIND_BINARY_FLOAT);

    let chain: &[(&str, NumericValue)] = &[
        (
            "large positive integer",
            NumericValue::integer(bi("1000000000000")),
        ),
        ("large negative decimal", dec("-1", "9")),
        ("large positive decimal", dec("1", "9")),
        ("large negative binary float", bin(true, "1", "100")),
        ("zero binary float", bin(false, "0", "0")),
    ];

    for pair in chain.windows(2) {
        let (name_a, a) = &pair[0];
        let (name_b, b) = &pair[1];
        assert_eq!(
            compare(a, b),
            Ok(Ordering::Less),
            "expected {name_a} < {name_b}"
        );
        assert_eq!(
            compare(b, a),
            Ok(Ordering::Greater),
            "expected {name_b} > {name_a}"
        );
    }
}

#[test]
fn numeric_order_integer_total_order_table() {
    let ascending: &[&str] = &[
        "-999999999999999999999999999999",
        "-1000",
        "-10",
        "-2",
        "-1",
        "0",
        "1",
        "2",
        "10",
        "1000",
        "999999999999999999999999999999",
    ];

    let vals: Vec<NumericValue> = ascending
        .iter()
        .map(|s| NumericValue::integer(bi(s)))
        .collect();

    for (i, a) in vals.iter().enumerate() {
        assert_eq!(compare(a, a), Ok(Ordering::Equal), "reflexivity at {i}");
        for (j, b) in vals.iter().enumerate().skip(i + 1) {
            assert_eq!(
                compare(a, b),
                Ok(Ordering::Less),
                "expected {} < {}",
                ascending[i],
                ascending[j]
            );
            assert_eq!(
                compare(b, a),
                Ok(Ordering::Greater),
                "expected {} > {}",
                ascending[j],
                ascending[i]
            );
        }
    }
}

#[test]
fn numeric_order_decimal_canonical_and_huge_exponents_table() {
    // Canonical equivalences: trailing ten-factors strip, signed/exponent zeros collapse.
    assert_eq!(dec("1200", "-3"), dec("12", "-1"));
    assert_eq!(
        compare(&dec("1200", "-3"), &dec("12", "-1")),
        Ok(Ordering::Equal)
    );
    assert_eq!(dec("-0", "7"), dec("0", "0"));
    assert_eq!(
        compare(&dec("-0", "7"), &dec("0", "-99")),
        Ok(Ordering::Equal)
    );

    let ascending: &[(&str, NumericValue)] = &[
        ("-1e1000000", dec("-1", "1000000")),
        ("-10", dec("-10", "0")),
        ("-2", dec("-2", "0")),
        ("-1e-1000000", dec("-1", "-1000000")),
        ("0", dec("0", "0")),
        ("1e-1000000", dec("1", "-1000000")),
        ("1.2", dec("12", "-1")),
        ("1.21", dec("121", "-2")),
        ("2", dec("2", "0")),
        ("1e1000000", dec("1", "1000000")),
    ];

    for pair in ascending.windows(2) {
        let (na, a) = &pair[0];
        let (nb, b) = &pair[1];
        assert_eq!(compare(a, b), Ok(Ordering::Less), "expected {na} < {nb}");
        assert_eq!(compare(b, a), Ok(Ordering::Greater), "expected {nb} > {na}");
    }
}

#[test]
fn numeric_order_binary_float_and_non_finite_refusal_table() {
    let non_finite: &[(&str, f64)] = &[
        ("NaN", f64::NAN),
        ("+inf", f64::INFINITY),
        ("-inf", f64::NEG_INFINITY),
    ];
    for &(label, val) in non_finite {
        assert_eq!(
            NumericValue::from_f64(val),
            Err(NumericError::NonFinite),
            "{label} must be rejected"
        );
    }

    let neg_zero = NumericValue::from_f64(-0.0).expect("-0.0 canonicalizes");
    let pos_zero = NumericValue::from_f64(0.0).expect("0.0 canonicalizes");
    assert_eq!(neg_zero, pos_zero);
    assert_eq!(compare(&neg_zero, &pos_zero), Ok(Ordering::Equal));

    // Stripping factors of 2: 12 * 2^0 == 3 * 2^2.
    assert_eq!(bin(false, "12", "0"), bin(false, "3", "2"));

    let ascending: &[(&str, NumericValue)] = &[
        ("-1 * 2^1000000", bin(true, "1", "1000000")),
        ("-1.5", NumericValue::from_f64(-1.5).expect("finite")),
        ("-1 * 2^-1000000", bin(true, "1", "-1000000")),
        ("0", pos_zero),
        ("1 * 2^-1000000", bin(false, "1", "-1000000")),
        ("1.5", NumericValue::from_f64(1.5).expect("finite")),
        ("3 * 2^2", bin(false, "3", "2")),
        ("1 * 2^1000000", bin(false, "1", "1000000")),
    ];

    for pair in ascending.windows(2) {
        let (na, a) = &pair[0];
        let (nb, b) = &pair[1];
        assert_eq!(compare(a, b), Ok(Ordering::Less), "expected {na} < {nb}");
        assert_eq!(compare(b, a), Ok(Ordering::Greater), "expected {nb} > {na}");
    }
}

#[test]
fn numeric_order_budget_boundary_table() {
    let limits = NumericLimits {
        max_magnitude_bytes: 2,
    };
    let within_max = NumericValue::integer(BigInt::from_u64(0xffff));
    let over_max = NumericValue::integer(BigInt::from_u64(0x1_0000));
    let zero = NumericValue::integer(BigInt::zero());

    assert_eq!(compare_with(&zero, &within_max, limits), Ok(Ordering::Less));

    let err = compare_with(&zero, &over_max, limits)
        .expect_err("3-byte magnitude must fail 2-byte budget");
    assert_eq!(err.code(), "resource_limit");
    assert!(matches!(
        err,
        NumericError::ResourceLimit {
            len: 3,
            limit: 2,
            ..
        }
    ));
}
