//! Property-based tests for `id_sync::envelope_net` (#4406, #21548).
//!
//! Run 150 (`gemini-id-sync-audit-r150`) producer-authored test suite.

use id_sync::envelope_net::{ENVELOPE_ALPN, Reply};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn proptest_reply_json_roundtrip_and_status_tag(
        variant in 0u8..4u8,
        message in "[a-zA-Z0-9 _.:/-]{0,64}",
    ) {
        prop_assert_eq!(ENVELOPE_ALPN, b"/id-envelope/1");

        let reply = match variant {
            0 => Reply::Applied,
            1 => Reply::Duplicate,
            2 => Reply::Refused {
                message: message.clone(),
            },
            _ => Reply::Retry {
                message: message.clone(),
            },
        };

        let Ok(encoded) = serde_json::to_vec(&reply) else {
            prop_assert!(false, "Reply serialization must succeed");
            return Ok(());
        };
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(&encoded) else {
            prop_assert!(false, "serialized Reply must be valid JSON");
            return Ok(());
        };
        let status = value.get("status").and_then(serde_json::Value::as_str);

        let Ok(decoded) = serde_json::from_slice::<Reply>(&encoded) else {
            prop_assert!(false, "Reply deserialization must succeed");
            return Ok(());
        };

        match (variant, status, decoded) {
            (0, Some("applied"), Reply::Applied) => {}
            (1, Some("duplicate"), Reply::Duplicate) => {}
            (2, Some("refused"), Reply::Refused { message: got }) => {
                prop_assert_eq!(got, message);
            }
            (3, Some("retry"), Reply::Retry { message: got }) => {
                prop_assert_eq!(got, message);
            }
            other => {
                prop_assert!(false, "unexpected Reply round-trip mismatch: {other:?}");
            }
        }
    }

    #[test]
    fn proptest_reply_rejects_unknown_status_and_missing_message(
        unknown_status in "[a-z_]{1,24}"
            .prop_filter("must not match known status tags", |s| {
                !matches!(s.as_str(), "applied" | "duplicate" | "refused" | "retry")
            }),
        is_retry in any::<bool>(),
    ) {
        let unknown_json = serde_json::json!({ "status": unknown_status });
        let Ok(unknown_bytes) = serde_json::to_vec(&unknown_json) else {
            prop_assert!(false, "serializing unknown status JSON must succeed");
            return Ok(());
        };
        prop_assert!(serde_json::from_slice::<Reply>(&unknown_bytes).is_err());

        // Refused and Retry require a `message` field.
        let tag = if is_retry { "retry" } else { "refused" };
        let missing_msg = serde_json::json!({ "status": tag });
        let Ok(missing_bytes) = serde_json::to_vec(&missing_msg) else {
            prop_assert!(false, "serializing missing-message JSON must succeed");
            return Ok(());
        };
        prop_assert!(serde_json::from_slice::<Reply>(&missing_bytes).is_err());
    }

    #[test]
    fn proptest_reply_decode_never_panics_on_arbitrary_bytes(
        raw in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        // Arbitrary bytes either fail cleanly or decode into a valid Reply that re-encodes.
        if let Ok(decoded) = serde_json::from_slice::<Reply>(&raw) {
            prop_assert!(serde_json::to_vec(&decoded).is_ok());
        }
    }
}
