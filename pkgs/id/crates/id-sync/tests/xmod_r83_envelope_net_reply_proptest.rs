//! Integration property-based tests for [`id_sync::envelope_net`].
//!
//! Audited slice: `pkgs/id/crates/id-sync/src/envelope_net.rs` (Run 83, `#23`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::envelope_net::{ENVELOPE_ALPN, Reply};
use proptest::prelude::*;

fn reply_strategy() -> impl Strategy<Value = Reply> {
    prop_oneof![
        Just(0u8).prop_map(|_| Reply::Applied),
        Just(1u8).prop_map(|_| Reply::Duplicate),
        "\\PC{0,128}".prop_map(|message| Reply::Refused { message }),
        "\\PC{0,128}".prop_map(|message| Reply::Retry { message }),
    ]
}

#[test]
fn envelope_alpn_matches_v1_wire_protocol() {
    assert_eq!(ENVELOPE_ALPN, b"/id-envelope/1");
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// `Reply` JSON serialization emits the exact snake_case `"status"` tag
    /// and round-trips every variant and arbitrary UTF-8 message losslessly.
    #[test]
    fn reply_json_roundtrip_preserves_status_tag_and_message(reply in reply_strategy()) {
        let value = serde_json::to_value(&reply).unwrap();
        let expected_tag = match &reply {
            Reply::Applied => "applied",
            Reply::Duplicate => "duplicate",
            Reply::Refused { .. } => "refused",
            Reply::Retry { .. } => "retry",
        };
        prop_assert_eq!(value.get("status").and_then(|v| v.as_str()), Some(expected_tag));

        let bytes = serde_json::to_vec(&reply).unwrap();
        let decoded: Reply = serde_json::from_slice(&bytes).unwrap();

        match (&reply, &decoded) {
            (Reply::Applied, Reply::Applied) | (Reply::Duplicate, Reply::Duplicate) => {}
            (Reply::Refused { message: a }, Reply::Refused { message: b })
            | (Reply::Retry { message: a }, Reply::Retry { message: b }) => {
                prop_assert_eq!(a, b);
            }
            _ => prop_assert!(false, "decoded Reply variant mismatch: {reply:?} vs {decoded:?}"),
        }
    }

    /// Unknown `"status"` tags and `refused`/`retry` frames missing `"message"`
    /// are deterministically rejected during deserialization.
    #[test]
    fn reply_rejects_unknown_status_tags_and_missing_messages(
        bad_status in "[a-z_]{1,24}".prop_filter(
            "must not be a valid Reply status",
            |s| !matches!(s.as_str(), "applied" | "duplicate" | "refused" | "retry"),
        ),
    ) {
        let unknown = serde_json::json!({ "status": bad_status }).to_string();
        prop_assert!(serde_json::from_str::<Reply>(&unknown).is_err());

        prop_assert!(serde_json::from_str::<Reply>(r#"{"status":"refused"}"#).is_err(), "expected the asserted condition to hold");
        prop_assert!(serde_json::from_str::<Reply>(r#"{"status":"retry"}"#).is_err(), "expected the asserted condition to hold");
    }

    /// `Debug` formatting of every `Reply` variant is non-empty and names the
    /// variant without panicking on arbitrary UTF-8 messages.
    #[test]
    fn reply_debug_format_names_variant(reply in reply_strategy()) {
        let rendered = format!("{reply:?}");
        let expected_name = match &reply {
            Reply::Applied => "Applied",
            Reply::Duplicate => "Duplicate",
            Reply::Refused { .. } => "Refused",
            Reply::Retry { .. } => "Retry",
        };
        prop_assert!(rendered.contains(expected_name));
    }
}
