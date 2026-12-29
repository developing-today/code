//! Property-based audit tests for [`id_sync::announcement_relay`] (run 20261229-171544).
//!
//! Covers `RelaySinks::new` URL normalization, trailing-slash stripping, order
//! preservation, duplicate detection, and scheme/host/query/fragment/whitespace
//! rejection; plus `PublishReport::succeeded` and `PublishReport::contested`
//! invariants across arbitrary `SinkOutcome` vectors.
//!
//! Refs #10706, #4406.

use id_sync::announcement_relay::{
    DEVELOPING_TODAY_RELAY, PublishReport, RelaySinks, SinkOutcome,
};
use proptest::prelude::*;

fn sink_outcome_strategy() -> impl Strategy<Value = SinkOutcome> {
    prop_oneof![
        Just(SinkOutcome::Accepted),
        Just(SinkOutcome::Stale),
        (400u16..=599u16, "[a-z0-9 _-]{0,24}")
            .prop_map(|(status, message)| SinkOutcome::Refused { status, message }),
        "[a-z0-9 _-]{0,24}".prop_map(|error| SinkOutcome::Unreachable { error }),
    ]
}

proptest! {
    #[test]
    fn relay_sinks_normalizes_trailing_slashes_preserves_order_and_rejects_dups(
        hosts in prop::collection::btree_set("[a-z0-9]{1,10}\\.example\\.net", 0..=6),
        use_https in any::<bool>(),
        slashes in 0usize..=4,
    ) {
        let scheme = if use_https { "https://" } else { "http://" };
        let trailing = "/".repeat(slashes);
        let raw_bases: Vec<String> = hosts
            .iter()
            .map(|host| format!("{scheme}{host}/pkarr{trailing}"))
            .collect();
        let expected: Vec<String> = hosts
            .iter()
            .map(|host| format!("{scheme}{host}/pkarr"))
            .collect();

        let sinks = RelaySinks::new(raw_bases)
            .map_err(|err| TestCaseError::fail(format!("RelaySinks::new failed: {err}")))?;
        prop_assert_eq!(sinks.bases(), expected.as_slice());

        // Listing the same normalized base twice (even with different trailing slash counts) fails.
        if let Some(first) = expected.first() {
            let dup = RelaySinks::new([first.clone(), format!("{first}/")]);
            prop_assert!(dup.is_err());
        }
    }

    #[test]
    fn relay_sinks_rejects_invalid_schemes_queries_fragments_and_whitespace(
        host in "[a-z0-9]{1,10}\\.example\\.net",
        bad_suffix in prop_oneof![
            Just("?foo=1"),
            Just("#frag"),
            Just(" extra"),
            Just("/path?q=1"),
            Just("/path#h"),
        ],
    ) {
        let bad_url = format!("https://{host}{bad_suffix}");
        prop_assert!(RelaySinks::new([bad_url]).is_err());

        let non_http = format!("ftp://{host}/pkarr");
        prop_assert!(RelaySinks::new([non_http]).is_err());
    }

    #[test]
    fn publish_report_succeeded_and_contested_match_outcome_predicates(
        outcomes in prop::collection::vec(("[a-z0-9.-]{1,16}", sink_outcome_strategy()), 0..=12),
    ) {
        let expected_succeeded = outcomes
            .iter()
            .any(|(_, outcome)| *outcome == SinkOutcome::Accepted);
        let expected_contested = outcomes
            .iter()
            .any(|(_, outcome)| *outcome == SinkOutcome::Stale);

        let report = PublishReport { outcomes };
        prop_assert_eq!(report.succeeded(), expected_succeeded);
        prop_assert_eq!(report.contested(), expected_contested);
    }
}

#[test]
fn default_relay_constant_is_accepted_by_relay_sinks() -> Result<(), String> {
    let sinks = RelaySinks::new([DEVELOPING_TODAY_RELAY])
        .map_err(|err| format!("default relay rejected: {err}"))?;
    assert_eq!(sinks.bases(), &[DEVELOPING_TODAY_RELAY.to_owned()]);

    let empty = RelaySinks::new(Vec::<String>::new())
        .map_err(|err| format!("empty relay list rejected: {err}"))?;
    assert!(empty.bases().is_empty());

    assert!(RelaySinks::new(["https://"]).is_err());
    assert!(RelaySinks::new(["http:///path"]).is_err());
    Ok(())
}
