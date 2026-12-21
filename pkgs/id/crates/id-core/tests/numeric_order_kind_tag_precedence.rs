#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cmp::Ordering;

use id_core::numeric_order::compare;
use id_core::numeric_value::{BigInt, NumericValue};

#[test]
fn integer_sorts_before_decimal_which_sorts_before_binary_float() {
    let big_int = NumericValue::integer(BigInt::from_i64(1_000_000));
    let neg_dec = NumericValue::decimal(&BigInt::from_i64(-1), &BigInt::from_i64(9));
    let pos_dec = NumericValue::decimal(&BigInt::from_i64(999), &BigInt::from_i64(20));
    let neg_bin =
        NumericValue::binary_float(true, &BigInt::from_u64(1), &BigInt::from_i64(30)).unwrap();

    assert_eq!(compare(&big_int, &neg_dec), Ok(Ordering::Less));
    assert_eq!(compare(&neg_dec, &big_int), Ok(Ordering::Greater));
    assert_eq!(compare(&pos_dec, &neg_bin), Ok(Ordering::Less));
    assert_eq!(compare(&neg_bin, &pos_dec), Ok(Ordering::Greater));
    assert_eq!(compare(&big_int, &neg_bin), Ok(Ordering::Less));
}

#[test]
fn zeros_of_different_kinds_are_strictly_ordered_by_kind_tag() {
    let int_zero = NumericValue::integer(BigInt::zero());
    let dec_zero = NumericValue::decimal(&BigInt::zero(), &BigInt::zero());
    let bin_zero = NumericValue::binary_float(false, &BigInt::zero(), &BigInt::zero()).unwrap();

    assert_eq!(compare(&int_zero, &dec_zero), Ok(Ordering::Less));
    assert_eq!(compare(&dec_zero, &bin_zero), Ok(Ordering::Less));
    assert_eq!(compare(&int_zero, &bin_zero), Ok(Ordering::Less));
}
