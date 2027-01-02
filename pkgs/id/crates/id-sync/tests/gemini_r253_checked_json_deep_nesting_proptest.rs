#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based tests for `id_sync::checked_json` unique-key JSON decoding.
//!
//! Exercises the underlying `id_core::json_unique::from_slice_without_duplicate_keys`
//! contract across arbitrary nesting depths, arrays of sibling objects,
//! full-width nested integers, and whitespace/formatting invariance.
//! Refs #8794.

use id_core::json_unique::from_slice_without_duplicate_keys;
use proptest::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct NestedWide {
    tag: String,
    inner: InnerWide,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct InnerWide {
    signed_128: i128,
    unsigned_128: u128,
    signed_64: i64,
    unsigned_64: u64,
}

proptest! {
    #[test]
    fn arbitrary_depth_nested_objects_accept_unique_and_reject_leaf_duplicate(
        depth in 1_usize..=12,
        wrapper_key in "[a-z][a-z0-9_]{0,10}",
        leaf_key in "[a-z][a-z0-9_]{0,12}",
        v1 in any::<i64>(),
        v2 in any::<i64>(),
    ) {
        let mut unique_json = format!(r#"{{"{leaf_key}":{v1}}}"#);
        let mut dup_json = format!(r#"{{"{leaf_key}":{v1},"{leaf_key}":{v2}}}"#);
        for _ in 0..depth {
            unique_json = format!(r#"{{"{wrapper_key}":{unique_json}}}"#);
            dup_json = format!(r#"{{"{wrapper_key}":{dup_json}}}"#);
        }

        let parsed: serde_json::Value =
            from_slice_without_duplicate_keys(unique_json.as_bytes())
                .expect("unique nested object must decode");
        let expected: serde_json::Value = serde_json::from_str(&unique_json).unwrap();
        prop_assert_eq!(parsed, expected);

        let err = from_slice_without_duplicate_keys::<serde_json::Value>(dup_json.as_bytes())
            .expect_err("duplicate leaf key at any depth must fail");
        let rendered = format!("{err:#}");
        prop_assert!(
            rendered.contains(&leaf_key),
            "error did not name duplicated leaf key {leaf_key:?}: {rendered}"
        );
    }

    #[test]
    fn sibling_objects_in_array_may_share_keys_but_duplicate_within_element_fails(
        key in "[a-z][a-z0-9_]{0,12}",
        values in prop::collection::vec(any::<i64>(), 1..=8),
        poison_idx_raw in any::<usize>(),
        dup_val in any::<i64>(),
    ) {
        let valid_elems: Vec<String> = values
            .iter()
            .map(|v| format!(r#"{{"{key}":{v}}}"#))
            .collect();
        let valid_array = format!("[{}]", valid_elems.join(","));
        let decoded: Vec<serde_json::Value> =
            from_slice_without_duplicate_keys(valid_array.as_bytes())
                .expect("sibling objects sharing a key name must decode");
        prop_assert_eq!(decoded.len(), values.len());

        let poison_idx = poison_idx_raw % values.len();
        let mut poisoned_elems = valid_elems;
        poisoned_elems[poison_idx] = format!(r#"{{"{key}":{v},"{key}":{dup_val}}}"#, v = values[poison_idx]);
        let poisoned_array = format!("[{}]", poisoned_elems.join(","));
        let err = from_slice_without_duplicate_keys::<Vec<serde_json::Value>>(
            poisoned_array.as_bytes(),
        )
        .expect_err("duplicate key inside array element must fail");
        let rendered = format!("{err:#}");
        prop_assert!(
            rendered.contains(&key),
            "error did not name duplicated element key {key:?}: {rendered}"
        );
    }

    #[test]
    fn nested_full_width_integers_and_pretty_formatting_round_trip(
        tag in "[a-zA-Z0-9_-]{0,24}",
        signed_128 in prop_oneof![Just(i128::MIN), Just(0_i128), Just(i128::MAX), any::<i128>()],
        unsigned_128 in prop_oneof![Just(0_u128), Just(u128::MAX), any::<u128>()],
        signed_64 in prop_oneof![Just(i64::MIN), Just(0_i64), Just(i64::MAX), any::<i64>()],
        unsigned_64 in prop_oneof![Just(0_u64), Just(u64::MAX), any::<u64>()],
        pad_spaces in 0_usize..=6,
    ) {
        let payload = NestedWide {
            tag,
            inner: InnerWide {
                signed_128,
                unsigned_128,
                signed_64,
                unsigned_64,
            },
        };
        let compact = serde_json::to_vec(&payload).unwrap();
        let pretty = serde_json::to_vec_pretty(&payload).unwrap();

        let from_compact: NestedWide = from_slice_without_duplicate_keys(&compact).unwrap();
        let from_pretty: NestedWide = from_slice_without_duplicate_keys(&pretty).unwrap();
        prop_assert_eq!(&from_compact, &payload);
        prop_assert_eq!(&from_pretty, &payload);

        let pad = " ".repeat(pad_spaces);
        let padded_dup = format!(r#"{pad}{{"k":1,"k":2}}{pad}"#);
        prop_assert!(from_slice_without_duplicate_keys::<serde_json::Value>(padded_dup.as_bytes()).is_err());
    }
}
