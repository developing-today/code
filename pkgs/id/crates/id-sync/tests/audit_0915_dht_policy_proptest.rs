//! Property-based audit suite for `id_sync::dht::DhtPolicy` (#4406, #25105).
//!
//! Covers:
//! - `Default`, `from_server`, and `from_worlds` constructors.
//! - Mutual exclusivity of `is_on`, `is_off`, and `is_server_wide`.
//! - Deduplication, permutation invariance, and strictly sorted `opted_in`
//!   iteration.
//! - Exact membership queries (`has_opted_in_world`, `opted_in_count`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::dht::DhtPolicy;
use proptest::prelude::*;

fn arb_world_name() -> impl Strategy<Value = String> {
    "[a-z0-9._-]{1,20}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn from_server_and_default_exclusivity(
        enabled in any::<bool>(),
        probe_world in arb_world_name(),
    ) {
        let default_policy = DhtPolicy::default();
        prop_assert_eq!(&default_policy, &DhtPolicy::Off);
        prop_assert!(default_policy.is_off());
        prop_assert!(!default_policy.is_on());
        prop_assert!(!default_policy.is_server_wide());
        prop_assert_eq!(default_policy.opted_in_count(), 0);
        prop_assert!(default_policy.opted_in().next().is_none());
        prop_assert!(!default_policy.has_opted_in_world(&probe_world));

        let policy = DhtPolicy::from_server(enabled);
        prop_assert_eq!(policy.is_on(), enabled);
        prop_assert_eq!(policy.is_off(), !enabled);
        prop_assert_eq!(policy.is_server_wide(), enabled);
        prop_assert_eq!(policy.opted_in_count(), 0);
        prop_assert!(policy.opted_in().next().is_none());
        prop_assert!(!policy.has_opted_in_world(&probe_world));
        let policy_debug = format!("{policy:?}");
        prop_assert!(!policy_debug.is_empty());
    }

    #[test]
    fn from_worlds_deduplicates_sorts_and_is_permutation_invariant(
        worlds in prop::collection::vec(arb_world_name(), 0..=24),
        probe in arb_world_name(),
    ) {
        let expected: BTreeSet<String> = worlds.iter().cloned().collect();
        let policy = DhtPolicy::from_worlds(worlds.iter().cloned());

        // Reversing and duplicating input must produce an identical policy.
        let mut doubled_reversed = worlds.clone();
        doubled_reversed.reverse();
        doubled_reversed.extend(worlds);
        let policy_perm = DhtPolicy::from_worlds(doubled_reversed);
        prop_assert_eq!(&policy, &policy_perm);

        if expected.is_empty() {
            prop_assert_eq!(&policy, &DhtPolicy::Off);
            prop_assert!(policy.is_off());
            prop_assert!(!policy.is_on());
            prop_assert!(!policy.is_server_wide());
            prop_assert_eq!(policy.opted_in_count(), 0);
            prop_assert!(policy.opted_in().next().is_none());
            prop_assert!(!policy.has_opted_in_world(&probe));
        } else {
            prop_assert!(policy.is_on());
            prop_assert!(!policy.is_off());
            prop_assert!(!policy.is_server_wide());
            prop_assert_eq!(policy.opted_in_count(), expected.len());

            let iterated: Vec<&str> = policy.opted_in().collect();
            let expected_vec: Vec<&str> = expected.iter().map(String::as_str).collect();
            prop_assert_eq!(&iterated, &expected_vec);

            // Strictly ascending order (no duplicates).
            for pair in iterated.windows(2) {
                prop_assert!(pair[0] < pair[1]);
            }

            // Membership matches expected set exactly.
            for w in &expected {
                prop_assert!(policy.has_opted_in_world(w));
            }
            prop_assert_eq!(policy.has_opted_in_world(&probe), expected.contains(&probe));
        }
    }
}
