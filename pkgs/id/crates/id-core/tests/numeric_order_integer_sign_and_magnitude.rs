#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cmp::Ordering;

use id_core::numeric_order::compare;
use id_core::numeric_value::{BigInt, NumericValue};

#[test]
fn integers_order_negatives_then_zero_then_positives_including_bigints() {
    let ordered = [
        NumericValue::integer(BigInt::parse("-10000000000000000000000000000000000000000").unwrap()),
        NumericValue::integer(BigInt::from_i128(i128::MIN)),
        NumericValue::integer(BigInt::parse("-1000000000000000000000000000000").unwrap()),
        NumericValue::integer(BigInt::from_i64(-10)),
        NumericValue::integer(BigInt::from_i64(-2)),
        NumericValue::integer(BigInt::from_i64(-1)),
        NumericValue::integer(BigInt::zero()),
        NumericValue::integer(BigInt::from_i64(1)),
        NumericValue::integer(BigInt::from_i64(2)),
        NumericValue::integer(BigInt::from_i64(10)),
        NumericValue::integer(BigInt::parse("1000000000000000000000000000000").unwrap()),
        NumericValue::integer(BigInt::from_i128(i128::MAX)),
        NumericValue::integer(BigInt::parse("10000000000000000000000000000000000000000").unwrap()),
    ];

    for i in 0..ordered.len() {
        assert_eq!(compare(&ordered[i], &ordered[i]), Ok(Ordering::Equal));
        for j in (i + 1)..ordered.len() {
            assert_eq!(compare(&ordered[i], &ordered[j]), Ok(Ordering::Less));
            assert_eq!(compare(&ordered[j], &ordered[i]), Ok(Ordering::Greater));
        }
    }
}
