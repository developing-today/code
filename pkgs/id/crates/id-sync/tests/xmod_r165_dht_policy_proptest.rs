//! Property-based tests for `id_sync::dht` policy semantics (Refs #4406).
//!
//! Covers `DhtPolicy` construction (`default`, `from_server`, `from_worlds`),
//! mode predicates (`is_on`, `is_off`, `is_server_wide`), sorted deduplicated
//! world enumeration (`opted_in`, `opted_in_count`, `has_opted_in_world`),
//! order/duplication invariance, and `Clone`/`Eq`/`Debug` consistency.

use std::collections::BTreeSet;

use id_sync::dht::DhtPolicy;
use proptest::prelude::*;

fn arb_world() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,15}"
}

proptest! {
    #[test]
    fn prop_server_and_default_invariants(
        enabled in any::<bool>(),
        probe in arb_world(),
    ) {
        prop_assert_eq!(DhtPolicy::default(), DhtPolicy::Off);
        prop_assert_eq!(DhtPolicy::from_server(false), DhtPolicy::Off);

        let policy = DhtPolicy::from_server(enabled);
        prop_assert_eq!(policy.is_on(), enabled);
        prop_assert_eq!(policy.is_off(), !enabled);
        prop_assert_eq!(policy.is_server_wide(), enabled);
        prop_assert_eq!(policy.opted_in_count(), 0);
        prop_assert_eq!(policy.opted_in().count(), 0);
        prop_assert!(!policy.has_opted_in_world(&probe));
    }

    #[test]
    fn prop_from_worlds_empty_maps_to_off(probe in arb_world()) {
        let policy = DhtPolicy::from_worlds(Vec::<String>::new());
        prop_assert_eq!(&policy, &DhtPolicy::Off);
        prop_assert!(policy.is_off());
        prop_assert!(!policy.is_on());
        prop_assert!(!policy.is_server_wide());
        prop_assert_eq!(policy.opted_in_count(), 0);
        prop_assert_eq!(policy.opted_in().next(), None);
        prop_assert!(!policy.has_opted_in_world(&probe));
    }

    #[test]
    fn prop_from_worlds_nonempty_sorted_and_deduplicated(
        worlds in prop::collection::vec(arb_world(), 1..24),
    ) {
        let expected_set: BTreeSet<String> = worlds.iter().cloned().collect();
        let policy = DhtPolicy::from_worlds(worlds.clone());

        prop_assert_eq!(&policy, &DhtPolicy::Endpoint(expected_set.clone()));
        prop_assert!(policy.is_on());
        prop_assert!(!policy.is_off());
        prop_assert!(!policy.is_server_wide());
        prop_assert_eq!(policy.opted_in_count(), expected_set.len());

        let listed: Vec<&str> = policy.opted_in().collect();
        let expected_vec: Vec<&str> = expected_set.iter().map(String::as_str).collect();
        prop_assert_eq!(listed.as_slice(), expected_vec.as_slice());

        // Strictly ascending order without duplicates.
        for pair in listed.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }
        for w in &worlds {
            prop_assert!(policy.has_opted_in_world(w));
        }
    }

    #[test]
    fn prop_from_worlds_order_and_duplication_invariant(
        worlds in prop::collection::vec(arb_world(), 0..20),
    ) {
        let p_forward = DhtPolicy::from_worlds(worlds.clone());

        let mut reversed = worlds.clone();
        reversed.reverse();
        let p_reverse = DhtPolicy::from_worlds(reversed);

        let mut doubled = worlds.clone();
        doubled.extend(worlds);
        let p_doubled = DhtPolicy::from_worlds(doubled);

        prop_assert_eq!(&p_forward, &p_reverse);
        prop_assert_eq!(&p_forward, &p_doubled);
        prop_assert_eq!(p_forward.opted_in_count(), p_doubled.opted_in_count());
        let f_vec: Vec<&str> = p_forward.opted_in().collect();
        let d_vec: Vec<&str> = p_doubled.opted_in().collect();
        prop_assert_eq!(f_vec, d_vec);
    }

    #[test]
    fn prop_has_opted_in_world_matches_exact_membership(
        worlds in prop::collection::vec(arb_world(), 0..16),
        probe in arb_world(),
    ) {
        let policy = DhtPolicy::from_worlds(worlds.clone());
        let expected = worlds.iter().any(|w| w == &probe);
        prop_assert_eq!(policy.has_opted_in_world(&probe), expected);
    }

    #[test]
    fn prop_mode_predicates_partition_cleanly(
        mode in 0u8..3u8,
        worlds in prop::collection::vec(arb_world(), 0..12),
    ) {
        let policy = match mode {
            0 => DhtPolicy::Off,
            1 => DhtPolicy::Server,
            _ => DhtPolicy::from_worlds(worlds),
        };

        prop_assert_eq!(policy.is_on(), !policy.is_off());
        if policy.is_server_wide() {
            prop_assert!(policy.is_on());
            prop_assert_eq!(policy.opted_in_count(), 0);
        }
        if policy.opted_in_count() > 0 {
            prop_assert!(policy.is_on());
            prop_assert!(!policy.is_server_wide());
        }
    }

    #[test]
    fn prop_clone_eq_and_debug_consistent(
        worlds in prop::collection::vec(arb_world(), 0..10),
        server_on in any::<bool>(),
    ) {
        let p1 = DhtPolicy::from_worlds(worlds);
        let p2 = DhtPolicy::from_server(server_on);
        prop_assert_eq!(&p1, &p1.clone());
        prop_assert_eq!(&p2, &p2.clone());
        let p1_debug = format!("{p1:?}");
        let p2_debug = format!("{p2:?}");
        prop_assert!(!p1_debug.is_empty());
        prop_assert!(!p2_debug.is_empty());
    }

    #[test]
    fn prop_from_worlds_str_slices_match_owned_strings(
        worlds in prop::collection::vec(arb_world(), 0..16),
    ) {
        let from_owned = DhtPolicy::from_worlds(worlds.clone());
        let from_refs = DhtPolicy::from_worlds(worlds.iter().map(String::as_str));
        prop_assert_eq!(from_owned, from_refs);
    }
}
