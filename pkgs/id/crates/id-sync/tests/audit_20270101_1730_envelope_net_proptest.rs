//! Property-based tests for `id_sync::envelope_net` `Reply` codec and ALPN.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_sync::envelope_net::{ENVELOPE_ALPN, Reply};
use proptest::prelude::*;

#[test]
fn envelope_alpn_matches_v1_contract() {
    assert_eq!(ENVELOPE_ALPN, b"/id-envelope/1");
}

proptest! {
    #[test]
    fn reply_unit_variants_round_trip_with_exact_status_tag(is_applied in prop::bool::ANY) {
        let reply = if is_applied {
            Reply::Applied
        } else {
            Reply::Duplicate
        };
        let expected_tag = if is_applied { "applied" } else { "duplicate" };

        let json = serde_json::to_string(&reply).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let value: serde_json::Value =
            serde_json::from_str(&json).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(
            value.get("status").and_then(serde_json::Value::as_str),
            Some(expected_tag)
        );

        let decoded: Reply =
            serde_json::from_str(&json).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let decoded_is_expected = matches!(
            (is_applied, &decoded),
            (true, Reply::Applied) | (false, Reply::Duplicate)
        );
        prop_assert!(decoded_is_expected);
    }

    #[test]
    fn reply_message_variants_round_trip_losslessly(
        is_refused in prop::bool::ANY,
        message in ".*",
    ) {
        let reply = if is_refused {
            Reply::Refused {
                message: message.clone(),
            }
        } else {
            Reply::Retry {
                message: message.clone(),
            }
        };
        let expected_tag = if is_refused { "refused" } else { "retry" };

        let json = serde_json::to_string(&reply).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let value: serde_json::Value =
            serde_json::from_str(&json).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(
            value.get("status").and_then(serde_json::Value::as_str),
            Some(expected_tag)
        );

        let decoded: Reply =
            serde_json::from_str(&json).map_err(|e| TestCaseError::fail(e.to_string()))?;
        match decoded {
            Reply::Refused { message: m } if is_refused => prop_assert_eq!(m, message),
            Reply::Retry { message: m } if !is_refused => prop_assert_eq!(m, message),
            other => prop_assert!(false, "unexpected decoded variant: {other:?}"),
        }
    }

    #[test]
    fn reply_rejects_unknown_status_tags(
        tag in "[a-z_]{1,24}".prop_filter("unknown status tag", |s| {
            !matches!(s.as_str(), "applied" | "duplicate" | "refused" | "retry")
        }),
    ) {
        let raw = format!(r#"{{"status":"{tag}"}}"#);
        prop_assert!(serde_json::from_str::<Reply>(&raw).is_err());
    }
}
