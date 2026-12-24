#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cmp::Ordering;

use id_core::numeric_order::compare;
use id_core::numeric_value::{BigInt, NumericValue};

fn dec(c: i64, e: i64) -> NumericValue {
    NumericValue::decimal(&BigInt::from_i64(c), &BigInt::from_i64(e))
}

#[test]
fn decimals_order_correctly_across_signs_scales_and_left_aligned_digits() {
    let ordered = [
        dec(-15, 0),   // -15
        dec(-125, -1), // -12.5
        dec(-12, 0),   // -12
        dec(-1, -5),   // -0.00001
        dec(0, 0),     // 0
        dec(1, -5),    // 0.00001
        dec(12, -1),   // 1.2
        dec(121, -2),  // 1.21
        dec(125, -2),  // 1.25
        dec(13, -1),   // 1.3
        dec(12, 0),    // 12
    ];

    for i in 0..ordered.len() {
        assert_eq!(compare(&ordered[i], &ordered[i]), Ok(Ordering::Equal));
        for j in (i + 1)..ordered.len() {
            assert_eq!(compare(&ordered[i], &ordered[j]), Ok(Ordering::Less));
            assert_eq!(compare(&ordered[j], &ordered[i]), Ok(Ordering::Greater));
        }
    }
}

#[test]
fn equivalent_unnormalized_decimals_compare_equal() {
    assert_eq!(compare(&dec(100, -2), &dec(1, 0)), Ok(Ordering::Equal));
    assert_eq!(compare(&dec(-50, 1), &dec(-5, 2)), Ok(Ordering::Equal));
    assert_eq!(compare(&dec(0, 99), &dec(0, -99)), Ok(Ordering::Equal));
}
