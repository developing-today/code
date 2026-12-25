#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cmp::Ordering;

use id_core::numeric_order::compare;
use id_core::numeric_value::{BigInt, NumericValue};

#[test]
fn huge_binary_exponents_compare_without_materializing_powers_of_two() {
    let e = BigInt::parse("1000000000000000000000").unwrap();
    let e_plus_1 = BigInt::parse("1000000000000000000001").unwrap();
    let e_neg = BigInt::parse("-1000000000000000000000").unwrap();

    let tiny = NumericValue::binary_float(false, &BigInt::from_u64(3), &e_neg).unwrap();
    // 3 * 2^e = 1.5 * 2^(e+1) vs 1 * 2^(e+1)
    let smaller = NumericValue::binary_float(false, &BigInt::from_u64(1), &e_plus_1).unwrap();
    let larger = NumericValue::binary_float(false, &BigInt::from_u64(3), &e).unwrap();

    assert_eq!(compare(&tiny, &smaller), Ok(Ordering::Less));
    assert_eq!(compare(&smaller, &larger), Ok(Ordering::Less));
    assert_eq!(compare(&larger, &smaller), Ok(Ordering::Greater));
}
