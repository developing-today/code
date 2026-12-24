#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::numeric_value::{
    BigInt, KIND_INTEGER, NumericError, NumericLimits, NumericValue, PAYLOAD_VERSION,
    SIGN_NON_NEGATIVE,
};

#[test]
fn decode_with_enforces_exact_magnitude_budget_and_error_code() {
    let four_byte = NumericValue::integer(BigInt::from_be_magnitude(false, &[1, 2, 3, 4]));
    let wire = four_byte.encode();

    assert_eq!(
        NumericValue::decode_with(
            &wire,
            NumericLimits {
                max_magnitude_bytes: 4
            }
        )
        .unwrap(),
        four_byte
    );

    let err = NumericValue::decode_with(
        &wire,
        NumericLimits {
            max_magnitude_bytes: 3,
        },
    )
    .unwrap_err();
    assert_eq!(
        err,
        NumericError::ResourceLimit {
            field: "integer",
            len: 4,
            limit: 3,
        }
    );
    assert_eq!(err.code(), "resource_limit");

    // Declared length exceeding budget fails before reading payload bytes.
    let mut huge_header = vec![PAYLOAD_VERSION, KIND_INTEGER, SIGN_NON_NEGATIVE];
    huge_header.extend_from_slice(&(1_000_000_000u64).to_be_bytes());
    let huge_err = NumericValue::decode_with(
        &huge_header,
        NumericLimits {
            max_magnitude_bytes: 64,
        },
    )
    .unwrap_err();
    assert_eq!(huge_err.code(), "resource_limit");
}
