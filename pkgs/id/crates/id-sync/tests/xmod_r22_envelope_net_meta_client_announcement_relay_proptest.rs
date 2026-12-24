#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based contract tests for `envelope_net`, `meta_client`,
//! and `announcement_relay` (Run 22, `id-sync`).
//!
//! Refs #1617, Refs #1761, Refs #4406, Refs #8794, Refs #10706, Refs #18843.

use id_sync::announcement_relay::{
    DEVELOPING_TODAY_RELAY, PublishReport, RelaySinks, SinkOutcome,
};
use id_sync::envelope_net::{ENVELOPE_ALPN, Reply};
use id_sync::meta_client::{MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, expect_ok};
use id_sync::protocol::MetaResponse;
use proptest::prelude::*;

fn arb_sink_outcome() -> impl Strategy<Value = SinkOutcome> {
    prop_oneof![
        Just(SinkOutcome::Accepted),
        Just(SinkOutcome::Stale),
        (400u16..600u16, "[a-z0-9 ]{0,16}").prop_map(|(status, message)| SinkOutcome::Refused {
            status,
            message,
        }),
        "[a-z0-9 ]{1,16}".prop_map(|error| SinkOutcome::Unreachable { error }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `envelope_net::Reply` serializes with its tagged snake_case `status` schema and
    /// round-trips losslessly across all four variants.
    #[test]
    fn envelope_net_reply_serde_roundtrip(
        kind in 0u8..4u8,
        msg in "[a-zA-Z0-9 _:-]{0,64}",
    ) {
        let reply = match kind {
            0 => Reply::Applied,
            1 => Reply::Duplicate,
            2 => Reply::Refused { message: msg.clone() },
            _ => Reply::Retry { message: msg.clone() },
        };
        let json = serde_json::to_string(&reply).expect("serialize Reply");
        let decoded: Reply = serde_json::from_str(&json).expect("deserialize Reply");
        match (kind, decoded) {
            (0, Reply::Applied) => prop_assert!(json.contains("\"applied\"")),
            (1, Reply::Duplicate) => prop_assert!(json.contains("\"duplicate\"")),
            (2, Reply::Refused { message }) => {
                prop_assert!(json.contains("\"refused\""));
                prop_assert_eq!(message, msg);
            }
            (3, Reply::Retry { message }) => {
                prop_assert!(json.contains("\"retry\""));
                prop_assert_eq!(message, msg);
            }
            _ => prop_assert!(false, "Reply variant changed across serde round-trip"),
        }
        prop_assert!(!ENVELOPE_ALPN.is_empty());
    }

    /// `meta_client::expect_ok` converts `MetaResponse::Error` into `Err` preserving the message
    /// and validates the crate's response cap and timeout constants.
    #[test]
    fn meta_client_expect_ok_maps_error_variant(msg in "[a-zA-Z0-9 _:-]{1,64}") {
        let err = expect_ok(MetaResponse::Error {
            message: msg.clone(),
        });
        prop_assert!(err.is_err());
        if let Err(e) = err {
            prop_assert!(e.to_string().contains(&msg));
        }
        prop_assert!(MAX_RESPONSE_BYTES >= 1024 * 1024);
        prop_assert!(META_RESPONSE_TIMEOUT.as_secs() > 0);
    }

    /// `RelaySinks::new` normalizes trailing slashes, rejects duplicates, non-HTTP(S) schemes,
    /// queries, fragments, and whitespace; `PublishReport::succeeded` and `contested` match
    /// existential predicates over `outcomes`.
    #[test]
    fn announcement_relay_sinks_validation_and_publish_report(
        hosts in prop::collection::btree_set("[a-z]{2,10}", 0..=6),
        outcomes in prop::collection::vec(arb_sink_outcome(), 0..=8),
    ) {
        let urls: Vec<String> = hosts
            .iter()
            .map(|h| format!("https://{h}.example.net/pkarr/"))
            .collect();
        let sinks = RelaySinks::new(urls.clone()).expect("valid unique https relay urls");
        prop_assert_eq!(sinks.bases().len(), hosts.len());
        for base in sinks.bases() {
            prop_assert!(!base.ends_with('/'));
        }

        // Default developing-today relay constant must always be accepted.
        prop_assert!(RelaySinks::new([DEVELOPING_TODAY_RELAY]).is_ok());

        // Duplicates (even differing only by trailing slash) must be rejected.
        if let Some(first) = hosts.iter().next() {
            let dup = vec![
                format!("https://{first}.example.net/pkarr"),
                format!("https://{first}.example.net/pkarr/"),
            ];
            prop_assert!(RelaySinks::new(dup).is_err());
            prop_assert!(RelaySinks::new([format!("ftp://{first}.example.net/pkarr")]).is_err(), "condition must hold");
            prop_assert!(RelaySinks::new([format!("https://{first}.example.net/pkarr?x=1")]).is_err(), "condition must hold");
            prop_assert!(RelaySinks::new([format!("https://{first}.example.net/pkarr#frag")]).is_err(), "condition must hold");
            prop_assert!(RelaySinks::new([format!("https://{first}.example.net/p karr")]).is_err(), "condition must hold");
        }

        let expected_succeeded = outcomes.iter().any(|o| *o == SinkOutcome::Accepted);
        let expected_contested = outcomes.iter().any(|o| *o == SinkOutcome::Stale);
        let report = PublishReport {
            outcomes: outcomes
                .into_iter()
                .enumerate()
                .map(|(i, o)| (format!("https://r{i}.example.net"), o))
                .collect(),
        };
        prop_assert_eq!(report.succeeded(), expected_succeeded);
        prop_assert_eq!(report.contested(), expected_contested);
    }
}
