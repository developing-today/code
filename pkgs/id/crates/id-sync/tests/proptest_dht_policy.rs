#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeSet;

use id_sync::dht::DhtPolicy;
use proptest::prelude::*;

fn arb_world_name() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,24}"
}

fn arb_policy() -> impl Strategy<Value = DhtPolicy> {
    prop_oneof![
        Just(DhtPolicy::Off),
        Just(DhtPolicy::Server),
        prop::collection::vec(arb_world_name(), 0..=16).prop_map(DhtPolicy::from_worlds),
    ]
}

proptest! {
    #[test]
    fn from_server_matches_is_on_and_empty_opted_in(enabled in any::<bool>()) {
        let policy = DhtPolicy::from_server(enabled);
        prop_assert_eq!(policy.is_on(), enabled);
        prop_assert_eq!(policy.opted_in().count(), 0);
        if enabled {
            prop_assert_eq!(policy, DhtPolicy::Server);
        } else {
            prop_assert_eq!(policy, DhtPolicy::Off);
        }
    }

    #[test]
    fn from_worlds_empty_collapses_to_off(_dummy in 0u8..1) {
        let policy = DhtPolicy::from_worlds(Vec::<String>::new());
        prop_assert_eq!(policy.clone(), DhtPolicy::Off);
        prop_assert!(!policy.is_on());
        prop_assert_eq!(policy.opted_in().next(), None);
        prop_assert_eq!(DhtPolicy::default(), DhtPolicy::Off);
    }

    #[test]
    fn from_worlds_deduplicates_sorts_and_enables(
        worlds in prop::collection::vec(arb_world_name(), 1..=32),
    ) {
        let expected: BTreeSet<String> = worlds.iter().cloned().collect();
        let policy = DhtPolicy::from_worlds(worlds.iter().map(String::as_str));

        prop_assert!(policy.is_on());
        let observed: Vec<&str> = policy.opted_in().collect();
        let expected_vec: Vec<&str> = expected.iter().map(String::as_str).collect();
        prop_assert_eq!(observed.as_slice(), expected_vec.as_slice());

        // Reversed input order produces an equal policy.
        let reversed: Vec<String> = worlds.into_iter().rev().collect();
        prop_assert_eq!(DhtPolicy::from_worlds(reversed), policy);
    }

    #[test]
    fn from_worlds_idempotent_under_re_collection(
        worlds in prop::collection::vec(arb_world_name(), 0..=24),
    ) {
        let first = DhtPolicy::from_worlds(worlds);
        let collected: Vec<String> = first.opted_in().map(str::to_owned).collect();
        let second = DhtPolicy::from_worlds(collected);
        prop_assert_eq!(first, second);
    }

    #[test]
    fn policy_clone_eq_and_debug_consistent(a in arb_policy(), b in arb_policy()) {
        let a_clone = a.clone();
        prop_assert_eq!(&a, &a_clone);
        prop_assert_eq!(a == b, b == a);
        prop_assert!(!format!("{a:?}").is_empty(), "condition must hold");
    }

    #[test]
    fn single_world_opt_in_activates_endpoint_scope(world in arb_world_name()) {
        let policy = DhtPolicy::from_worlds([world.as_str()]);
        prop_assert!(policy.is_on());
        let listed: Vec<&str> = policy.opted_in().collect();
        prop_assert_eq!(listed, vec![world.as_str()]);
    }
}
