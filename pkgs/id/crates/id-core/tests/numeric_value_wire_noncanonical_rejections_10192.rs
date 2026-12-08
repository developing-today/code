#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::numeric_value::{
    KIND_BINARY_FLOAT, KIND_DECIMAL, KIND_INTEGER, NumericError, NumericValue, PAYLOAD_VERSION,
    SIGN_NEGATIVE, SIGN_NON_NEGATIVE,
};

fn raw_bigint(sign: u8, mag: &[u8]) -> Vec<u8> {
    let mut out = vec![sign];
    out.extend_from_slice(&(mag.len() as u64).to_be_bytes());
    out.extend_from_slice(mag);
    out
}

#[test]
fn rejects_leading_zero_negative_zero_and_unnormalized_decimal_or_float() {
    // Leading zero byte in integer magnitude
    let mut lead_zero = vec![PAYLOAD_VERSION, KIND_INTEGER];
    lead_zero.extend_from_slice(&raw_bigint(SIGN_NON_NEGATIVE, &[0x00, 0x01]));
    assert_eq!(
        NumericValue::decode(&lead_zero).unwrap_err(),
        NumericError::LeadingZero("integer")
    );

    // Negative zero integer
    let mut neg_zero = vec![PAYLOAD_VERSION, KIND_INTEGER];
    neg_zero.extend_from_slice(&raw_bigint(SIGN_NEGATIVE, &[]));
    assert_eq!(
        NumericValue::decode(&neg_zero).unwrap_err(),
        NumericError::NegativeZero
    );

    // Decimal coefficient divisible by 10 (10e0)
    let mut unstripped_dec = vec![PAYLOAD_VERSION, KIND_DECIMAL];
    unstripped_dec.extend_from_slice(&raw_bigint(SIGN_NON_NEGATIVE, &[10]));
    unstripped_dec.extend_from_slice(&raw_bigint(SIGN_NON_NEGATIVE, &[]));
    assert_eq!(
        NumericValue::decode(&unstripped_dec).unwrap_err(),
        NumericError::NonCanonical("decimal coefficient is divisible by ten")
    );

    // Decimal zero with nonzero exponent (0e1)
    let mut bad_dec_zero = vec![PAYLOAD_VERSION, KIND_DECIMAL];
    bad_dec_zero.extend_from_slice(&raw_bigint(SIGN_NON_NEGATIVE, &[]));
    bad_dec_zero.extend_from_slice(&raw_bigint(SIGN_NON_NEGATIVE, &[1]));
    assert_eq!(
        NumericValue::decode(&bad_dec_zero).unwrap_err(),
        NumericError::NonCanonical("decimal zero has a nonzero exponent")
    );

    // Binary float with even nonzero significand (4 * 2^0)
    let mut even_flt = vec![PAYLOAD_VERSION, KIND_BINARY_FLOAT, SIGN_NON_NEGATIVE];
    even_flt.extend_from_slice(&raw_bigint(SIGN_NON_NEGATIVE, &[4]));
    even_flt.extend_from_slice(&raw_bigint(SIGN_NON_NEGATIVE, &[]));
    assert_eq!(
        NumericValue::decode(&even_flt).unwrap_err(),
        NumericError::NonCanonical("binary float significand is even")
    );

    // Negative zero binary float
    let mut neg_zero_flt = vec![PAYLOAD_VERSION, KIND_BINARY_FLOAT, SIGN_NEGATIVE];
    neg_zero_flt.extend_from_slice(&raw_bigint(SIGN_NON_NEGATIVE, &[]));
    neg_zero_flt.extend_from_slice(&raw_bigint(SIGN_NON_NEGATIVE, &[]));
    assert_eq!(
        NumericValue::decode(&neg_zero_flt).unwrap_err(),
        NumericError::NegativeZero
    );
}
