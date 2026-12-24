#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cmp::Ordering;

use id_core::numeric_order::compare;
use id_core::numeric_value::{BigInt, NumericValue};

#[test]
fn huge_decimal_exponents_compare_without_materializing_powers_of_ten() {
    let exp_hi = BigInt::parse("1000000000000000000000").unwrap();
    let exp_hi_plus_1 = BigInt::parse("1000000000000000000001").unwrap();
    let exp_lo = BigInt::parse("-1000000000000000000000").unwrap();

    let tiny = NumericValue::decimal(&BigInt::from_i64(9), &exp_lo);
    let big_a = NumericValue::decimal(&BigInt::from_i64(19), &exp_hi);
    let big_b = NumericValue::decimal(&BigInt::from_i64(2), &exp_hi_plus_1);
    let neg_big = NumericValue::decimal(&BigInt::from_i64(-1), &exp_hi_plus_1);

    // 19 * 10^E == 1.9 * 10^(E+1) < 2 * 10^(E+1)
    assert_eq!(compare(&neg_big, &tiny), Ok(Ordering::Less));
    assert_eq!(compare(&tiny, &big_a), Ok(Ordering::Less));
    assert_eq!(compare(&big_a, &big_b), Ok(Ordering::Less));
    assert_eq!(compare(&big_b, &big_a), Ok(Ordering::Greater));
}
