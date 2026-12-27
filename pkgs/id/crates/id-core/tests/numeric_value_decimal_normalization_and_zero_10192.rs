#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::numeric_value::{BigInt, KIND_DECIMAL, NumericValue};

#[test]
fn decimal_strips_factors_of_ten_and_collapses_zeros() {
    let d1 = NumericValue::decimal(&BigInt::from_i64(1200), &BigInt::from_i64(-3));
    let d2 = NumericValue::decimal(&BigInt::from_i64(12), &BigInt::from_i64(-1));
    assert_eq!(d1, d2);
    assert_eq!(d1.kind_tag(), KIND_DECIMAL);
    assert!(!d1.is_zero());

    let NumericValue::Decimal(ref dec) = d1 else {
        panic!("expected Decimal");
    };
    assert_eq!(dec.coefficient(), &BigInt::from_i64(12));
    assert_eq!(dec.exponent10(), &BigInt::from_i64(-1));
    assert_eq!(NumericValue::decode(&d1.encode()).unwrap(), d1);

    let zero_pos = NumericValue::decimal(&BigInt::zero(), &BigInt::from_i64(7));
    let zero_neg = NumericValue::decimal(&BigInt::zero(), &BigInt::from_i64(-99));
    assert_eq!(zero_pos, zero_neg);
    assert!(zero_pos.is_zero());
    let NumericValue::Decimal(ref z) = zero_pos else {
        panic!("expected Decimal");
    };
    assert_eq!(z.exponent10(), &BigInt::zero());
}
