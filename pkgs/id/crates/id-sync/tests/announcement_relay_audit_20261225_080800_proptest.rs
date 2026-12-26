#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::announcement_relay::{DEVELOPING_TODAY_RELAY, PublishReport, RelaySinks, SinkOutcome};
use proptest::prelude::*;

fn valid_scheme_strategy() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just("https://"), Just("http://")]
}

fn host_label_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9]{1,12}\\.[a-z]{2,6}"
}

fn path_segment_strategy() -> impl Strategy<Value = String> {
    prop_oneof![Just(String::new()), "/[a-z0-9_-]{1,12}"]
}

fn sink_outcome_strategy() -> impl Strategy<Value = SinkOutcome> {
    prop_oneof![
        Just(SinkOutcome::Accepted),
        Just(SinkOutcome::Stale),
        (400u16..600, "[a-z ]{0,24}")
            .prop_map(|(status, message)| SinkOutcome::Refused { status, message }),
        "[a-z ]{1,24}".prop_map(|error| SinkOutcome::Unreachable { error }),
    ]
}

proptest! {
    #[test]
    fn relay_sinks_normalizes_trailing_slashes_and_preserves_order(
        entries in prop::collection::vec(
            (valid_scheme_strategy(), host_label_strategy(), path_segment_strategy(), 0usize..5),
            0..8,
        )
    ) {
        let mut unique_canonical: Vec<String> = Vec::new();
        let mut raw_inputs: Vec<String> = Vec::new();

        for (scheme, host, path, slashes) in entries {
            let canonical = format!("{scheme}{host}{path}");
            if !unique_canonical.contains(&canonical) {
                let with_slashes = format!("{canonical}{}", "/".repeat(slashes));
                unique_canonical.push(canonical);
                raw_inputs.push(with_slashes);
            }
        }

        let sinks = RelaySinks::new(raw_inputs).unwrap();
        prop_assert_eq!(sinks.bases(), unique_canonical.as_slice());
    }

    #[test]
    fn relay_sinks_rejects_duplicates_after_trailing_slash_normalization(
        scheme in valid_scheme_strategy(),
        host in host_label_strategy(),
        path in path_segment_strategy(),
        slashes_a in 0usize..4,
        slashes_b in 0usize..4,
    ) {
        let base_a = format!("{scheme}{host}{path}{}", "/".repeat(slashes_a));
        let base_b = format!("{scheme}{host}{path}{}", "/".repeat(slashes_b));
        prop_assert!(RelaySinks::new([base_a, base_b]).is_err());
    }

    #[test]
    fn relay_sinks_rejects_non_http_schemes_queries_fragments_and_whitespace(
        host in host_label_strategy(),
        bad_kind in 0u8..5,
    ) {
        let invalid = match bad_kind {
            0 => format!("ftp://{host}"),
            1 => format!("https://{host}?k=v"),
            2 => format!("https://{host}#frag"),
            3 => format!("https://{host}/pkarr bad"),
            _ => format!("ws://{host}/pkarr"),
        };
        prop_assert!(RelaySinks::new([invalid]).is_err());
    }

    #[test]
    fn publish_report_succeeded_and_contested_match_outcome_predicates(
        outcomes in prop::collection::vec((host_label_strategy(), sink_outcome_strategy()), 0..16),
    ) {
        let expected_succeeded = outcomes
            .iter()
            .any(|(_, outcome)| matches!(outcome, SinkOutcome::Accepted));
        let expected_contested = outcomes
            .iter()
            .any(|(_, outcome)| matches!(outcome, SinkOutcome::Stale));

        let report = PublishReport { outcomes };
        prop_assert_eq!(report.succeeded(), expected_succeeded);
        prop_assert_eq!(report.contested(), expected_contested);
    }
}

#[test]
fn default_relay_constant_is_accepted_and_empty_host_is_rejected() {
    let sinks = RelaySinks::new([DEVELOPING_TODAY_RELAY]).unwrap();
    assert_eq!(sinks.bases(), &[DEVELOPING_TODAY_RELAY.to_owned()]);
    assert!(RelaySinks::new(["https://"]).is_err());
    assert!(RelaySinks::new(["http:///path"]).is_err());
    assert!(
        RelaySinks::new(Vec::<String>::new())
            .unwrap()
            .bases()
            .is_empty()
    );
}
