//! Property-based tests for `id_sync::announcement_relay` invariants.
//!
//! Covers `RelaySinks::new` URL normalization, scheme/host/query/fragment/
//! whitespace/duplicate validation, `DEVELOPING_TODAY_RELAY` acceptance,
//! and `PublishReport::succeeded` / `PublishReport::contested` semantics.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::announcement_relay::{
    DEVELOPING_TODAY_RELAY, PublishReport, RelaySinks, SinkOutcome,
};
use proptest::prelude::*;

fn arb_scheme() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just("https://"), Just("http://")]
}

fn arb_host() -> impl Strategy<Value = String> {
    "[a-z0-9-]{1,12}\\.[a-z]{2,6}"
}

fn arb_sink_outcome() -> impl Strategy<Value = SinkOutcome> {
    prop_oneof![
        Just(SinkOutcome::Accepted),
        Just(SinkOutcome::Stale),
        (400_u16..600_u16, "[a-z ]{0,16}")
            .prop_map(|(status, message)| SinkOutcome::Refused { status, message }),
        "[a-z ]{0,16}".prop_map(|error| SinkOutcome::Unreachable { error }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn relay_sinks_normalizes_trailing_slashes_and_preserves_order(
        specs in prop::collection::vec((arb_scheme(), arb_host(), 0_usize..4_usize), 0..8),
    ) {
        let mut unique_urls = Vec::new();
        let mut seen = BTreeSet::new();
        for (scheme, host, slashes) in specs {
            let canonical = format!("{scheme}{host}");
            if seen.insert(canonical.clone()) {
                let raw = format!("{canonical}{}", "/".repeat(slashes));
                unique_urls.push((raw, canonical));
            }
        }

        let raw_list: Vec<String> = unique_urls.iter().map(|(r, _)| r.clone()).collect();
        let expected: Vec<String> = unique_urls.iter().map(|(_, c)| c.clone()).collect();

        let sinks = RelaySinks::new(raw_list).expect("distinct valid URLs must succeed");
        prop_assert_eq!(sinks.bases(), expected.as_slice());

        // Default relay constant is always valid.
        let default_sinks = RelaySinks::new([DEVELOPING_TODAY_RELAY]).unwrap();
        prop_assert_eq!(default_sinks.bases().len(), 1);
    }

    #[test]
    fn relay_sinks_rejects_duplicates_invalid_schemes_queries_fragments_and_spaces(
        scheme in arb_scheme(),
        host in arb_host(),
    ) {
        let base = format!("{scheme}{host}");
        let with_slash = format!("{base}/");
        prop_assert!(RelaySinks::new([base.as_str(), with_slash.as_str()]).is_err());

        let bad_ftp = format!("ftp://{host}");
        let bad_scheme_only = format!("{scheme}");
        let bad_no_host = format!("{scheme}/path-without-host");
        let bad_query = format!("{base}?q=1");
        let bad_frag = format!("{base}#frag");
        let bad_space = format!("{base} extra");
        prop_assert!(RelaySinks::new([bad_ftp]).is_err());
        prop_assert!(RelaySinks::new([bad_scheme_only]).is_err());
        prop_assert!(RelaySinks::new([bad_no_host]).is_err());
        prop_assert!(RelaySinks::new([bad_query]).is_err());
        prop_assert!(RelaySinks::new([bad_frag]).is_err());
        prop_assert!(RelaySinks::new([bad_space]).is_err());
    }

    #[test]
    fn publish_report_succeeded_and_contested_match_outcomes(
        outcomes in prop::collection::vec(("[a-z]{1,8}", arb_sink_outcome()), 0..10),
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
