//! Property-based tests for `dht::DhtPolicy` mode invariants, ordering, and deduplication.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::dht::DhtPolicy;
use proptest::prelude::*;

fn arb_worlds() -> impl Strategy<Value = Vec<String>> {
    prop::collection::vec("[a-z0-9_-]{1,16}", 0..20)
}

proptest! {
    #[test]
    fn from_worlds_deduplicates_sorts_and_collapses_empty_to_off(worlds in arb_worlds()) {
        let policy = DhtPolicy::from_worlds(worlds.iter().cloned());
        let expected: BTreeSet<String> = worlds.iter().cloned().collect();

        if expected.is_empty() {
            prop_assert_eq!(&policy, &DhtPolicy::Off);
            prop_assert!(policy.is_off());
            prop_assert!(!policy.is_on());
            prop_assert!(!policy.is_server_wide());
            prop_assert_eq!(policy.opted_in_count(), 0);
            prop_assert_eq!(policy.opted_in().count(), 0);
        } else {
            prop_assert!(policy.is_on());
            prop_assert!(!policy.is_off());
            prop_assert!(!policy.is_server_wide());
            prop_assert_eq!(policy.opted_in_count(), expected.len());

            let listed: Vec<&str> = policy.opted_in().collect();
            let expected_vec: Vec<&str> = expected.iter().map(String::as_str).collect();
            prop_assert_eq!(listed, expected_vec);

            for w in &expected {
                prop_assert!(policy.has_opted_in_world(w));
            }
        }
    }

    #[test]
    fn from_worlds_is_order_independent(worlds in arb_worlds()) {
        let mut reversed = worlds.clone();
        reversed.reverse();
        prop_assert_eq!(
            DhtPolicy::from_worlds(worlds),
            DhtPolicy::from_worlds(reversed)
        );
    }

    #[test]
    fn non_member_world_is_never_reported_opted_in(
        worlds in arb_worlds(),
        probe in "[a-z0-9_-]{1,16}",
    ) {
        let policy = DhtPolicy::from_worlds(worlds.iter().cloned());
        let in_input = worlds.iter().any(|w| w == &probe);
        prop_assert_eq!(policy.has_opted_in_world(&probe), in_input);
    }
}

#[test]
fn dht_policy_default_and_server_modes_are_mutually_exclusive() {
    let off = DhtPolicy::default();
    assert_eq!(off, DhtPolicy::Off);
    assert_eq!(DhtPolicy::from_server(false), DhtPolicy::Off);
    assert!(off.is_off());
    assert!(!off.is_on());
    assert!(!off.is_server_wide());
    assert_eq!(off.opted_in_count(), 0);
    assert!(!off.has_opted_in_world("any"));

    let server = DhtPolicy::from_server(true);
    assert_eq!(server, DhtPolicy::Server);
    assert!(server.is_on());
    assert!(!server.is_off());
    assert!(server.is_server_wide());
    assert_eq!(server.opted_in_count(), 0);
    assert_eq!(server.opted_in().count(), 0);
    assert!(!server.has_opted_in_world("any"));
}
