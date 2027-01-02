//! Property-based tests for `id_sync::checked_json` (`id_core::json_unique`)
//! covering array-nested objects, unicode-escaped duplicate keys, sibling key
//! reuse, and trailing-bytes rejection (Refs #8794).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::json_unique::from_slice_without_duplicate_keys;
use proptest::prelude::*;
use serde_json::Value;

proptest! {
    #[test]
    fn duplicate_key_inside_array_element_object_is_rejected(
        key in "[a-z][a-z0-9_]{0,15}",
        v1 in any::<i64>(),
        v2 in any::<i64>(),
    ) {
        let raw = format!(r#"[{{"ok":1}},{{"{key}":{v1},"{key}":{v2}}}]"#);
        let err = from_slice_without_duplicate_keys::<Value>(raw.as_bytes()).unwrap_err();
        let rendered = format!("{err:#}");
        prop_assert!(
            rendered.contains(&key),
            "expected error to mention duplicate key {key:?}, got: {rendered}"
        );
    }

    #[test]
    fn sibling_objects_in_array_may_reuse_same_key(
        key in "[a-z][a-z0-9_]{0,15}",
        v1 in any::<i64>(),
        v2 in any::<i64>(),
    ) {
        let raw = format!(r#"[{{"{key}":{v1}}},{{"{key}":{v2}}}]"#);
        let parsed: Value = from_slice_without_duplicate_keys(raw.as_bytes()).unwrap();
        let arr = parsed.as_array().unwrap();
        prop_assert_eq!(arr.len(), 2);
        prop_assert_eq!(arr[0].get(&key).and_then(Value::as_i64), Some(v1));
        prop_assert_eq!(arr[1].get(&key).and_then(Value::as_i64), Some(v2));
    }

    #[test]
    fn unicode_escaped_duplicate_key_is_rejected(
        ch in b'a'..=b'z',
        v1 in any::<i64>(),
        v2 in any::<i64>(),
    ) {
        let plain = ch as char;
        let raw = format!(r#"{{"{plain}":{v1},"\u{ch:04x}":{v2}}}"#);
        let err = from_slice_without_duplicate_keys::<Value>(raw.as_bytes()).unwrap_err();
        let rendered = format!("{err:#}");
        prop_assert!(
            rendered.contains(plain),
            "expected error to mention escaped duplicate key {plain:?}, got: {rendered}"
        );
    }

    #[test]
    fn trailing_non_whitespace_bytes_after_valid_object_are_rejected(
        key in "[a-z][a-z0-9_]{0,15}",
        v1 in any::<i64>(),
        garbage in "[a-zA-Z0-9_{}\\[\\]]{1,16}",
    ) {
        let raw = format!(r#"{{"{key}":{v1}}} {garbage}"#);
        prop_assert!(from_slice_without_duplicate_keys::<Value>(raw.as_bytes()).is_err());
    }
}
