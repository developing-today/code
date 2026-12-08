#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::numeric_value::{
    BigInt, DEFAULT_MAX_MAGNITUDE_BYTES, KIND_BINARY_FLOAT, KIND_DECIMAL, KIND_INTEGER,
    NumericValue, PAYLOAD_VERSION, SIGN_NEGATIVE, SIGN_NON_NEGATIVE, TYPE_NUMERIC,
};

#[test]
fn numeric_kinds_never_coerce_into_each_other() {
    assert_eq!(TYPE_NUMERIC, "id-value/numeric/v1");
    assert_eq!(PAYLOAD_VERSION, 0x01);
    assert_eq!(KIND_INTEGER, 0x00);
    assert_eq!(KIND_DECIMAL, 0x01);
    assert_eq!(KIND_BINARY_FLOAT, 0x02);
    assert_eq!(SIGN_NON_NEGATIVE, 0x00);
    assert_eq!(SIGN_NEGATIVE, 0x01);
    assert_eq!(DEFAULT_MAX_MAGNITUDE_BYTES, 1 << 20);

    let int_one = NumericValue::integer(BigInt::from_i64(1));
    let dec_one = NumericValue::decimal(&BigInt::from_i64(1), &BigInt::zero());
    let flt_one = NumericValue::binary_float(false, &BigInt::from_u64(1), &BigInt::zero()).unwrap();

    assert_ne!(int_one, dec_one);
    assert_ne!(int_one, flt_one);
    assert_ne!(dec_one, flt_one);
    assert_ne!(int_one.encode(), dec_one.encode());
    assert_ne!(dec_one.encode(), flt_one.encode());
}
