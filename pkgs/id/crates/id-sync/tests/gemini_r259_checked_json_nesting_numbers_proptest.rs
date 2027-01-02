//! Property-based tests for `id_sync::checked_json` (`id_core::json_unique`)
//! covering deep object nesting, full-width integer boundaries, and primitive
//! parity with `serde_json::from_slice` (Refs #8794).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::json_unique::from_slice_without_duplicate_keys;
use proptest::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WideNumbers {
    u64_edge: u64,
    i64_edge: i64,
    u128_edge: u128,
    i128_edge: i128,
}

proptest! {
    #[test]
    fn deep_unique_nesting_decodes_and_deepest_duplicate_is_rejected(
        depth in 1_usize..=24_usize,
        leaf_key in "[a-z][a-z0-9_]{0,12}",
        v1 in any::<i64>(),
        v2 in any::<i64>(),
    ) {
        let mut unique_json = String::new();
        let mut dup_json = String::new();
        for level in 0..depth {
            let prefix = format!(r#"{{"n{level}":"#);
            unique_json.push_str(&prefix);
            dup_json.push_str(&prefix);
        }
        unique_json.push_str(&format!(r#"{{"{leaf_key}":{v1}}}"#));
        dup_json.push_str(&format!(r#"{{"{leaf_key}":{v1},"{leaf_key}":{v2}}}"#));
        for _ in 0..depth {
            unique_json.push('}');
            dup_json.push('}');
        }

        let ok_val: Value = from_slice_without_duplicate_keys(unique_json.as_bytes()).unwrap();
        let std_val: Value = serde_json::from_slice(unique_json.as_bytes()).unwrap();
        prop_assert_eq!(ok_val, std_val);

        let err = from_slice_without_duplicate_keys::<Value>(dup_json.as_bytes()).unwrap_err();
        let rendered = format!("{err:#}");
        prop_assert!(
            rendered.contains(&leaf_key),
            "expected error to name deepest duplicate key {leaf_key:?}, got: {rendered}"
        );
    }

    #[test]
    fn full_width_128bit_integers_round_trip_losslessly(
        u64_edge in prop_oneof![Just(0_u64), Just(u64::MAX), any::<u64>()],
        i64_edge in prop_oneof![Just(i64::MIN), Just(0_i64), Just(i64::MAX), any::<i64>()],
        u128_edge in prop_oneof![Just(0_u128), Just(u128::MAX), any::<u128>()],
        i128_edge in prop_oneof![Just(i128::MIN), Just(0_i128), Just(i128::MAX), any::<i128>()],
    ) {
        let original = WideNumbers {
            u64_edge,
            i64_edge,
            u128_edge,
            i128_edge,
        };
        let bytes = serde_json::to_vec(&original).unwrap();
        let decoded: WideNumbers = from_slice_without_duplicate_keys(&bytes).unwrap();
        prop_assert_eq!(decoded, original);
    }

    #[test]
    fn empty_containers_and_primitives_match_serde_json(
        flag in any::<bool>(),
        num in any::<i64>(),
        text in "[a-zA-Z0-9 _-]{0,32}",
    ) {
        let samples = [
            "null".to_owned(),
            flag.to_string(),
            num.to_string(),
            serde_json::to_string(&text).unwrap(),
            "{}".to_owned(),
            "[]".to_owned(),
            r#"{"a":{},"b":[]}"#.to_owned(),
        ];
        for sample in samples {
            let checked: Value = from_slice_without_duplicate_keys(sample.as_bytes()).unwrap();
            let plain: Value = serde_json::from_slice(sample.as_bytes()).unwrap();
            prop_assert_eq!(checked, plain);
        }
    }
}
