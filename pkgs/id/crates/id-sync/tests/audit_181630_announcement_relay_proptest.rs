//! Property-based tests for `id_sync::announcement_relay`.
//!
//! Covers `RelaySinks::new` URL scheme validation, trailing-slash
//! normalization, duplicate detection after normalization, query/fragment/
//! whitespace/empty-host rejection, `DEVELOPING_TODAY_RELAY` validity, and
//! `PublishReport::{succeeded, contested}` aggregation invariants.
//!
//! Refs #10706, #18843.

use id_sync::announcement_relay::{
    DEVELOPING_TODAY_RELAY, PublishReport, RelaySinks, SinkOutcome,
};
use proptest::prelude::*;

fn arb_outcome() -> impl Strategy<Value = SinkOutcome> {
    prop_oneof![
        Just(SinkOutcome::Accepted),
        Just(SinkOutcome::Stale),
        (400_u16..600_u16, "[a-z0-9 _-]{0,24}").prop_map(|(status, message)| {
            SinkOutcome::Refused { status, message }
        }),
        "[a-z0-9 _-]{1,24}".prop_map(|error| SinkOutcome::Unreachable { error }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `RelaySinks::new` accepts distinct `http`/`https` bases, strips
    /// trailing slashes, preserves configuration order, and rejects
    /// duplicates even when one carries extra trailing slashes.
    #[test]
    fn prop_relay_sinks_normalization_order_and_duplicate_rejection(
        hosts in prop::collection::btree_set("[a-z][a-z0-9]{1,8}", 0..=6),
        use_https in prop::collection::vec(any::<bool>(), 6),
        trailing_slashes in prop::collection::vec(0_usize..=3_usize, 6),
    ) {
        let mut raw_urls = Vec::new();
        let mut expected = Vec::new();
        for (i, host) in hosts.iter().enumerate() {
            let scheme = if use_https[i % use_https.len()] {
                "https"
            } else {
                "http"
            };
            let clean = format!("{scheme}://{host}.example/pkarr");
            let slashes = "/".repeat(trailing_slashes[i % trailing_slashes.len()]);
            raw_urls.push(format!("{clean}{slashes}"));
            expected.push(clean);
        }

        let sinks = RelaySinks::new(raw_urls.clone())
            .map_err(|err| TestCaseError::fail(format!("valid RelaySinks failed: {err}")))?;
        prop_assert_eq!(sinks.bases(), expected.as_slice());

        if let Some(first) = expected.first() {
            let mut dup_list = raw_urls;
            dup_list.push(format!("{first}///"));
            prop_assert!(RelaySinks::new(dup_list).is_err());
        }
    }

    /// `RelaySinks::new` rejects non-HTTP schemes, empty hosts, queries,
    /// fragments, and embedded whitespace.
    #[test]
    fn prop_relay_sinks_rejects_malformed_urls(
        host in "[a-z][a-z0-9]{1,10}",
        tail in "[a-z0-9]{1,8}",
    ) {
        let ftp_url = format!("ftp://{}.example/pkarr", host);
        prop_assert!(RelaySinks::new([ftp_url]).is_err());
        let bare_url = format!("{}.example/pkarr", host);
        prop_assert!(RelaySinks::new([bare_url]).is_err());
        prop_assert!(RelaySinks::new(["https://"]).is_err());
        prop_assert!(RelaySinks::new(["https:///pkarr"]).is_err());
        let query_url = format!("https://{}.example/pkarr?{}=1", host, tail);
        prop_assert!(RelaySinks::new([query_url]).is_err());
        let fragment_url = format!("https://{}.example/pkarr#{}", host, tail);
        prop_assert!(RelaySinks::new([fragment_url]).is_err());
        let space_url = format!("https://{}.example/pk arr/{}", host, tail);
        prop_assert!(RelaySinks::new([space_url]).is_err());
    }

    /// `PublishReport::succeeded` holds iff at least one relay returned
    /// `Accepted`, and `contested` holds iff at least one returned `Stale`.
    #[test]
    fn prop_publish_report_succeeded_and_contested_invariants(
        outcomes in prop::collection::vec(("[a-z]{2,8}", arb_outcome()), 0..=10),
    ) {
        let expected_succeeded = outcomes
            .iter()
            .any(|(_, o)| matches!(o, SinkOutcome::Accepted));
        let expected_contested = outcomes
            .iter()
            .any(|(_, o)| matches!(o, SinkOutcome::Stale));

        let report = PublishReport { outcomes };
        prop_assert_eq!(report.succeeded(), expected_succeeded);
        prop_assert_eq!(report.contested(), expected_contested);
    }
}

#[test]
fn default_developing_today_relay_is_valid() {
    let sinks = RelaySinks::new([DEVELOPING_TODAY_RELAY]);
    assert!(sinks.is_ok());
}
