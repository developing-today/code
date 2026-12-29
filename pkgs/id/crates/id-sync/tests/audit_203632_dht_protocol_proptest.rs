//! Audit property-based tests for `dht` and `protocol`
//! (Run 64, `20261224-203632`, Refs #4406, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::dht::DhtPolicy;
use id_sync::protocol::{META_ALPN, META_PROTOCOL_DOMAIN, MatchKind, match_kind};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn dht_policy_from_worlds_deduplicates_sorts_and_preserves_predicates(
        worlds in prop::collection::vec("[a-z0-9_-]{1,16}", 0..24),
        probe in "[a-z0-9_-]{1,16}",
        server_enabled in any::<bool>(),
    ) {
        let server_policy = DhtPolicy::from_server(server_enabled);
        prop_assert_eq!(server_policy.is_on(), server_enabled);
        prop_assert_eq!(server_policy.is_off(), !server_enabled);
        prop_assert_eq!(server_policy.is_server_wide(), server_enabled);
        prop_assert_eq!(server_policy.opted_in_count(), 0);
        prop_assert!(!server_policy.has_opted_in_world(&probe));
        prop_assert_eq!(server_policy.opted_in().count(), 0);

        let expected_set: BTreeSet<String> = worlds.iter().cloned().collect();
        let policy = DhtPolicy::from_worlds(worlds);
        prop_assert_eq!(policy.is_off(), expected_set.is_empty());
        prop_assert_eq!(policy.is_on(), !expected_set.is_empty());
        prop_assert!(!policy.is_server_wide());
        prop_assert_eq!(policy.opted_in_count(), expected_set.len());
        prop_assert_eq!(policy.has_opted_in_world(&probe), expected_set.contains(&probe));

        let listed: Vec<&str> = policy.opted_in().collect();
        let expected_vec: Vec<&str> = expected_set.iter().map(String::as_str).collect();
        prop_assert_eq!(listed, expected_vec);
    }

    #[test]
    fn protocol_match_kind_ranking_and_alpn_constants(
        prefix in "[a-z0-9]{1,8}",
        mid in "[a-z0-9]{1,8}",
        suffix in "[a-z0-9]{1,8}",
    ) {
        prop_assert_eq!(META_ALPN, b"/iroh-meta/3");
        prop_assert_eq!(META_PROTOCOL_DOMAIN, "id/sync/meta");

        // Exact match always wins.
        prop_assert_eq!(match_kind(&mid, &mid), Some(MatchKind::Exact));

        // Strict prefix (longer than needle) classifies as Prefix.
        let prefixed = format!("{mid}{suffix}");
        prop_assert_eq!(match_kind(&prefixed, &mid), Some(MatchKind::Prefix));

        // Non-prefix substring classifies as Contains (unless prefix happens to start with mid).
        let wrapped = format!("{prefix}{mid}{suffix}");
        let got = match_kind(&wrapped, &mid);
        if wrapped == mid {
            prop_assert_eq!(got, Some(MatchKind::Exact));
        } else if wrapped.starts_with(&mid) {
            prop_assert_eq!(got, Some(MatchKind::Prefix));
        } else {
            prop_assert_eq!(got, Some(MatchKind::Contains));
        }

        // Disjoint character class returns None.
        prop_assert_eq!(match_kind(&wrapped, "___MISSING___"), None);

        // Ordering invariant: Exact < Prefix < Contains.
        prop_assert!(MatchKind::Exact < MatchKind::Prefix);
        prop_assert!(MatchKind::Prefix < MatchKind::Contains);
    }
}
