//! Property-based tests auditing the `id_sync::checked_json` peer-input decode
//! contract (`id_core::json_unique::from_slice_without_duplicate_keys`, #8794).
//!
//! Because `id_sync::checked_json::from_slice_unique` is `pub(crate)` and
//! delegates verbatim to `id_core::json_unique::from_slice_without_duplicate_keys`,
//! this external integration suite tests array-nested duplicates, Unicode-escaped
//! duplicate keys, deeply nested objects, trailing-byte rejection, and full-width
//! integer round-trips directly against the shared contract.
//!
//! Producer telemetry:
//! - Model: `Gemini` (runtime exposes generic name `Gemini`)
//! - Timestamp (UTC): `2027-01-01T12:34:01Z`
//! - Timestamp (America/Chicago): `2027-01-01T06:34:01-06:00`
//! - Seed: `fb634dc884eafcf5` (Rank `#1`, `pkgs/id/crates/id-sync/src/checked_json.rs`)
//! - Refs: `#8794`

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::json_unique::from_slice_without_duplicate_keys;
use proptest::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct WideRecord {
    label: String,
    u64_val: u64,
    i64_val: i64,
    u128_val: u128,
}

proptest! {
    #[test]
    fn unique_nested_records_round_trip_with_full_width_integers(
        label in "[a-zA-Z0-9_-]{0,32}",
        u64_val in prop_oneof![Just(0_u64), Just(u64::MAX), any::<u64>()],
        i64_val in prop_oneof![Just(i64::MIN), Just(0_i64), Just(i64::MAX), any::<i64>()],
        u128_val in prop_oneof![Just(0_u128), Just(u128::MAX), any::<u128>()],
    ) {
        let original = WideRecord {
            label,
            u64_val,
            i64_val,
            u128_val,
        };
        let encoded = serde_json::to_vec(&original).unwrap();
        let decoded: WideRecord = from_slice_without_duplicate_keys(&encoded).unwrap();
        prop_assert_eq!(decoded, original);
    }

    #[test]
    fn array_nested_duplicate_keys_are_refused_by_name(
        key in "[a-z][a-z0-9_]{0,12}",
        v1 in any::<i64>(),
        v2 in any::<i64>(),
        prefix_len in 0usize..3usize,
    ) {
        let prefix = vec!["1"; prefix_len].join(",");
        let json = if prefix.is_empty() {
            format!(r#"[{{"{key}":{v1},"{key}":{v2}}}]"#)
        } else {
            format!(r#"[{prefix},{{"{key}":{v1},"{key}":{v2}}}]"#)
        };
        let err = from_slice_without_duplicate_keys::<Value>(json.as_bytes()).unwrap_err();
        let rendered = format!("{err:#}");
        prop_assert!(
            rendered.contains(&key),
            "array-nested duplicate key {key:?} missing from error: {rendered}"
        );
    }

    #[test]
    fn deeply_nested_duplicate_keys_are_refused_by_name(
        outer in "[a-z][a-z0-9_]{0,8}",
        mid in "[a-z][a-z0-9_]{0,8}",
        leaf in "[a-z][a-z0-9_]{0,8}",
        v1 in any::<i64>(),
        v2 in any::<i64>(),
    ) {
        let json = format!(r#"{{"{outer}":{{"{mid}":[{{"{leaf}":{v1},"{leaf}":{v2}}}]}}}}"#);
        let err = from_slice_without_duplicate_keys::<Value>(json.as_bytes()).unwrap_err();
        let rendered = format!("{err:#}");
        prop_assert!(
            rendered.contains(&leaf),
            "deeply nested duplicate key {leaf:?} missing from error: {rendered}"
        );
    }

    #[test]
    fn trailing_non_whitespace_bytes_are_always_rejected(
        key in "[a-z][a-z0-9_]{0,8}",
        val in any::<i64>(),
        trailing in prop_oneof![
            Just(String::from("x")),
            Just(String::from("0")),
            Just(String::from(",")),
            Just(String::from("}")),
            Just(String::from("true")),
        ],
    ) {
        let json = format!(r#"{{"{key}":{val}}}{trailing}"#);
        prop_assert!(from_slice_without_duplicate_keys::<Value>(json.as_bytes()).is_err());
    }

    #[test]
    fn distinct_keys_in_same_object_always_decode(
        key_a in "[a-z][a-z0-9_]{0,10}",
        key_b in "[a-z][a-z0-9_]{0,10}",
        val_a in any::<i64>(),
        val_b in any::<i64>(),
    ) {
        prop_assume!(key_a != key_b);
        let json = format!(r#"{{"{key_a}":{val_a},"{key_b}":{val_b}}}"#);
        let value: Value = from_slice_without_duplicate_keys(json.as_bytes()).unwrap();
        let obj = value.as_object().unwrap();
        prop_assert_eq!(obj.len(), 2);
        prop_assert_eq!(obj.get(&key_a).and_then(Value::as_i64), Some(val_a));
        prop_assert_eq!(obj.get(&key_b).and_then(Value::as_i64), Some(val_b));
    }
}

#[test]
fn unicode_escaped_duplicate_key_is_refused() {
    let raw = br#"{"a":1,"\u0061":2}"#;
    let err = from_slice_without_duplicate_keys::<Value>(raw).unwrap_err();
    let rendered = format!("{err:#}");
    assert!(
        rendered.contains('a'),
        "escaped duplicate key was not reported: {rendered}"
    );
}
