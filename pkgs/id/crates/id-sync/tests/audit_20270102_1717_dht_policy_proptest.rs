//! Property-based tests for `id_sync::dht::DhtPolicy`.
//!
//! Covers default/server construction, world-list deduplication and sorted
//! iteration, predicate exclusivity, and permutation/duplicate invariance.

use std::collections::BTreeSet;

use id_sync::dht::DhtPolicy;
use proptest::prelude::*;

#[test]
fn default_policy_is_off_and_empty() {
    let policy = DhtPolicy::default();
    assert_eq!(policy, DhtPolicy::Off);
    assert!(policy.is_off());
    assert!(!policy.is_on());
    assert!(!policy.is_server_wide());
    assert_eq!(policy.opted_in_count(), 0);
    assert_eq!(policy.opted_in().count(), 0);
    assert!(!policy.has_opted_in_world("alpha"));
}

proptest! {
    #[test]
    fn from_server_boolean_invariants(enabled in any::<bool>()) {
        let policy = DhtPolicy::from_server(enabled);
        prop_assert_eq!(policy.is_on(), enabled);
        prop_assert_eq!(policy.is_off(), !enabled);
        prop_assert_eq!(policy.is_server_wide(), enabled);
        prop_assert_eq!(policy.opted_in_count(), 0);
        prop_assert_eq!(policy.opted_in().count(), 0);
        if !enabled {
            prop_assert_eq!(policy, DhtPolicy::default());
        } else {
            prop_assert_eq!(policy, DhtPolicy::Server);
        }
    }

    #[test]
    fn from_worlds_dedup_sorted_and_membership(
        worlds in prop::collection::vec("[a-z0-9_-]{1,16}", 0..24),
        probe in "[a-z0-9_-]{1,16}",
    ) {
        let expected: BTreeSet<String> = worlds.iter().cloned().collect();
        let policy = DhtPolicy::from_worlds(worlds);

        prop_assert_eq!(policy.is_off(), expected.is_empty());
        prop_assert_eq!(policy.is_on(), !expected.is_empty());
        prop_assert!(!policy.is_server_wide());
        prop_assert_eq!(policy.opted_in_count(), expected.len());

        let collected: Vec<String> = policy.opted_in().map(str::to_owned).collect();
        let expected_vec: Vec<String> = expected.iter().cloned().collect();
        prop_assert_eq!(collected, expected_vec);

        prop_assert_eq!(policy.has_opted_in_world(&probe), expected.contains(&probe));
        for world in &expected {
            prop_assert!(policy.has_opted_in_world(world));
        }
    }

    #[test]
    fn from_worlds_order_and_duplicate_invariance(
        worlds in prop::collection::vec("[a-z0-9_-]{1,12}", 0..20),
    ) {
        let mut reversed = worlds.clone();
        reversed.reverse();

        let mut doubled = worlds.clone();
        doubled.extend(worlds.iter().cloned());

        let p_forward = DhtPolicy::from_worlds(worlds);
        let p_reversed = DhtPolicy::from_worlds(reversed);
        let p_doubled = DhtPolicy::from_worlds(doubled);

        prop_assert_eq!(&p_forward, &p_reversed);
        prop_assert_eq!(&p_forward, &p_doubled);
        prop_assert_eq!(p_forward.opted_in_count(), p_doubled.opted_in_count());
    }
}
