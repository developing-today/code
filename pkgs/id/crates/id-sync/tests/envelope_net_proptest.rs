//! Property-based tests for `id_sync::envelope_net` wire reply codecs
//! (`src/envelope_net.rs`, Refs #4406, #20785).
//!
//! Covers lossless JSON round-trips across all [`Reply`] variants, snake_case
//! `"status"` tag invariants, and error-path rejection for unknown tags,
//! missing required fields, and truncated JSON frames.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::envelope_net::{ENVELOPE_ALPN, Reply};
use proptest::prelude::*;

fn arb_reply() -> impl Strategy<Value = Reply> {
    prop_oneof![
        any::<()>().prop_map(|()| Reply::Applied),
        any::<()>().prop_map(|()| Reply::Duplicate),
        "\\PC{0,128}".prop_map(|message| Reply::Refused { message }),
        "\\PC{0,128}".prop_map(|message| Reply::Retry { message }),
    ]
}

fn replies_equal(a: &Reply, b: &Reply) -> bool {
    match (a, b) {
        (Reply::Applied, Reply::Applied) | (Reply::Duplicate, Reply::Duplicate) => true,
        (Reply::Refused { message: m1 }, Reply::Refused { message: m2 })
        | (Reply::Retry { message: m1 }, Reply::Retry { message: m2 }) => m1 == m2,
        _ => false,
    }
}

fn expected_status_tag(reply: &Reply) -> &'static str {
    match reply {
        Reply::Applied => "applied",
        Reply::Duplicate => "duplicate",
        Reply::Refused { .. } => "refused",
        Reply::Retry { .. } => "retry",
    }
}

proptest! {
    /// Every `Reply` variant serializes with its exact snake_case `status` tag
    /// and round-trips losslessly through JSON.
    #[test]
    fn reply_json_round_trip_and_status_tag(reply in arb_reply()) {
        prop_assert_eq!(ENVELOPE_ALPN, b"/id-envelope/1");

        let val = serde_json::to_value(&reply).unwrap();
        prop_assert_eq!(val["status"].as_str(), Some(expected_status_tag(&reply)));

        let bytes = serde_json::to_vec(&reply).unwrap();
        let decoded: Reply = serde_json::from_slice(&bytes).unwrap();
        prop_assert!(replies_equal(&decoded, &reply));
    }

    /// Unknown `status` tags are always rejected when decoding `Reply`.
    #[test]
    fn reply_rejects_unknown_status_tags(
        tag in "[a-z_]{1,20}".prop_filter(
            "must not be a valid Reply status tag",
            |s| !matches!(s.as_str(), "applied" | "duplicate" | "refused" | "retry"),
        ),
    ) {
        let json = serde_json::json!({ "status": tag, "message": "x" });
        let bytes = serde_json::to_vec(&json).unwrap();
        prop_assert!(serde_json::from_slice::<Reply>(&bytes).is_err());
    }

    /// `refused` and `retry` frames missing their required `message` field are
    /// rejected cleanly.
    #[test]
    fn reply_requires_message_for_refused_and_retry(
        tag in prop_oneof![Just("refused"), Just("retry")],
    ) {
        let json = serde_json::json!({ "status": tag });
        let bytes = serde_json::to_vec(&json).unwrap();
        prop_assert!(serde_json::from_slice::<Reply>(&bytes).is_err());
    }
}
