//! Complementary array-nesting, unicode-escape, and empty-container
//! property-based tests for `#8794` unique-key JSON gating
//! (`src/checked_json.rs`, Run 247, `2027-01-02T00:22:12Z`).
//!
//! Covers duplicate keys inside objects nested within JSON arrays,
//! distinct array elements sharing identical key names, unicode-escaped
//! duplicate keys (e.g. `\u0061` vs `a`), and empty object/array
//! containers via `id_core::json_unique`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::json_unique::{from_slice_without_duplicate_keys, parse_json_without_duplicate_keys};
use proptest::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ArrayItem {
    id: String,
    count: u64,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ArrayEnvelope {
    items: Vec<ArrayItem>,
    meta: std::collections::BTreeMap<String, i64>,
}

#[test]
fn empty_object_and_empty_containers_round_trip() {
    let empty_obj: std::collections::BTreeMap<String, String> =
        from_slice_without_duplicate_keys(br#"{}"#).unwrap();
    assert!(empty_obj.is_empty());

    let env: ArrayEnvelope =
        from_slice_without_duplicate_keys(br#"{"items":[],"meta":{}}"#).unwrap();
    assert!(env.items.is_empty());
    assert!(env.meta.is_empty());
}

#[test]
fn unicode_escaped_duplicate_key_is_rejected() {
    let raw = r#"{"a":1,"\u0061":2}"#;
    let err = parse_json_without_duplicate_keys(raw)
        .expect_err("unicode-escaped duplicate key must be refused");
    assert!(
        err.to_string().contains('a'),
        "error should name the logical key 'a': {err}"
    );
}

proptest! {
    /// Distinct objects inside a JSON array may share identical key names and
    /// round-trip losslessly through `from_slice_without_duplicate_keys`.
    #[test]
    fn array_elements_with_shared_keys_round_trip(
        ids in prop::collection::vec("[a-zA-Z0-9_-]{0,16}", 0..=16),
        counts in prop::collection::vec(any::<u64>(), 0..=16),
        meta_entries in prop::collection::btree_map("[a-z]{1,8}", any::<i64>(), 0..=8),
    ) {
        let len = ids.len().min(counts.len());
        let items = (0..len)
            .map(|i| ArrayItem {
                id: ids[i].clone(),
                count: counts[i],
            })
            .collect();
        let env = ArrayEnvelope {
            items,
            meta: meta_entries,
        };
        let bytes = serde_json::to_vec(&env).unwrap();
        let decoded: ArrayEnvelope = from_slice_without_duplicate_keys(&bytes).unwrap();
        prop_assert_eq!(decoded, env);
    }

    /// A duplicated key inside an object nested within a JSON array is refused
    /// and the error names that key regardless of element position.
    #[test]
    fn duplicate_key_inside_array_element_is_rejected(
        prefix_len in 0usize..=4usize,
        suffix_len in 0usize..=4usize,
        key in "[a-z][a-z0-9_]{0,12}",
        v1 in any::<i64>(),
        v2 in any::<i64>(),
    ) {
        let mut parts = Vec::with_capacity(prefix_len + 1 + suffix_len);
        for i in 0..prefix_len {
            parts.push(format!(r#"{{"{key}":{i}}}"#));
        }
        parts.push(format!(r#"{{"{key}":{v1},"{key}":{v2}}}"#));
        for i in 0..suffix_len {
            parts.push(format!(r#"{{"{key}":{i}}}"#));
        }
        let raw = format!(r#"{{"items":[{}]}}"#, parts.join(","));
        let err = parse_json_without_duplicate_keys(&raw)
            .expect_err("duplicate key inside array element must fail");
        prop_assert!(
            err.to_string().contains(&key),
            "error did not name key {key:?}: {err}"
        );
    }

    /// Any ASCII letter paired with its `\u00XX` escape in the same object is
    /// rejected as a duplicate key.
    #[test]
    fn ascii_letter_and_unicode_escape_duplicate_rejected(
        ch in b'a'..=b'z',
        v1 in any::<i64>(),
        v2 in any::<i64>(),
    ) {
        let letter = ch as char;
        let raw = format!(r#"{{"{letter}":{v1},"\u00{ch:02x}":{v2}}}"#);
        let err = parse_json_without_duplicate_keys(&raw)
            .expect_err("unicode-escaped duplicate ASCII key must fail");
        prop_assert!(
            err.to_string().contains(letter),
            "error did not name key {letter:?}: {err}"
        );
    }
}
