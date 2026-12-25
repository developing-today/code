#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::numeric_value::{BigInt, KIND_BINARY_FLOAT, NumericError, NumericValue};

#[test]
fn binary_float_strips_powers_of_two_collapses_zero_and_rejects_negative_significand() {
    let f1 = NumericValue::binary_float(true, &BigInt::from_u64(12), &BigInt::from_i64(0)).unwrap();
    let f2 = NumericValue::binary_float(true, &BigInt::from_u64(3), &BigInt::from_i64(2)).unwrap();
    assert_eq!(f1, f2);
    assert_eq!(f1.kind_tag(), KIND_BINARY_FLOAT);

    let NumericValue::BinaryFloat(ref bf) = f1 else {
        panic!("expected BinaryFloat");
    };
    assert!(bf.is_negative());
    assert_eq!(bf.significand(), &BigInt::from_u64(3));
    assert_eq!(bf.exponent2(), &BigInt::from_i64(2));
    assert_eq!(NumericValue::decode(&f1.encode()).unwrap(), f1);

    let neg_zero =
        NumericValue::binary_float(true, &BigInt::zero(), &BigInt::from_i64(-5)).unwrap();
    let pos_zero =
        NumericValue::binary_float(false, &BigInt::zero(), &BigInt::from_i64(5)).unwrap();
    assert_eq!(neg_zero, pos_zero);
    assert!(neg_zero.is_zero());

    assert_eq!(
        NumericValue::binary_float(false, &BigInt::from_i64(-3), &BigInt::zero()).unwrap_err(),
        NumericError::NegativeSignificand
    );
}
