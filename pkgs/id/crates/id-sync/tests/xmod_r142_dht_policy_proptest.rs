//! Property-based tests for `dht` (`DhtPolicy`).

use std::collections::BTreeSet;

use id_sync::dht::DhtPolicy;
use proptest::prelude::*;

proptest! {
    #[test]
    fn dht_policy_from_server_and_default_invariants(
        enabled in any::<bool>(),
        probe_world in "[a-z0-9_-]{1,24}",
    ) {
        let default_policy = DhtPolicy::default();
        prop_assert_eq!(&default_policy, &DhtPolicy::Off);
        prop_assert!(default_policy.is_off());
        prop_assert!(!default_policy.is_on());
        prop_assert!(!default_policy.is_server_wide());
        prop_assert_eq!(default_policy.opted_in_count(), 0);
        prop_assert_eq!(default_policy.opted_in().count(), 0);
        prop_assert!(!default_policy.has_opted_in_world(&probe_world));

        let policy = DhtPolicy::from_server(enabled);
        prop_assert_eq!(policy.is_on(), enabled);
        prop_assert_eq!(policy.is_off(), !enabled);
        prop_assert_eq!(policy.is_server_wide(), enabled);
        prop_assert_eq!(policy.opted_in_count(), 0);
        prop_assert_eq!(policy.opted_in().count(), 0);
        prop_assert!(!policy.has_opted_in_world(&probe_world));
    }

    #[test]
    fn dht_policy_from_worlds_deduplicates_sorts_and_collapses_empty(
        worlds in prop::collection::vec("[a-z0-9_-]{1,16}", 0..20),
        absent_probe in "zz-[a-z0-9]{4,8}",
    ) {
        let expected: BTreeSet<String> = worlds.iter().cloned().collect();
        let policy = DhtPolicy::from_worlds(worlds);

        if expected.is_empty() {
            prop_assert_eq!(&policy, &DhtPolicy::Off);
            prop_assert!(policy.is_off());
            prop_assert!(!policy.is_on());
            prop_assert_eq!(policy.opted_in_count(), 0);
            prop_assert_eq!(policy.opted_in().count(), 0);
        } else {
            prop_assert!(policy.is_on());
            prop_assert!(!policy.is_off());
            prop_assert!(!policy.is_server_wide());
            prop_assert_eq!(policy.opted_in_count(), expected.len());

            let collected: Vec<&str> = policy.opted_in().collect();
            let expected_vec: Vec<&str> = expected.iter().map(String::as_str).collect();
            prop_assert_eq!(collected, expected_vec);

            for name in &expected {
                prop_assert!(policy.has_opted_in_world(name));
            }
            prop_assert!(!policy.has_opted_in_world(&absent_probe));
        }
    }

    #[test]
    fn dht_policy_predicate_partition_across_variants(
        mode in 0u8..3u8,
        worlds in prop::collection::vec("[a-z]{1,8}", 1..10),
    ) {
        let policy = match mode {
            0 => DhtPolicy::from_server(false),
            1 => DhtPolicy::from_server(true),
            _ => DhtPolicy::from_worlds(worlds),
        };

        prop_assert_ne!(policy.is_on(), policy.is_off());
        if policy.is_server_wide() {
            prop_assert!(policy.is_on());
            prop_assert_eq!(policy.opted_in_count(), 0);
        }
        if policy.opted_in_count() > 0 {
            prop_assert!(policy.is_on());
            prop_assert!(!policy.is_server_wide());
        }
        prop_assert_eq!(policy.opted_in().count(), policy.opted_in_count());
    }
}
