//! Property-based tests for [`id_sync::announcement_relay`] invariants.
//!
//! Covers [`RelaySinks`] URL validation, trailing-slash normalization, duplicate
//! detection, invalid scheme/host/query/fragment/whitespace rejection, the
//! canonical [`DEVELOPING_TODAY_RELAY`] endpoint, and [`PublishReport`]
//! aggregation invariants across arbitrary [`SinkOutcome`] vectors.

use id_sync::announcement_relay::{
    DEVELOPING_TODAY_RELAY, PublishReport, RelaySinks, SinkOutcome,
};
use proptest::prelude::*;

fn ascii_label_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(b'a'..=b'z', 1..=12)
        .prop_map(|bytes| bytes.into_iter().map(char::from).collect())
}

fn valid_url_strategy() -> impl Strategy<Value = String> {
    (
        prop_oneof![Just("http://"), Just("https://")],
        ascii_label_strategy(),
        ascii_label_strategy(),
        prop::option::of(ascii_label_strategy()),
    )
        .prop_map(|(scheme, host, tld, seg)| match seg {
            Some(path) => format!("{scheme}{host}.{tld}/{path}"),
            None => format!("{scheme}{host}.{tld}"),
        })
}

fn sink_outcome_strategy() -> impl Strategy<Value = SinkOutcome> {
    prop_oneof![
        Just(SinkOutcome::Accepted),
        Just(SinkOutcome::Stale),
        (400u16..600u16, ascii_label_strategy())
            .prop_map(|(status, message)| SinkOutcome::Refused { status, message }),
        ascii_label_strategy().prop_map(|error| SinkOutcome::Unreachable { error }),
    ]
}

proptest! {
    #[test]
    fn relay_sinks_accepts_unique_valid_urls_and_trims_trailing_slashes(
        urls in prop::collection::btree_set(valid_url_strategy(), 0..=8),
        slash_counts in prop::collection::vec(0usize..=4, 8),
    ) {
        let mut raw = Vec::with_capacity(urls.len());
        let mut expected = Vec::with_capacity(urls.len());
        for (base, count) in urls.into_iter().zip(slash_counts) {
            let extra = "/".repeat(count);
            raw.push(format!("{base}{extra}"));
            expected.push(base);
        }

        let Ok(sinks) = RelaySinks::new(raw) else {
            return Err(TestCaseError::fail("unique valid relay URLs should be accepted"));
        };
        prop_assert_eq!(sinks.bases(), expected.as_slice());
    }

    #[test]
    fn relay_sinks_rejects_duplicates_after_trailing_slash_normalization(
        base in valid_url_strategy(),
        slashes_a in 0usize..=4,
        slashes_b in 0usize..=4,
    ) {
        let first = format!("{base}{}", "/".repeat(slashes_a));
        let second = format!("{base}{}", "/".repeat(slashes_b));
        prop_assert!(RelaySinks::new([first, second]).is_err());
    }

    #[test]
    fn relay_sinks_rejects_query_fragment_or_whitespace(
        base in valid_url_strategy(),
        suffix in ascii_label_strategy(),
        bad_sep in prop_oneof![Just("?"), Just("#"), Just(" "), Just("\t"), Just("\n")],
    ) {
        let malformed = format!("{base}{bad_sep}{suffix}");
        prop_assert!(RelaySinks::new([malformed]).is_err());
    }

    #[test]
    fn relay_sinks_rejects_non_http_schemes_and_missing_hosts(
        scheme in prop_oneof![Just("ftp://"), Just("ws://"), Just("wss://"), Just("file://"), Just("")],
        host in ascii_label_strategy(),
    ) {
        let bad_scheme = format!("{scheme}{host}.example");
        prop_assert!(RelaySinks::new([bad_scheme]).is_err());
        prop_assert!(RelaySinks::new(["https://"]).is_err());
        prop_assert!(RelaySinks::new(["http://"]).is_err());
        prop_assert!(RelaySinks::new(["https:///leading-slash"]).is_err());
    }

    #[test]
    fn publish_report_flags_match_outcome_membership(
        entries in prop::collection::vec((valid_url_strategy(), sink_outcome_strategy()), 0..=16),
    ) {
        let expected_succeeded = entries
            .iter()
            .any(|(_, outcome)| matches!(outcome, SinkOutcome::Accepted));
        let expected_contested = entries
            .iter()
            .any(|(_, outcome)| matches!(outcome, SinkOutcome::Stale));

        let report = PublishReport { outcomes: entries };
        prop_assert_eq!(report.succeeded(), expected_succeeded);
        prop_assert_eq!(report.contested(), expected_contested);
    }
}

#[test]
fn developing_today_relay_constant_is_valid_normalized_sink() {
    let result = RelaySinks::new([DEVELOPING_TODAY_RELAY]);
    assert!(result.is_ok());
    if let Ok(sinks) = result {
        assert_eq!(sinks.bases(), &[DEVELOPING_TODAY_RELAY.to_owned()]);
    }
}
