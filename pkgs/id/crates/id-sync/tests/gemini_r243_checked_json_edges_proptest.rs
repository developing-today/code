//! Complementary edge-case property-based tests for `#8794` unique-key JSON
//! gating (`src/checked_json.rs`, Run 243, `2027-01-01T20:39:57Z`).
//!
//! Focuses on boolean/null/number scalar edge values, leading/trailing JSON
//! whitespace tolerance, duplicate keys across non-adjacent positions, and
//! deeply nested valid-vs-duplicate object validation via
//! `id_core::json_unique`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::json_unique::{from_slice_without_duplicate_keys, parse_json_without_duplicate_keys};
use proptest::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ScalarRecord {
    flag: bool,
    opt: Option<i64>,
    count: u64,
}

#[test]
fn non_adjacent_duplicate_key_is_rejected() {
    let raw = br#"{"a":1,"b":2,"c":3,"a":4}"#;
    let err = parse_json_without_duplicate_keys(raw)
        .expect_err("non-adjacent duplicate key must fail");
    assert!(err.to_string().contains('a'));
}

proptest! {
    /// Leading and trailing RFC 8259 whitespace around a unique-key object
    /// decodes identically to the trimmed bytes.
    #[test]
    fn rfc8259_whitespace_padding_round_trips(
        flag in any::<bool>(),
        opt in proptest::option::of(any::<i64>()),
        count in prop_oneof![Just(0u64), Just(u64::MAX), any::<u64>()],
        lead_ws in "[ \\t\\r\\n]{0,8}",
        trail_ws in "[ \\t\\r\\n]{0,8}",
    ) {
        let rec = ScalarRecord { flag, opt, count };
        let core_json = serde_json::to_string(&rec).unwrap();
        let padded = format!("{lead_ws}{core_json}{trail_ws}");
        let decoded: ScalarRecord =
            from_slice_without_duplicate_keys(padded.as_bytes()).unwrap();
        prop_assert_eq!(rec, decoded);
    }

    /// Valid nested objects with identical key names at different nesting
    /// depths are accepted, while duplicating a key within the inner object
    /// is refused.
    #[test]
    fn nested_shadowing_allowed_same_scope_dup_refused(
        outer in any::<i64>(),
        inner_a in any::<i64>(),
        inner_b in any::<i64>(),
    ) {
        let valid = format!(r#"{{"v":{outer},"child":{{"v":{inner_a}}}}}"#);
        prop_assert!(parse_json_without_duplicate_keys(valid.as_bytes()).is_ok());

        let invalid = format!(r#"{{"v":{outer},"child":{{"v":{inner_a},"v":{inner_b}}}}}"#);
        let err = parse_json_without_duplicate_keys(invalid.as_bytes())
            .expect_err("inner duplicate key must fail");
        prop_assert!(err.to_string().contains('v'));
    }

    /// Arbitrary truncation of a valid JSON object must return `Err` without panicking.
    #[test]
    fn truncated_object_rejected_without_panic(
        flag in any::<bool>(),
        count in any::<u64>(),
        cut_ratio in 0usize..100usize,
    ) {
        let rec = ScalarRecord { flag, opt: Some(42), count };
        let bytes = serde_json::to_vec(&rec).unwrap();
        let cut = (bytes.len() * cut_ratio) / 100;
        if cut < bytes.len() {
            prop_assert!(from_slice_without_duplicate_keys::<ScalarRecord>(&bytes[..cut]).is_err());
        }
    }
}
