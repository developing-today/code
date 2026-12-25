//! Integration oracle verifying that `from_slice_without_duplicate_keys`
//! decodes typed structs containing `u128::MAX` and `i128::MIN` losslessly.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::json_unique::from_slice_without_duplicate_keys;

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
struct WideRecord {
    max_u: u128,
    min_i: i128,
}

#[test]
fn typed_slice_decode_preserves_u128_and_i128_extremes() {
    let raw = br#"{"max_u":340282366920938463463374607431768211455,"min_i":-170141183460469231731687303715884105728}"#;
    let decoded: WideRecord =
        from_slice_without_duplicate_keys(raw).expect("decode full-width integers");

    assert_eq!(decoded.max_u, u128::MAX);
    assert_eq!(decoded.min_i, i128::MIN);
}
