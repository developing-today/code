//! Property-based tests for `dht::DhtPolicy` and `announcement_relay`
//! (`RelaySinks`, `PublishReport`, `SinkOutcome`)
//! (`id-sync` audit batch 20261222-230258, Rank 3).

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use id_sync::announcement_relay::{PublishReport, RelaySinks, SinkOutcome};
use id_sync::dht::DhtPolicy;
use proptest::prelude::*;
use std::collections::BTreeSet;

fn arb_outcome() -> impl Strategy<Value = SinkOutcome> {
    prop_oneof![
        Just(SinkOutcome::Accepted),
        Just(SinkOutcome::Stale),
        (400u16..600u16, "[a-z0-9 ]{0,24}").prop_map(|(status, message)| SinkOutcome::Refused {
            status,
            message,
        }),
        "[a-z0-9 ]{0,24}".prop_map(|error| SinkOutcome::Unreachable { error }),
    ]
}

proptest! {
    #[test]
    fn dht_policy_from_worlds_deduplicates_sorts_and_turns_off_when_empty(
        worlds in proptest::collection::vec("[a-z0-9_-]{1,16}", 0..16),
    ) {
        let expected: BTreeSet<String> = worlds.iter().cloned().collect();
        let policy = DhtPolicy::from_worlds(worlds);

        if expected.is_empty() {
            prop_assert_eq!(policy.clone(), DhtPolicy::Off);
            prop_assert!(!policy.is_on());
            prop_assert_eq!(policy.opted_in().count(), 0);
        } else {
            prop_assert!(policy.is_on());
            let listed: Vec<&str> = policy.opted_in().collect();
            let expected_vec: Vec<&str> = expected.iter().map(String::as_str).collect();
            prop_assert_eq!(listed, expected_vec);
        }
    }

    #[test]
    fn dht_policy_from_server_matches_enabled_flag_and_has_no_per_world_list(enabled in any::<bool>()) {
        let policy = DhtPolicy::from_server(enabled);
        prop_assert_eq!(policy.is_on(), enabled);
        prop_assert_eq!(policy.opted_in().count(), 0);
        if enabled {
            prop_assert_eq!(policy, DhtPolicy::Server);
        } else {
            prop_assert_eq!(policy.clone(), DhtPolicy::Off);
        }
    }

    #[test]
    fn relay_sinks_normalizes_trailing_slashes_and_rejects_duplicates(
        hosts in proptest::collection::btree_set("[a-z]{3,10}\\.[a-z]{2,5}", 0..8),
        use_https in any::<bool>(),
        slashes in 0usize..4,
    ) {
        let scheme = if use_https { "https://" } else { "http://" };
        let trailing = "/".repeat(slashes);
        let raw: Vec<String> = hosts
            .iter()
            .map(|h| format!("{scheme}{h}/pkarr{trailing}"))
            .collect();
        let expected: Vec<String> = hosts
            .iter()
            .map(|h| format!("{scheme}{h}/pkarr"))
            .collect();

        let sinks = RelaySinks::new(raw.clone()).expect("valid unique relay URLs accepted");
        prop_assert_eq!(sinks.bases(), expected.as_slice());

        if let Some(first) = raw.first() {
            let dup = vec![first.clone(), format!("{first}/")];
            prop_assert!(RelaySinks::new(dup).is_err());
        }
    }

    #[test]
    fn relay_sinks_rejects_bad_scheme_query_fragment_or_whitespace(
        host in "[a-z]{3,10}\\.[a-z]{2,5}",
        bad_char in prop_oneof![Just('?'), Just('#'), Just(' '), Just('\t')],
        tail in "[a-z0-9]{1,8}",
    ) {
        let bad_scheme = format!("ftp://{host}/pkarr");
        prop_assert!(RelaySinks::new([bad_scheme]).is_err());

        let with_forbidden = format!("https://{host}/pkarr{bad_char}{tail}");
        prop_assert!(RelaySinks::new([with_forbidden]).is_err());

        prop_assert!(RelaySinks::new(["https://"]).is_err());
        prop_assert!(RelaySinks::new(["https:///path"]).is_err());
    }

    #[test]
    fn publish_report_succeeded_and_contested_match_any_quantifiers(
        outcomes in proptest::collection::vec(("[a-z]{3,8}", arb_outcome()), 0..12),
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
