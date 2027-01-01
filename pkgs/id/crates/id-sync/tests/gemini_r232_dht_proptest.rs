//! Property-based tests for `id_sync::dht::DhtPolicy` (Run 232, Refs #4406).

use std::collections::BTreeSet;

use id_sync::dht::DhtPolicy;
use proptest::prelude::*;

#[test]
fn default_policy_is_off_and_matches_from_server_false() {
    let default_policy = DhtPolicy::default();
    assert_eq!(default_policy, DhtPolicy::Off);
    assert_eq!(default_policy, DhtPolicy::from_server(false));
    assert!(default_policy.is_off());
    assert!(!default_policy.is_on());
    assert!(!default_policy.is_server_wide());
    assert_eq!(default_policy.opted_in_count(), 0);
    assert!(default_policy.opted_in().next().is_none());
}

proptest! {
    #[test]
    fn from_server_partitions_on_off_and_has_no_opted_in_worlds(
        enabled in any::<bool>(),
        probe in any::<String>(),
    ) {
        let policy = DhtPolicy::from_server(enabled);
        prop_assert_eq!(policy.is_on(), enabled);
        prop_assert_eq!(policy.is_off(), !enabled);
        prop_assert_eq!(policy.is_server_wide(), enabled);
        prop_assert_eq!(policy.opted_in_count(), 0);
        prop_assert!(policy.opted_in().next().is_none());
        prop_assert!(!policy.has_opted_in_world(&probe));
    }

    #[test]
    fn from_worlds_empty_is_off_and_nonempty_is_endpoint_set(
        worlds in proptest::collection::vec(any::<String>(), 0..=16),
        probe in any::<String>(),
    ) {
        let unique: BTreeSet<String> = worlds.iter().cloned().collect();
        let policy = DhtPolicy::from_worlds(worlds);

        if unique.is_empty() {
            prop_assert_eq!(&policy, &DhtPolicy::Off);
            prop_assert!(policy.is_off());
            prop_assert!(!policy.is_on());
            prop_assert!(!policy.is_server_wide());
            prop_assert_eq!(policy.opted_in_count(), 0);
            prop_assert!(!policy.has_opted_in_world(&probe));
        } else {
            prop_assert_eq!(&policy, &DhtPolicy::Endpoint(unique.clone()));
            prop_assert!(policy.is_on());
            prop_assert!(!policy.is_off());
            prop_assert!(!policy.is_server_wide());
            prop_assert_eq!(policy.opted_in_count(), unique.len());
            prop_assert_eq!(policy.has_opted_in_world(&probe), unique.contains(&probe));
        }
    }

    #[test]
    fn from_worlds_is_order_and_duplicate_invariant(
        worlds in proptest::collection::vec(any::<String>(), 0..=16),
    ) {
        let mut reversed = worlds.clone();
        reversed.reverse();

        let mut duplicated = worlds.clone();
        duplicated.extend(worlds.iter().cloned());

        let base = DhtPolicy::from_worlds(worlds);
        prop_assert_eq!(&base, &DhtPolicy::from_worlds(reversed));
        prop_assert_eq!(&base, &DhtPolicy::from_worlds(duplicated));
    }

    #[test]
    fn opted_in_iterator_is_strictly_sorted_and_matches_membership(
        worlds in proptest::collection::vec(any::<String>(), 0..=16),
    ) {
        let policy = DhtPolicy::from_worlds(worlds);
        let mut count = 0usize;
        let mut prev: Option<&str> = None;

        for world in policy.opted_in() {
            prop_assert!(policy.has_opted_in_world(world));
            if let Some(previous) = prev {
                prop_assert!(previous < world);
            }
            prev = Some(world);
            count += 1;
        }

        prop_assert_eq!(count, policy.opted_in_count());
    }
}
