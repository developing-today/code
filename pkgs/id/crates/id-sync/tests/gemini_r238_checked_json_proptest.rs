//! Complementary property-based audit tests for `#8794` unique-key JSON gating
//! (`src/checked_json.rs`, Run 238, `2027-01-01T15:38:00Z`).
//!
//! `id_sync::checked_json::from_slice_unique` is a `pub(crate)` wrapper over
//! `id_core::json_unique::from_slice_without_duplicate_keys`. These tests
//! focus on boundary edge cases: unicode-escaped key collisions, sibling vs.
//! nested array-object scoping, empty-string keys, full-width `u128`/`i128`
//! limits, and trailing/invalid-UTF-8 wire bytes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::json_unique::{from_slice_without_duplicate_keys, parse_json_without_duplicate_keys};
use id_sync::envelope_net::Reply;
use proptest::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct BoundaryInts {
    wide_u: u128,
    wide_i: i128,
    label: String,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct EmptyKeyMap {
    #[serde(rename = "")]
    empty: i64,
}

fn replies_equal(lhs: &Reply, rhs: &Reply) -> bool {
    match (lhs, rhs) {
        (Reply::Applied, Reply::Applied) | (Reply::Duplicate, Reply::Duplicate) => true,
        (Reply::Refused { message: a }, Reply::Refused { message: b })
        | (Reply::Retry { message: a }, Reply::Retry { message: b }) => a == b,
        _ => false,
    }
}

fn arb_reply() -> impl Strategy<Value = Reply> {
    prop_oneof![
        Just(()).prop_map(|()| Reply::Applied),
        Just(()).prop_map(|()| Reply::Duplicate),
        "[\\s\\S]{0,64}".prop_map(|message| Reply::Refused { message }),
        "[\\s\\S]{0,64}".prop_map(|message| Reply::Retry { message }),
    ]
}

proptest! {
    /// Round-trips every `Reply` variant including whitespace and unicode
    /// message payloads, and verifies unicode-escaped duplicate `"status"` keys
    /// are rejected with the repeated key named in the error.
    #[test]
    fn reply_unicode_round_trip_and_escaped_dup_status(reply in arb_reply()) {
        let encoded = serde_json::to_vec(&reply).unwrap();
        let decoded: Reply = from_slice_without_duplicate_keys(&encoded).unwrap();
        prop_assert!(replies_equal(&reply, &decoded));

        let mut dup = br#"{"\u0073tatus":"applied","#.to_vec();
        dup.extend_from_slice(&encoded[1..]);
        let err = from_slice_without_duplicate_keys::<Reply>(&dup)
            .expect_err("unicode-escaped duplicate status key must fail");
        let msg = err.to_string();
        prop_assert!(msg.contains("status"), "expected key name in error: {msg}");
    }

    /// Sibling objects inside an array may share identical keys, while repeating
    /// a key inside any nested object must fail validation.
    #[test]
    fn array_sibling_keys_allowed_nested_dup_rejected(
        a in any::<i64>(),
        b in any::<i64>(),
        c in any::<i64>(),
    ) {
        let valid = format!(r#"[{{"k":{a}}},{{"k":{b}}}]"#);
        prop_assert!(parse_json_without_duplicate_keys(&valid).is_ok());

        let invalid = format!(r#"[{{"k":{a}}},{{"k":{b},"k":{c}}}]"#);
        let err = parse_json_without_duplicate_keys(&invalid)
            .expect_err("nested duplicate key must be rejected");
        prop_assert!(err.to_string().contains('k'));
    }

    /// Full-width `u128`/`i128` boundaries survive lossless validation and decode.
    #[test]
    fn boundary_wide_integers_round_trip(
        wide_u in prop_oneof![Just(0u128), Just(1u128), Just(u128::MAX), any::<u128>()],
        wide_i in prop_oneof![
            Just(i128::MIN),
            Just(-1i128),
            Just(0i128),
            Just(1i128),
            Just(i128::MAX),
            any::<i128>()
        ],
        label in "[a-zA-Z0-9_-]{0,32}",
    ) {
        let original = BoundaryInts { wide_u, wide_i, label };
        let bytes = serde_json::to_vec(&original).unwrap();
        let decoded: BoundaryInts = from_slice_without_duplicate_keys(&bytes).unwrap();
        prop_assert_eq!(original, decoded);
    }

    /// Empty-string object keys are accepted once and rejected when repeated.
    #[test]
    fn empty_string_key_unique_vs_duplicate(a in any::<i64>(), b in any::<i64>()) {
        let ok_json = format!(r#"{{"":{a}}}"#);
        let parsed: EmptyKeyMap = from_slice_without_duplicate_keys(ok_json.as_bytes()).unwrap();
        prop_assert_eq!(parsed.empty, a);

        let dup_json = format!(r#"{{"":{a},"":{b}}}"#);
        let dup_result =
            from_slice_without_duplicate_keys::<EmptyKeyMap>(dup_json.as_bytes());
        prop_assert!(dup_result.is_err());
    }

    /// Appending arbitrary non-whitespace trailing tokens to valid JSON must fail
    /// without panicking.
    #[test]
    fn trailing_non_whitespace_token_rejected(
        trailer in prop::collection::vec(0x21u8..=0x7eu8, 1..16),
    ) {
        let mut payload = br#"{"status":"applied"}"#.to_vec();
        payload.extend_from_slice(&trailer);
        prop_assert!(from_slice_without_duplicate_keys::<Reply>(&payload).is_err());
    }
}

#[test]
fn invalid_utf8_rejected_without_panic() {
    let invalid = [0xffu8, 0xfe, 0x00, b'{', b'}'];
    // `parse_json_without_duplicate_keys` takes `&str`, so invalid UTF-8 can
    // only reach the byte-oriented typed gate, which must refuse it.
    assert!(from_slice_without_duplicate_keys::<serde_json::Value>(&invalid).is_err());
}
