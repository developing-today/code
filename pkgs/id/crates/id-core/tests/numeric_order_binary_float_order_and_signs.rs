#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cmp::Ordering;

use id_core::numeric_order::compare;
use id_core::numeric_value::{BigInt, NumericValue};

fn bf(neg: bool, sig: u64, exp: i64) -> NumericValue {
    NumericValue::binary_float(neg, &BigInt::from_u64(sig), &BigInt::from_i64(exp)).unwrap()
}

#[test]
fn binary_floats_order_by_sign_then_effective_bit_length_then_msb_bits() {
    let ordered = [
        bf(true, 3, 0),   // -3
        bf(true, 5, -1),  // -2.5
        bf(true, 1, 0),   // -1
        bf(true, 1, -3),  // -0.125
        bf(false, 0, 0),  // 0
        bf(false, 1, -3), // 0.125
        bf(false, 1, 0),  // 1
        bf(false, 5, -2), // 1.25 (1.01_2)
        bf(false, 3, -1), // 1.5  (1.1_2)
        bf(false, 7, -2), // 1.75 (1.11_2)
        bf(false, 1, 1),  // 2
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
fn equivalent_unnormalized_binary_floats_compare_equal() {
    assert_eq!(
        compare(&bf(false, 4, -2), &bf(false, 1, 0)),
        Ok(Ordering::Equal)
    );
    assert_eq!(
        compare(&bf(true, 0, 10), &bf(false, 0, -5)),
        Ok(Ordering::Equal)
    );
}
