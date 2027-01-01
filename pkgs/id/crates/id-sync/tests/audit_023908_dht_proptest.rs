//! Property-based tests for `id_sync::dht::DhtPolicy`.
//!
//! Run 214 (`id-sync-audit-023908-dht-v1`)
//! Refs #4406

use std::collections::BTreeSet;

use id_sync::dht::DhtPolicy;
use proptest::prelude::*;

proptest! {
    #[test]
    fn from_server_matches_mode_and_empty_opted_in_invariants(
        enabled in any::<bool>(),
        probe_world in "[a-z0-9_-]{0,24}",
    ) {
        let policy = DhtPolicy::from_server(enabled);
        prop_assert_eq!(policy.is_on(), enabled);
        prop_assert_eq!(policy.is_off(), !enabled);
        prop_assert_eq!(policy.is_server_wide(), enabled);
        prop_assert_eq!(policy.opted_in_count(), 0);
        prop_assert_eq!(policy.opted_in().count(), 0);
        prop_assert!(!policy.has_opted_in_world(&probe_world));
        if !enabled {
            prop_assert_eq!(policy, DhtPolicy::default());
        }
    }

    #[test]
    fn from_worlds_deduplicates_sorts_and_collapses_empty_to_off(
        worlds in prop::collection::vec("[a-z0-9_-]{1,16}", 0..=12),
        probe in "[a-z0-9_-]{1,16}",
    ) {
        let unique: BTreeSet<String> = worlds.iter().cloned().collect();
        let policy = DhtPolicy::from_worlds(worlds.clone());

        prop_assert_eq!(policy.is_on(), !unique.is_empty());
        prop_assert_eq!(policy.is_off(), unique.is_empty());
        prop_assert!(!policy.is_server_wide());
        prop_assert_eq!(policy.opted_in_count(), unique.len());
        prop_assert_eq!(policy.has_opted_in_world(&probe), unique.contains(&probe));

        let listed: Vec<&str> = policy.opted_in().collect();
        let expected: Vec<&str> = unique.iter().map(String::as_str).collect();
        prop_assert_eq!(listed, expected);

        if unique.is_empty() {
            prop_assert_eq!(policy, DhtPolicy::Off);
        } else {
            prop_assert_eq!(policy, DhtPolicy::Endpoint(unique));
        }
    }

    #[test]
    fn from_worlds_is_order_and_duplication_invariant(
        worlds in prop::collection::vec("[a-z0-9_-]{1,12}", 0..=10),
    ) {
        let forward = DhtPolicy::from_worlds(worlds.iter().cloned());
        let reversed = DhtPolicy::from_worlds(worlds.iter().rev().cloned());
        let doubled = DhtPolicy::from_worlds(worlds.iter().chain(worlds.iter()).cloned());

        prop_assert_eq!(&forward, &reversed);
        prop_assert_eq!(&forward, &doubled);
        prop_assert_eq!(forward.is_on(), !forward.is_off());
    }
}
