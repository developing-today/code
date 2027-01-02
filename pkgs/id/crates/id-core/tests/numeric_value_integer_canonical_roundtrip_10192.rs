//! ABI.md boundary audit (Run 249, `2027-01-01T14:23:10Z` / `2027-01-01T08:23:10-0600`).
//!
//! This Rust integration test exercises `id_core::numeric_value` canonical integer
//! roundtrips entirely in native host space and does not export or call any
//! Wasm32 guest symbols (`plaza_*` in `pkgs/id/examples/roc-world/ABI.md` or
//! `web_*` in `pkgs/id/examples/roc-web-wasm/ABI.md`), nor the 3-callback native
//! stdio host ABI (`roc_init`, `roc_update`, `roc_view` in
//! `pkgs/id/examples/roc-stdio/platform.roc`).
//!
//! Audit result: no ABI signature, layout, ownership, or error-code drift found.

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
