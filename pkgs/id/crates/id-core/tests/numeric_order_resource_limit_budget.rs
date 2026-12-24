#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::numeric_order::compare_with;
use id_core::numeric_value::{BigInt, NumericError, NumericLimits, NumericValue};

#[test]
fn compare_with_enforces_budget_on_integer_decimal_and_binary_float_fields() {
    let tight = NumericLimits {
        max_magnitude_bytes: 2,
    };
    let ok_int = NumericValue::integer(BigInt::from_u64(1));
    let over_int = NumericValue::integer(BigInt::from_be_magnitude(false, &[1, 2, 3]));
    assert_eq!(
        compare_with(&over_int, &ok_int, tight),
        Err(NumericError::ResourceLimit {
            field: "integer",
            len: 3,
            limit: 2,
        })
    );

    let over_dec_exp = NumericValue::decimal(
        &BigInt::from_i64(1),
        &BigInt::from_be_magnitude(false, &[1, 2, 3, 4]),
    );
    assert_eq!(
        compare_with(&ok_int, &over_dec_exp, tight),
        Err(NumericError::ResourceLimit {
            field: "exponent10",
            len: 4,
            limit: 2,
        })
    );

    let over_bin_sig = NumericValue::binary_float(
        false,
        &BigInt::from_be_magnitude(false, &[1, 2, 3]),
        &BigInt::zero(),
    )
    .unwrap();
    assert_eq!(
        compare_with(&over_bin_sig, &ok_int, tight),
        Err(NumericError::ResourceLimit {
            field: "significand",
            len: 3,
            limit: 2,
        })
    );
}
