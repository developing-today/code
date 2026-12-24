//! Property-based tests for `id_sync::announcement_relay`.
//!
//! Covers `RelaySinks` URL normalization/validation invariants and
//! `PublishReport` outcome classification (`succeeded` / `contested`).

use id_sync::announcement_relay::{
    DEVELOPING_TODAY_RELAY, PublishReport, RelaySinks, SinkOutcome,
};
use proptest::prelude::*;

fn arb_host() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9]{0,10}".prop_map(|label| format!("{label}.example.test"))
}

fn arb_scheme() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just("http://"), Just("https://")]
}

fn arb_optional_path() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        "[a-z0-9_-]{1,10}".prop_map(|seg| format!("/{seg}")),
        ("[a-z0-9_-]{1,8}", "[a-z0-9_-]{1,8}")
            .prop_map(|(a, b)| format!("/{a}/{b}")),
    ]
}

fn arb_outcome() -> impl Strategy<Value = SinkOutcome> {
    prop_oneof![
        Just(SinkOutcome::Accepted),
        Just(SinkOutcome::Stale),
        (100u16..600u16, "[a-zA-Z0-9 _-]{0,24}")
            .prop_map(|(status, message)| SinkOutcome::Refused { status, message }),
        "[a-zA-Z0-9 _:-]{0,24}".prop_map(|error| SinkOutcome::Unreachable { error }),
    ]
}

#[test]
fn relay_sinks_accepts_empty_and_default_relay() {
    let empty = RelaySinks::new(Vec::<String>::new());
    assert!(empty.is_ok());
    if let Ok(sinks) = empty {
        assert!(sinks.bases().is_empty());
    }

    let default_only = RelaySinks::new([DEVELOPING_TODAY_RELAY]);
    assert!(default_only.is_ok());
    if let Ok(sinks) = default_only {
        assert_eq!(sinks.bases(), &[DEVELOPING_TODAY_RELAY.to_owned()]);
    }
}

#[test]
fn publish_report_empty_is_neither_succeeded_nor_contested() {
    let report = PublishReport {
        outcomes: Vec::new(),
    };
    assert!(!report.succeeded());
    assert!(!report.contested());
}

proptest! {
    #[test]
    fn relay_sinks_normalizes_trailing_slashes_and_preserves_order(
        entries in prop::collection::vec(
            (arb_scheme(), arb_host(), arb_optional_path(), 0usize..=4usize),
            1..=6,
        )
    ) {
        let mut raw_urls = Vec::with_capacity(entries.len());
        let mut expected = Vec::with_capacity(entries.len());
        let mut seen = std::collections::HashSet::new();

        for (scheme, host, path, slashes) in entries {
            let normalized = format!("{scheme}{host}{path}");
            if seen.insert(normalized.clone()) {
                let suffix = "/".repeat(slashes);
                raw_urls.push(format!("{normalized}{suffix}"));
                expected.push(normalized);
            }
        }

        let built = RelaySinks::new(raw_urls);
        prop_assert!(built.is_ok());
        if let Ok(sinks) = built {
            prop_assert_eq!(sinks.bases(), expected.as_slice());
            for base in sinks.bases() {
                prop_assert!(!base.ends_with('/'));
            }
        }
    }

    #[test]
    fn relay_sinks_rejects_duplicates_after_slash_trimming(
        scheme in arb_scheme(),
        host in arb_host(),
        path in arb_optional_path(),
        slashes_a in 0usize..=4usize,
        slashes_b in 0usize..=4usize,
    ) {
        let base = format!("{scheme}{host}{path}");
        let url_a = format!("{base}{}", "/".repeat(slashes_a));
        let url_b = format!("{base}{}", "/".repeat(slashes_b));
        prop_assert!(RelaySinks::new([url_a, url_b]).is_err());
    }

    #[test]
    fn relay_sinks_rejects_query_fragment_whitespace_and_bad_schemes(
        scheme in arb_scheme(),
        host in arb_host(),
        path in arb_optional_path(),
        bad_kind in 0u8..=6u8,
    ) {
        let candidate = match bad_kind {
            0 => format!("{scheme}{host}{path}?k=v"),
            1 => format!("{scheme}{host}{path}#frag"),
            2 => format!(" {scheme}{host}{path}"),
            3 => format!("{scheme}{host}{path} "),
            4 => format!("ftp://{host}{path}"),
            5 => format!("ws://{host}{path}"),
            _ => format!("{scheme}/"),
        };
        prop_assert!(RelaySinks::new([candidate]).is_err());
    }

    #[test]
    fn publish_report_flags_match_outcomes(
        outcomes in prop::collection::vec(("[a-z0-9.:/-]{1,20}", arb_outcome()), 0..=10)
    ) {
        let expect_succeeded = outcomes
            .iter()
            .any(|(_, outcome)| matches!(outcome, SinkOutcome::Accepted));
        let expect_contested = outcomes
            .iter()
            .any(|(_, outcome)| matches!(outcome, SinkOutcome::Stale));

        let report = PublishReport { outcomes };
        prop_assert_eq!(report.succeeded(), expect_succeeded);
        prop_assert_eq!(report.contested(), expect_contested);
    }
}
