//! Property-based audit tests for `id_sync::dht::DhtPolicy` (Refs #4406, Refs #20785).
//!
//! Verifies default-off posture, server-wide toggle invariants, world opt-in
//! deduplication and canonical ordering, round-trip stability, disjoint-set
//! membership boundaries, and mode-predicate mutual exclusion.

use std::collections::BTreeSet;

use id_sync::dht::DhtPolicy;
use proptest::prelude::*;

fn world_name_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9_-]{0,20}".prop_map(String::from)
}

fn any_policy_strategy() -> impl Strategy<Value = DhtPolicy> {
    prop_oneof![
        Just(DhtPolicy::Off),
        Just(DhtPolicy::Server),
        prop::collection::vec(world_name_strategy(), 0..16).prop_map(DhtPolicy::from_worlds),
    ]
}

proptest! {
    #[test]
    fn prop_from_server_partition_and_helpers(
        enabled in any::<bool>(),
        probe in world_name_strategy(),
    ) {
        let policy = DhtPolicy::from_server(enabled);
        prop_assert_eq!(policy.is_on(), enabled);
        prop_assert_eq!(policy.is_off(), !enabled);
        prop_assert_eq!(policy.is_server_wide(), enabled);
        prop_assert_eq!(policy.opted_in_count(), 0);
        prop_assert!(policy.opted_in().next().is_none());
        prop_assert!(!policy.has_opted_in_world(&probe));
        if enabled {
            prop_assert_eq!(policy, DhtPolicy::Server);
        } else {
            prop_assert_eq!(policy, DhtPolicy::default());
        }
    }

    #[test]
    fn prop_from_worlds_empty_and_nonempty_invariants(
        worlds in prop::collection::vec(world_name_strategy(), 0..24),
        absent_suffix in world_name_strategy(),
    ) {
        let expected: BTreeSet<String> = worlds.iter().cloned().collect();
        let policy = DhtPolicy::from_worlds(worlds);
        let absent = format!("zzz-absent-{absent_suffix}");

        prop_assert_eq!(policy.opted_in_count(), expected.len());
        prop_assert!(!policy.is_server_wide());
        prop_assert!(!policy.has_opted_in_world(&absent));

        if expected.is_empty() {
            prop_assert_eq!(&policy, &DhtPolicy::Off);
            prop_assert!(policy.is_off());
            prop_assert!(!policy.is_on());
            prop_assert!(policy.opted_in().next().is_none());
        } else {
            prop_assert!(policy.is_on());
            prop_assert!(!policy.is_off());
            let listed: Vec<&str> = policy.opted_in().collect();
            let expected_vec: Vec<&str> = expected.iter().map(String::as_str).collect();
            prop_assert_eq!(listed, expected_vec);
            for w in &expected {
                prop_assert!(policy.has_opted_in_world(w));
            }
            prop_assert_eq!(policy, DhtPolicy::Endpoint(expected));
        }
    }

    #[test]
    fn prop_from_worlds_permutation_and_duplication_invariance(
        worlds in prop::collection::vec(world_name_strategy(), 0..16),
    ) {
        let mut reversed_and_dup = worlds.clone();
        reversed_and_dup.reverse();
        reversed_and_dup.extend(worlds.iter().cloned());

        let p1 = DhtPolicy::from_worlds(worlds);
        let p2 = DhtPolicy::from_worlds(reversed_and_dup);

        prop_assert_eq!(&p1, &p2);
        prop_assert_eq!(p1.opted_in_count(), p2.opted_in_count());
        let v1: Vec<&str> = p1.opted_in().collect();
        let v2: Vec<&str> = p2.opted_in().collect();
        prop_assert_eq!(v1, v2);
    }

    #[test]
    fn prop_from_worlds_round_trips_through_opted_in(
        worlds in prop::collection::vec(world_name_strategy(), 0..20),
    ) {
        let policy = DhtPolicy::from_worlds(worlds);
        let rebuilt = DhtPolicy::from_worlds(policy.opted_in());
        prop_assert_eq!(rebuilt, policy);
    }

    #[test]
    fn prop_endpoint_disjoint_world_membership_boundary(
        raw_a in prop::collection::vec(world_name_strategy(), 1..12),
        raw_b in prop::collection::vec(world_name_strategy(), 1..12),
    ) {
        let worlds_a: Vec<String> = raw_a.into_iter().map(|w| format!("a-{w}")).collect();
        let worlds_b: Vec<String> = raw_b.into_iter().map(|w| format!("b-{w}")).collect();
        let policy_a = DhtPolicy::from_worlds(worlds_a.iter().map(String::as_str));

        for w in &worlds_a {
            prop_assert!(policy_a.has_opted_in_world(w));
        }
        for w in &worlds_b {
            prop_assert!(!policy_a.has_opted_in_world(w));
        }
    }

    #[test]
    fn prop_policy_modes_are_mutually_exclusive_and_exhaustive(
        policy in any_policy_strategy(),
    ) {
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

    #[test]
    fn prop_arbitrary_string_world_names_preserved_verbatim(
        worlds in prop::collection::vec(".*", 0..12),
    ) {
        let expected: BTreeSet<String> = worlds.iter().cloned().collect();
        let policy = DhtPolicy::from_worlds(worlds);
        prop_assert_eq!(policy.opted_in_count(), expected.len());
        for w in &expected {
            prop_assert!(policy.has_opted_in_world(w));
        }
        let listed: Vec<String> = policy.opted_in().map(String::from).collect();
        let expected_list: Vec<String> = expected.into_iter().collect();
        prop_assert_eq!(listed, expected_list);
    }
}
