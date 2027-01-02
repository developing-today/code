//! Complementary escaped-string lookalike, empty-key, and depth-3 nesting
//! property-based tests for `#8794` unique-key JSON gating
//! (`src/checked_json.rs`, Run 250, `2027-01-02T03:21:16Z`).
//!
//! Covers JSON string values containing escaped duplicate-key lookalikes
//! (which must decode cleanly without false positives), empty-string `""`
//! object keys (allowed once, rejected when duplicated), and depth-3
//! array-in-object-in-array duplicate key rejection via `id_core::json_unique`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::json_unique::{from_slice_without_duplicate_keys, parse_json_without_duplicate_keys};
use proptest::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct PayloadNote {
    body: String,
    tag: String,
}

#[test]
fn empty_string_key_allowed_once_and_rejected_when_duplicated() {
    let single = r#"{"":1,"other":2}"#;
    assert!(parse_json_without_duplicate_keys(single).is_ok());

    let dup = r#"{"":1,"":2}"#;
    assert!(parse_json_without_duplicate_keys(dup).is_err());
}

proptest! {
    /// String values whose contents look like JSON objects with duplicate keys
    /// (with escaped quotes and backslashes) must round-trip cleanly without
    /// triggering false duplicate-key rejections.
    #[test]
    fn duplicate_key_lookalike_inside_string_value_round_trips(
        key in "[a-z][a-z0-9_]{0,10}",
        v1 in any::<i64>(),
        v2 in any::<i64>(),
        tag in "[a-zA-Z0-9_-]{0,16}",
    ) {
        let fake_dup = format!(r#"{{"{key}":{v1},"{key}":{v2}}}"#);
        let note = PayloadNote {
            body: fake_dup,
            tag,
        };
        let bytes = serde_json::to_vec(&note).unwrap();
        let decoded: PayloadNote = from_slice_without_duplicate_keys(&bytes).unwrap();
        prop_assert_eq!(decoded, note);
    }

    /// A duplicate key nested 3 levels deep inside alternating arrays and
    /// objects is still rejected and named in the error.
    #[test]
    fn depth_three_duplicate_key_is_rejected(
        key in "[a-z][a-z0-9_]{0,10}",
        v1 in any::<i64>(),
        v2 in any::<i64>(),
    ) {
        let valid = format!(r#"{{"outer":[{{"mid":[{{"{key}":{v1}}}]}}]}}"#);
        prop_assert!(parse_json_without_duplicate_keys(&valid).is_ok());

        let invalid = format!(r#"{{"outer":[{{"mid":[{{"{key}":{v1},"{key}":{v2}}}]}}]}}"#);
        let err = parse_json_without_duplicate_keys(&invalid)
            .expect_err("depth-3 duplicate key must be rejected");
        prop_assert!(
            err.to_string().contains(&key),
            "error did not name key {key:?}: {err}"
        );
    }
}
