#![forbid(unsafe_code)]
//! Integration tests for `id_core::numeric_order` (#10245).
//!
//! Covers type-first total ordering (`Integer < Decimal < BinaryFloat`),
//! within-kind signed magnitude comparison without exponent materialization,
//! left-aligned decimal/binary digit tie-breaking, total-order axioms, and
//! `NumericLimits::max_magnitude_bytes` budget enforcement.

use std::cmp::Ordering;

use id_core::numeric_order::{compare, compare_with};
use id_core::numeric_value::{BigInt, NumericError, NumericLimits, NumericValue};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn int(n: i64) -> NumericValue {
    NumericValue::Integer(BigInt::from_i64(n))
}

fn dec(coeff: i64, exp10: i64) -> NumericValue {
    NumericValue::decimal(&BigInt::from_i64(coeff), &BigInt::from_i64(exp10))
}

#[test]
fn kind_tag_precedence_orders_integer_before_decimal_before_binary_float() -> TestResult {
    let big_int = int(i64::MAX);
    let tiny_dec = dec(-1, 9);
    let tiny_bin = NumericValue::from_f64(-1.0e9)?;

    assert_eq!(compare(&big_int, &tiny_dec)?, Ordering::Less);
    assert_eq!(compare(&tiny_dec, &tiny_bin)?, Ordering::Less);
    assert_eq!(compare(&big_int, &tiny_bin)?, Ordering::Less);
    assert_eq!(compare(&tiny_bin, &big_int)?, Ordering::Greater);
    Ok(())
}

#[test]
fn integers_and_decimals_order_by_sign_effective_length_and_left_aligned_digits() -> TestResult {
    let chain = [
        int(-1_000),
        int(-2),
        int(0),
        int(2),
        int(1_000),
        dec(-13, -1),  // -1.3
        dec(-125, -2), // -1.25
        dec(-12, -1),  // -1.2
        dec(0, 0),
        dec(12, -1),   // 1.2
        dec(125, -2),  // 1.25
        dec(13, -1),   // 1.3
        dec(1, 1_000_000_000),
        dec(2, 1_000_000_000),
    ];

    for (i, a) in chain.iter().enumerate() {
        assert_eq!(compare(a, a)?, Ordering::Equal);
        for (j, b) in chain.iter().enumerate() {
            let expected = i.cmp(&j);
            assert_eq!(compare(a, b)?, expected);
        }
    }

    // Canonical equivalence: 10 * 10^0 == 1 * 10^1.
    assert_eq!(compare(&dec(10, 0), &dec(1, 1))?, Ordering::Equal);
    assert_eq!(compare(&dec(0, -5), &dec(0, 42))?, Ordering::Equal);
    Ok(())
}

#[test]
fn binary_floats_compare_huge_exponents_without_materialization() -> TestResult {
    let neg_big = NumericValue::binary_float(
        true,
        &BigInt::from_u64(5),
        &BigInt::from_i64(1_000_000_000),
    )?;
    let neg_small = NumericValue::binary_float(
        true,
        &BigInt::from_u64(3),
        &BigInt::from_i64(1_000_000_000),
    )?;
    let zero = NumericValue::from_f64(0.0)?;
    // 5 * 2^999_999_999 = 2.5 * 2^1_000_000_000 < 3 * 2^1_000_000_000.
    let pos_lower = NumericValue::binary_float(
        false,
        &BigInt::from_u64(5),
        &BigInt::from_i64(999_999_999),
    )?;
    let pos_higher = NumericValue::binary_float(
        false,
        &BigInt::from_u64(3),
        &BigInt::from_i64(1_000_000_000),
    )?;

    let ordered = [neg_big, neg_small, zero, pos_lower, pos_higher];
    for (i, a) in ordered.iter().enumerate() {
        for (j, b) in ordered.iter().enumerate() {
            assert_eq!(compare(a, b)?, i.cmp(&j));
        }
    }
    Ok(())
}

#[test]
fn compare_with_enforces_max_magnitude_bytes_across_all_numeric_kinds() -> TestResult {
    let tight = NumericLimits {
        max_magnitude_bytes: 2,
    };

    // 0x01_00_00 requires 3 magnitude bytes (> 2).
    let wide_int = NumericValue::Integer(BigInt::from_be_magnitude(false, &[1, 0, 0]));
    let small_int = int(1);
    assert!(matches!(
        compare_with(&wide_int, &small_int, tight),
        Err(NumericError::ResourceLimit {
            field: "integer",
            len: 3,
            limit: 2,
        })
    ));
    assert!(matches!(
        compare_with(&small_int, &wide_int, tight),
        Err(NumericError::ResourceLimit {
            field: "integer",
            len: 3,
            limit: 2,
        })
    ));

    let wide_exp_dec = NumericValue::decimal(
        &BigInt::from_i64(1),
        &BigInt::from_be_magnitude(false, &[1, 0, 0]),
    );
    assert!(matches!(
        compare_with(&wide_exp_dec, &dec(1, 0), tight),
        Err(NumericError::ResourceLimit {
            field: "exponent10",
            len: 3,
            limit: 2,
        })
    ));

    let wide_sig_bin = NumericValue::binary_float(
        false,
        &BigInt::from_be_magnitude(false, &[1, 0, 1]),
        &BigInt::from_i64(0),
    )?;
    assert!(matches!(
        compare_with(&wide_sig_bin, &NumericValue::from_f64(1.0)?, tight),
        Err(NumericError::ResourceLimit {
            field: "significand",
            len: 3,
            limit: 2,
        })
    ));
    Ok(())
}
