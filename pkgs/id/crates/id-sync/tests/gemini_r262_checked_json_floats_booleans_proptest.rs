//! Property-based tests for `id_sync::checked_json` (`id_core::json_unique`)
//! covering finite floats, booleans, options, mixed-type duplicate keys, and
//! malformed numeric tokens (Refs #8794).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::json_unique::from_slice_without_duplicate_keys;
use proptest::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct MixedScalarPayload {
    flag: bool,
    ratio: f64,
    note: Option<String>,
}

proptest! {
    #[test]
    fn finite_floats_booleans_and_options_match_serde_json(
        flag in any::<bool>(),
        mantissa in -1_000_000_i64..=1_000_000_i64,
        scale in prop_oneof![Just(1.0_f64), Just(0.5_f64), Just(0.25_f64), Just(0.125_f64)],
        note in proptest::option::of("[a-zA-Z0-9 _.-]{0,32}"),
    ) {
        let ratio = (mantissa as f64) * scale;
        prop_assume!(ratio.is_finite());

        let original = MixedScalarPayload { flag, ratio, note };
        let bytes = serde_json::to_vec(&original).unwrap();

        let checked: MixedScalarPayload = from_slice_without_duplicate_keys(&bytes).unwrap();
        let plain: MixedScalarPayload = serde_json::from_slice(&bytes).unwrap();
        prop_assert_eq!(checked, plain);
    }

    #[test]
    fn mixed_type_duplicate_keys_are_always_rejected(
        key in "[a-z][a-z0-9_]{0,12}",
        first in prop_oneof![Just("true"), Just("false"), Just("null"), Just("42"), Just(r#""txt""#)],
        second in prop_oneof![Just("[]"), Just("{}"), Just("0"), Just("true"), Just(r#""alt""#)],
    ) {
        let raw = format!(r#"{{"{key}":{first},"{key}":{second}}}"#);
        let err = from_slice_without_duplicate_keys::<Value>(raw.as_bytes()).unwrap_err();
        let rendered = format!("{err:#}");
        prop_assert!(
            rendered.contains(&key),
            "expected error to name duplicate key {key:?}, got: {rendered}"
        );
    }

    #[test]
    fn non_standard_and_leading_zero_numbers_are_rejected(
        key in "[a-z][a-z0-9_]{0,12}",
        bad_num in prop_oneof![
            Just("NaN"),
            Just("Infinity"),
            Just("-Infinity"),
            Just("01"),
            Just("+1"),
            Just(".5"),
        ],
    ) {
        let raw = format!(r#"{{"{key}":{bad_num}}}"#);
        prop_assert!(from_slice_without_duplicate_keys::<Value>(raw.as_bytes()).is_err());
    }
}
