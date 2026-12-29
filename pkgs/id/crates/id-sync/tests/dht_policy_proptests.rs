//! Property-based tests for `id_sync::dht::DhtPolicy` covering default-off
//! posture, server-wide toggle invariants, world opt-in deduplication and
//! canonical ordering, and permutation invariance (Refs #4406, Refs #20785).

use std::collections::BTreeSet;

use id_sync::dht::DhtPolicy;
use proptest::prelude::*;

fn world_name_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9_\\-]{0,23}".prop_map(String::from)
}

proptest! {
    #[test]
    fn from_server_maps_boolean_to_server_or_off_with_empty_opted_in(enabled in any::<bool>()) {
        let policy = DhtPolicy::from_server(enabled);
        prop_assert_eq!(policy.is_on(), enabled);
        prop_assert_eq!(policy.opted_in().count(), 0);
        if enabled {
            prop_assert_eq!(policy, DhtPolicy::Server);
        } else {
            prop_assert_eq!(policy.clone(), DhtPolicy::Off);
            prop_assert_eq!(policy, DhtPolicy::default());
        }
    }

    #[test]
    fn from_worlds_deduplicates_sorts_and_matches_off_iff_empty(
        worlds in prop::collection::vec(world_name_strategy(), 0..32),
    ) {
        let expected_set: BTreeSet<String> = worlds.iter().cloned().collect();
        let policy = DhtPolicy::from_worlds(worlds);

        if expected_set.is_empty() {
            prop_assert_eq!(&policy, &DhtPolicy::Off);
            prop_assert!(!policy.is_on());
            prop_assert_eq!(policy.opted_in().count(), 0);
        } else {
            prop_assert!(policy.is_on());
            prop_assert_eq!(&policy, &DhtPolicy::Endpoint(expected_set.clone()));
            let listed: Vec<&str> = policy.opted_in().collect();
            let expected_vec: Vec<&str> = expected_set.iter().map(String::as_str).collect();
            prop_assert_eq!(&listed, &expected_vec);

            // Strictly ascending without duplicates.
            for pair in listed.windows(2) {
                prop_assert!(pair[0] < pair[1]);
            }
        }
    }

    #[test]
    fn from_worlds_is_invariant_to_order_and_duplicates(
        worlds in prop::collection::vec(world_name_strategy(), 0..24),
        extra_dup_pass in any::<bool>(),
    ) {
        let mut reversed = worlds.clone();
        reversed.reverse();
        if extra_dup_pass {
            let copy = reversed.clone();
            reversed.extend(copy);
        }

        let p_forward = DhtPolicy::from_worlds(worlds);
        let p_reversed = DhtPolicy::from_worlds(reversed);
        prop_assert_eq!(&p_forward, &p_reversed);
        prop_assert_eq!(p_forward.is_on(), p_reversed.is_on());
        let a: Vec<&str> = p_forward.opted_in().collect();
        let b: Vec<&str> = p_reversed.opted_in().collect();
        prop_assert_eq!(a, b);
    }
}
