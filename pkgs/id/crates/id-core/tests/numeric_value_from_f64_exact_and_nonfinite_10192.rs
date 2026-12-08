#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::numeric_value::{BigInt, NumericError, NumericValue};

#[test]
fn from_f64_handles_zero_normal_subnormal_and_rejects_non_finite() {
    assert_eq!(
        NumericValue::from_f64(-0.0).unwrap(),
        NumericValue::from_f64(0.0).unwrap()
    );

    let half = NumericValue::from_f64(0.5).unwrap();
    let NumericValue::BinaryFloat(ref bf) = half else {
        panic!("expected BinaryFloat");
    };
    assert!(!bf.is_negative());
    assert_eq!(bf.significand(), &BigInt::from_u64(1));
    assert_eq!(bf.exponent2(), &BigInt::from_i64(-1));

    // Smallest positive subnormal f64 = 1 * 2^-1074
    let min_sub = NumericValue::from_f64(f64::from_bits(1)).unwrap();
    let NumericValue::BinaryFloat(ref sub) = min_sub else {
        panic!("expected BinaryFloat");
    };
    assert_eq!(sub.significand(), &BigInt::from_u64(1));
    assert_eq!(sub.exponent2(), &BigInt::from_i64(-1074));
    assert_eq!(NumericValue::decode(&min_sub.encode()).unwrap(), min_sub);

    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(
            NumericValue::from_f64(bad).unwrap_err(),
            NumericError::NonFinite
        );
    }
}
