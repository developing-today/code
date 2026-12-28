//! Property-based tests for `id_sync::announcement_relay`.
//!
//! Covers `RelaySinks::new` URL validation, trailing-slash normalization,
//! post-normalization duplicate rejection, invalid scheme/query/fragment/space
//! rejection, and `PublishReport::{succeeded, contested}` predicate invariants.
//!
//! Refs #4406, #10706.

use id_sync::announcement_relay::{
    DEVELOPING_TODAY_RELAY, PublishReport, RelaySinks, SinkOutcome,
};
use proptest::prelude::*;

fn outcome_strategy() -> impl Strategy<Value = SinkOutcome> {
    prop_oneof![
        Just(SinkOutcome::Accepted),
        Just(SinkOutcome::Stale),
        (400u16..=599u16).prop_map(|status| SinkOutcome::Refused {
            status,
            message: "err".to_owned(),
        }),
        Just(SinkOutcome::Unreachable {
            error: "timeout".to_owned(),
        }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Valid distinct `http://` and `https://` relay URLs are accepted in order
    /// with trailing `/` characters stripped; `DEVELOPING_TODAY_RELAY` is valid.
    #[test]
    fn prop_relay_sinks_accepts_valid_http_https_and_strips_trailing_slashes(
        count in 0usize..=6,
        use_https in prop::collection::vec(any::<bool>(), 6),
        slashes in prop::collection::vec(0usize..=4, 6),
    ) {
        let mut raw = Vec::with_capacity(count);
        let mut expected = Vec::with_capacity(count);
        for i in 0..count {
            let scheme = if use_https[i] { "https" } else { "http" };
            let canonical = format!("{scheme}://relay-{i}.example.test/pkarr");
            let suffix = "/".repeat(slashes[i]);
            raw.push(format!("{canonical}{suffix}"));
            expected.push(canonical);
        }

        let Ok(sinks) = RelaySinks::new(raw) else {
            prop_assert!(false, "RelaySinks::new rejected valid relay URLs");
            return Ok(());
        };
        prop_assert_eq!(sinks.bases(), expected.as_slice());

        let Ok(default_sinks) = RelaySinks::new([DEVELOPING_TODAY_RELAY]) else {
            prop_assert!(false, "DEVELOPING_TODAY_RELAY was rejected");
            return Ok(());
        };
        prop_assert_eq!(default_sinks.bases(), &[DEVELOPING_TODAY_RELAY.to_owned()]);
    }

    /// Duplicate relay URLs are rejected even when they differ only by trailing `/`.
    #[test]
    fn prop_relay_sinks_rejects_duplicates_after_normalization(
        host in "[a-z0-9]{1,12}",
        slashes_a in 0usize..=3,
        slashes_b in 0usize..=3,
    ) {
        let url_a = format!("https://{host}.example.test/pkarr{}", "/".repeat(slashes_a));
        let url_b = format!("https://{host}.example.test/pkarr{}", "/".repeat(slashes_b));
        prop_assert!(RelaySinks::new([url_a, url_b]).is_err());
    }

    /// Non-HTTP(S) schemes, missing hosts, query strings, fragments, and
    /// whitespace are all rejected by `RelaySinks::new`.
    #[test]
    fn prop_relay_sinks_rejects_bad_scheme_query_fragment_or_whitespace(
        host in "[a-z0-9]{1,12}",
        bad_scheme in prop_oneof![Just("ftp"), Just("ws"), Just("wss"), Just("file")],
    ) {
        prop_assert!(RelaySinks::new([format!("{bad_scheme}://{host}.example.test")]).is_err(), "bad scheme must be rejected");
        prop_assert!(RelaySinks::new(["https://"]).is_err());
        prop_assert!(RelaySinks::new(["http:///path"]).is_err());
        prop_assert!(RelaySinks::new([format!("https://{host}.example.test?x=1")]).is_err(), "query must be rejected");
        prop_assert!(RelaySinks::new([format!("https://{host}.example.test#frag")]).is_err(), "fragment must be rejected");
        prop_assert!(RelaySinks::new([format!("https://{host}.example.test/a b")]).is_err(), "whitespace must be rejected");
    }

    /// `PublishReport::succeeded()` holds iff at least one outcome is `Accepted`,
    /// and `contested()` holds iff at least one outcome is `Stale`.
    #[test]
    fn prop_publish_report_succeeded_and_contested_predicates(
        outcomes in prop::collection::vec(outcome_strategy(), 0..16),
    ) {
        let expected_succeeded = outcomes.iter().any(|o| *o == SinkOutcome::Accepted);
        let expected_contested = outcomes.iter().any(|o| *o == SinkOutcome::Stale);

        let report = PublishReport {
            outcomes: outcomes
                .into_iter()
                .enumerate()
                .map(|(i, o)| (format!("https://r{i}.example.test"), o))
                .collect(),
        };

        prop_assert_eq!(report.succeeded(), expected_succeeded);
        prop_assert_eq!(report.contested(), expected_contested);
    }
}
