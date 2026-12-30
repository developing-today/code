//! Property-based tests for [`id_sync::envelope_net::Reply`] and [`ENVELOPE_ALPN`]
//! (`Refs #29141`).
//!
//! Covers serde JSON tagged-enum round-trip fidelity, snake_case `status` tag
//! discrimination, rejection of unknown or malformed status tags, and ALPN stability.

use id_sync::envelope_net::{ENVELOPE_ALPN, Reply};
use proptest::prelude::*;
use serde_json::Value;

fn arb_message() -> impl Strategy<Value = String> {
    "[\\x20-\\x7e]{0,96}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn unit_replies_roundtrip_with_exact_snake_case_status_tags(
        is_duplicate in any::<bool>(),
    ) {
        let reply = if is_duplicate {
            Reply::Duplicate
        } else {
            Reply::Applied
        };
        let expected_tag = if is_duplicate { "duplicate" } else { "applied" };

        let encoded = serde_json::to_vec(&reply)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        let json_val: Value = serde_json::from_slice(&encoded)
            .map_err(|err| TestCaseError::fail(format!("parse json value failed: {err}")))?;
        prop_assert_eq!(json_val.get("status").and_then(Value::as_str), Some(expected_tag));

        let decoded: Reply = serde_json::from_slice(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        if is_duplicate {
            prop_assert!(matches!(decoded, Reply::Duplicate));
        } else {
            prop_assert!(matches!(decoded, Reply::Applied));
        }
    }

    #[test]
    fn refused_and_retry_roundtrip_preserving_arbitrary_messages(
        is_retry in any::<bool>(),
        message in arb_message(),
    ) {
        let reply = if is_retry {
            Reply::Retry { message: message.clone() }
        } else {
            Reply::Refused { message: message.clone() }
        };
        let expected_tag = if is_retry { "retry" } else { "refused" };

        let encoded = serde_json::to_vec(&reply)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        let json_val: Value = serde_json::from_slice(&encoded)
            .map_err(|err| TestCaseError::fail(format!("parse json value failed: {err}")))?;
        prop_assert_eq!(json_val.get("status").and_then(Value::as_str), Some(expected_tag));
        prop_assert_eq!(json_val.get("message").and_then(Value::as_str), Some(message.as_str()));

        let decoded: Reply = serde_json::from_slice(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        match (is_retry, decoded) {
            (true, Reply::Retry { message: got }) => prop_assert_eq!(got, message),
            (false, Reply::Refused { message: got }) => prop_assert_eq!(got, message),
            (_, other) => {
                return Err(TestCaseError::fail(format!("unexpected decoded reply: {other:?}")));
            }
        }
    }

    #[test]
    fn unknown_status_tags_and_missing_messages_are_rejected(
        bad_tag in "[a-z_]{1,20}",
    ) {
        prop_assume!(!matches!(
            bad_tag.as_str(),
            "applied" | "duplicate" | "refused" | "retry"
        ));
        let unknown = serde_json::json!({ "status": bad_tag, "message": "x" });
        prop_assert!(serde_json::from_value::<Reply>(unknown).is_err());

        let missing_refused_msg = serde_json::json!({ "status": "refused" });
        prop_assert!(serde_json::from_value::<Reply>(missing_refused_msg).is_err());

        let missing_retry_msg = serde_json::json!({ "status": "retry" });
        prop_assert!(serde_json::from_value::<Reply>(missing_retry_msg).is_err());
    }

    #[test]
    fn envelope_alpn_constant_is_version_1_ascii(_dummy in 0u8..1u8) {
        prop_assert_eq!(ENVELOPE_ALPN, b"/id-envelope/1");
        prop_assert!(ENVELOPE_ALPN.is_ascii());
    }
}
