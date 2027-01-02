//! Property-based tests for `id_sync::announcement_relay`.
//!
//! Covers `RelaySinks::new` URL validation, trailing-slash normalization,
//! case-insensitive authority deduplication, malformed URL rejection, and
//! `PublishReport::succeeded`/`contested` invariants.

use id_sync::announcement_relay::{
    DEVELOPING_TODAY_RELAY, PublishReport, RelaySinks, SinkOutcome,
};
use proptest::prelude::*;

#[test]
fn default_relay_constant_is_accepted_and_empty_list_is_valid() {
    let empty = RelaySinks::new(Vec::<String>::new());
    assert!(empty.is_ok());
    if let Ok(sinks) = empty {
        assert!(sinks.bases().is_empty());
    }

    let default_sinks = RelaySinks::new([DEVELOPING_TODAY_RELAY]);
    assert!(default_sinks.is_ok());
    if let Ok(sinks) = default_sinks {
        assert_eq!(sinks.bases(), &[DEVELOPING_TODAY_RELAY.to_owned()]);
    }
}

proptest! {
    #[test]
    fn relay_sinks_trims_trailing_slashes_and_deduplicates_authority_case(
        host_a in "[a-z0-9]{1,12}\\.example\\.org",
        host_b in "[a-z0-9]{1,12}\\.example\\.net",
        path_seg in "[a-z0-9_-]{1,12}",
        slash_count in 0usize..5,
        use_http in any::<bool>(),
    ) {
        let scheme = if use_http { "http" } else { "https" };
        let slashes = "/".repeat(slash_count);
        let url_a = format!("{scheme}://{host_a}/{path_seg}{slashes}");
        let url_b = format!("{scheme}://{host_b}/{path_seg}");
        let expected_a = format!("{scheme}://{host_a}/{path_seg}");

        let sinks = RelaySinks::new([url_a.clone(), url_b.clone()])
            .map_err(|err| TestCaseError::fail(format!("valid relay list rejected: {err}")))?;
        prop_assert_eq!(sinks.bases(), &[expected_a, url_b]);

        // Same authority in uppercase with same path is rejected as a duplicate.
        let dup_upper = format!("{scheme}://{}/{path_seg}", host_a.to_ascii_uppercase());
        prop_assert!(RelaySinks::new([url_a, dup_upper]).is_err());
    }

    #[test]
    fn relay_sinks_rejects_invalid_schemes_queries_fragments_userinfo_and_dot_segments(
        host in "[a-z0-9]{1,12}\\.example\\.org",
        suffix in "[a-z0-9]{1,8}",
    ) {
        let bad_urls = [
            format!("ftp://{host}/pkarr"),
            format!("ws://{host}/pkarr"),
            "https://".to_owned(),
            "https:///pkarr".to_owned(),
            format!("https://{host}/pkarr?k={suffix}"),
            format!("https://{host}/pkarr#{suffix}"),
            format!("https://{host}\\pkarr"),
            format!("https://user@{host}/pkarr"),
            format!("https://{host}/pkarr/./{suffix}"),
            format!("https://{host}/pkarr/../{suffix}"),
            format!("https://{host}/pkarr {suffix}"),
        ];
        for bad in bad_urls {
            prop_assert!(
                RelaySinks::new([bad.clone()]).is_err(),
                "expected invalid relay URL to fail: {bad}"
            );
        }
    }

    #[test]
    fn publish_report_succeeded_and_contested_match_outcome_presence(
        codes in prop::collection::vec(0u8..4, 0..16),
    ) {
        let mut outcomes = Vec::with_capacity(codes.len());
        let mut expected_succeeded = false;
        let mut expected_contested = false;

        for (idx, code) in codes.into_iter().enumerate() {
            let outcome = match code {
                0 => {
                    expected_succeeded = true;
                    SinkOutcome::Accepted
                }
                1 => {
                    expected_contested = true;
                    SinkOutcome::Stale
                }
                2 => SinkOutcome::Refused {
                    status: 503,
                    message: "busy".to_owned(),
                },
                _ => SinkOutcome::Unreachable {
                    error: "timeout".to_owned(),
                },
            };
            outcomes.push((format!("https://r{idx}.example.org"), outcome));
        }

        let report = PublishReport { outcomes };
        prop_assert_eq!(report.succeeded(), expected_succeeded);
        prop_assert_eq!(report.contested(), expected_contested);
    }
}
