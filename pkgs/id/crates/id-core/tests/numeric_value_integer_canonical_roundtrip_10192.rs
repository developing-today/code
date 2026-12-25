#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::numeric_value::{BigInt, KIND_INTEGER, NumericValue};

#[test]
fn integer_values_roundtrip_canonically_across_scales() {
    let cases = [
        BigInt::zero(),
        BigInt::from_i64(-1),
        BigInt::from_i128(i128::MIN),
        BigInt::from_i128(i128::MAX),
        BigInt::parse("-99999999999999999999999999999999999999999999").unwrap(),
    ];

    for bigint in cases {
        let val = NumericValue::integer(bigint.clone());
        assert_eq!(val.kind_tag(), KIND_INTEGER);
        assert_eq!(val.is_zero(), bigint.is_zero());

        let wire = val.encode();
        let decoded = NumericValue::decode(&wire).unwrap();
        assert_eq!(decoded, val);
        assert_eq!(decoded.encode(), wire);
    }
}
